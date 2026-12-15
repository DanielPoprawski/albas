/**
 * Password sign-in method.
 *
 * `load` asks `GET /password`, which reports only whether a hash exists — the
 * server never hands the verifier out, and a boolean is the only honest thing
 * it can say about a password. A row appears here when, and only when, the
 * account really can be opened with one.
 *
 * The action sets or changes it via `PUT /password`. Every request goes
 * through `apiRequest` — a Rust hop inside the app, since the WebView can't
 * reach the server directly (see `syncServer.ts`).
 */

import { useState } from 'react';
import { MIN_PASSWORD_LENGTH } from '../../shared/authRules';
import { AsyncMessage, useAsyncState } from '../components/settings/shared';
import { apiError, apiJson, apiRequest } from '../syncServer';
import type { AuthMethod, AuthMethodContext, AuthMethodRow } from './registry';

async function load(ctx: AuthMethodContext): Promise<AuthMethodRow[]> {
  if (!ctx.token) return [];

  const res = await apiRequest('GET', '/password', undefined, ctx);
  // A server too old to know this route has no password support at all, so the
  // honest answer is "no password", not an error in the user's face.
  if (res.status === 404 || res.status === 405 || res.status === 501) return [];
  if (res.status < 200 || res.status >= 300) throw new Error(apiError(res, "Couldn't check the password"));

  const { set } = res.body as { set?: boolean };
  return set ? [{ key: 'password', name: 'Password', type: 'Password' }] : [];
}

function SetPasswordAction({ ctx }: { ctx: AuthMethodContext }) {
  const [password, setPassword] = useState('');
  const { state, setState, run, busy } = useAsyncState();

  function handleSetPassword(e: React.FormEvent) {
    e.preventDefault();
    if (password.length < MIN_PASSWORD_LENGTH) {
      setState({ kind: 'error', message: `Password must be at least ${MIN_PASSWORD_LENGTH} characters long.` });
      return;
    }
    void run('Setting…', async () => {
      await apiJson('PUT', '/password', 'Failed to set password', { body: { password }, fallback: ctx });
      setPassword('');
      ctx.refresh();
      return 'Password set successfully.';
    });
  }

  return (
    <form onSubmit={handleSetPassword} className="flex flex-col items-start gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <input
          type="password"
          className="field-input max-w-[12.5rem]"
          placeholder={`New password (min ${MIN_PASSWORD_LENGTH} chars)`}
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          disabled={!ctx.token || busy}
        />
        <button type="submit" className="button-primary" disabled={!ctx.token || !password || busy}>
          {busy ? 'Setting...' : 'Set Password'}
        </button>
      </div>
      <AsyncMessage state={state} />
    </form>
  );
}

export const passwordMethod: AuthMethod = { id: 'password', load, Action: SetPasswordAction };
