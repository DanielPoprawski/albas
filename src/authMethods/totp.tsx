/**
 * TOTP (authenticator-app) as a second factor.
 *
 * Scope, and this is deliberate: a code from here is only ever asked for on
 * **password** sign-in. It is never asked for on a passkey sign-in, and a
 * passkey never needs one enrolled — a passkey ceremony is already possession
 * plus user verification (the OS authenticator's own PIN/biometric prompt),
 * so a typed code on top of that adds friction without adding a factor. The
 * passkey ceremony also runs in the system browser (`web/`), which has nowhere
 * to hand a code back to the app even if it wanted to. `Action` below says
 * this plainly rather than implying broader coverage.
 *
 * `load` only reports a row once the server says the secret is **confirmed**
 * (`GET /totp` -> `{ enrolled, confirmed }`). An enrolled-but-unconfirmed
 * secret — an abandoned setup attempt — is not a working sign-in method and
 * must not appear as one in this table.
 *
 * Enrollment is entirely client-driven and Tauri-free: `POST /totp/enroll`
 * returns a base32 secret and an `otpauth://` URI, and the QR is rendered
 * *here* from that URI with `qrcode.react` rather than as a server-generated
 * image. Every request goes through `apiRequest` (a Rust hop inside the
 * app), same as `password.tsx`.
 */

import { QRCodeSVG } from 'qrcode.react';
import { useEffect, useState } from 'react';
import { errorMessage } from '@/lib/utils';
import { AsyncMessage, useAsyncState } from '../components/settings/shared';
import { apiJson } from '../syncServer';
import type { AuthMethod, AuthMethodContext, AuthMethodRow } from './registry';

interface TotpStatus {
  enrolled: boolean;
  confirmed: boolean;
}

function fetchStatus(ctx: AuthMethodContext): Promise<TotpStatus> {
  return apiJson<TotpStatus>('GET', '/totp', "Couldn't check two-factor status", { fallback: ctx });
}

async function load(ctx: AuthMethodContext): Promise<AuthMethodRow[]> {
  if (!ctx.token) return [];
  const status = await fetchStatus(ctx);
  if (!status.confirmed) return [];
  return [{ key: 'totp', name: 'Authenticator app', type: '2FA' }];
}

interface Enrollment {
  secret: string;
  uri: string;
}

interface ConfirmResult {
  confirmed: boolean;
  recoveryCodes: string[];
}

const SCOPE_NOTE =
  'A code from here is asked for when signing in with a password. It is not used, and not needed, for passkey sign-in.';

function TotpAction({ ctx }: { ctx: AuthMethodContext }) {
  const [status, setStatus] = useState<TotpStatus | null>(null);
  // `POST /totp/enroll` now re-verifies the password server-side (a bearer
  // token alone must not be enough to mint a fresh secret over an old one, in
  // case the token itself is stolen rather than the account holder acting) —
  // so enrollment asks for it here, as a stage before enroll is even called.
  const [awaitingPassword, setAwaitingPassword] = useState(false);
  const [password, setPassword] = useState('');
  const [enrollment, setEnrollment] = useState<Enrollment | null>(null);
  const [code, setCode] = useState('');
  // Shown exactly once, right after confirm() — the server never returns
  // these again, only their hashes are stored from here on.
  const [recoveryCodes, setRecoveryCodes] = useState<string[] | null>(null);
  const [copied, setCopied] = useState(false);
  const { state: asyncState, setState: setAsyncState, run, busy } = useAsyncState();

  useEffect(() => {
    let cancelled = false;
    if (!ctx.token) {
      setStatus(null);
      return;
    }
    fetchStatus(ctx)
      .then((s) => {
        if (!cancelled) setStatus(s);
      })
      .catch((e) => {
        if (!cancelled) setAsyncState({ kind: 'error', message: errorMessage(e, 'Network error.') });
      });
    return () => {
      cancelled = true;
    };
  }, [ctx.token, ctx.server, setAsyncState]);

  function beginEnroll() {
    setAwaitingPassword(true);
    setPassword('');
    setAsyncState({ kind: 'idle' });
  }

  function startEnroll(e: React.FormEvent) {
    e.preventDefault();
    if (!password) return;
    void run('Starting…', async () => {
      const body = await apiJson<Enrollment>('POST', '/totp/enroll', "Couldn't start enrollment", {
        body: { password },
        fallback: ctx,
      });
      setEnrollment(body);
      setAwaitingPassword(false);
      setPassword('');
      setCode('');
    });
  }

  function confirm(e: React.FormEvent) {
    e.preventDefault();
    if (!enrollment) return;
    void run('Confirming…', async () => {
      const body = await apiJson<ConfirmResult>('POST', '/totp/confirm', "That code didn't work", {
        body: { code: code.trim() },
        fallback: ctx,
      });
      setEnrollment(null);
      setCode('');
      setStatus({ enrolled: true, confirmed: true });
      setRecoveryCodes(body.recoveryCodes ?? []);
      setCopied(false);
      ctx.refresh();
    });
  }

  function cancelEnroll() {
    setAwaitingPassword(false);
    setEnrollment(null);
    setPassword('');
    setCode('');
    setAsyncState({ kind: 'idle' });
  }

  async function copyRecoveryCodes() {
    const text = (recoveryCodes ?? []).join('\n');
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
    } catch {
      const el = document.getElementById('totp-recovery-codes');
      if (el) {
        const range = document.createRange();
        range.selectNodeContents(el);
        const sel = window.getSelection();
        sel?.removeAllRanges();
        sel?.addRange(range);
      }
    }
  }

  function acknowledgeRecoveryCodes() {
    setRecoveryCodes(null);
    setCopied(false);
    setAsyncState({ kind: 'ok', message: 'Two-factor authentication is turned on.' });
  }

  function turnOff() {
    void run('Turning off…', async () => {
      await apiJson('DELETE', '/totp', "Couldn't turn it off", { fallback: ctx });
      setStatus({ enrolled: false, confirmed: false });
      ctx.refresh();
      return 'Two-factor authentication is turned off.';
    });
  }

  if (recoveryCodes) {
    return (
      <div>
        <p className="setting-desc">
          Save these recovery codes somewhere safe. Each one signs you in once if you lose access to your authenticator
          app — they will not be shown again.
        </p>
        <pre
          id="totp-recovery-codes"
          className="select-all font-mono text-sm border border-line px-3 py-2 mt-2 whitespace-pre-wrap break-all"
        >
          {recoveryCodes.join('\n')}
        </pre>
        <div className="flex gap-2 mt-2">
          <button type="button" className="button-small" onClick={() => void copyRecoveryCodes()}>
            {copied ? 'Copied' : 'Copy'}
          </button>
          <button type="button" className="button-primary" onClick={acknowledgeRecoveryCodes}>
            I&apos;ve saved these
          </button>
        </div>
      </div>
    );
  }

  if (awaitingPassword) {
    return (
      <form onSubmit={startEnroll} className="flex flex-col items-start gap-2">
        <p className="setting-desc">Confirm your password to start setting up two-factor authentication.</p>
        <div className="flex flex-wrap items-center gap-2">
          <input
            type="password"
            autoComplete="current-password"
            className="field-input max-w-[12.5rem]"
            placeholder="Password"
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            disabled={busy}
            autoFocus
          />
          <button type="submit" className="button-primary" disabled={busy || password.length === 0}>
            {busy ? 'Starting...' : 'Continue'}
          </button>
          <button type="button" className="button-small" onClick={cancelEnroll} disabled={busy}>
            Cancel
          </button>
        </div>
        <AsyncMessage state={asyncState} />
      </form>
    );
  }

  if (enrollment) {
    return (
      <form onSubmit={confirm} className="flex flex-col items-start gap-2">
        <p className="setting-desc">
          Scan this with an authenticator app (Google Authenticator, Authy, 1Password, ...), or enter the code below
          manually.
        </p>
        <QRCodeSVG value={enrollment.uri} size={160} />
        <p className="setting-desc">
          Manual entry: <code>{enrollment.secret}</code>
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <input
            type="text"
            inputMode="numeric"
            autoComplete="one-time-code"
            className="field-input max-w-[12.5rem]"
            placeholder="6-digit code"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            disabled={busy}
          />
          <button type="submit" className="button-primary" disabled={busy || code.trim().length === 0}>
            {busy ? 'Confirming...' : 'Confirm'}
          </button>
          <button type="button" className="button-small" onClick={cancelEnroll} disabled={busy}>
            Cancel
          </button>
        </div>
        <AsyncMessage state={asyncState} />
        <p className="setting-desc">{SCOPE_NOTE}</p>
      </form>
    );
  }

  return (
    <div>
      {status?.confirmed ? (
        <button type="button" className="button-small button-danger" onClick={turnOff} disabled={!ctx.token || busy}>
          {busy ? 'Turning off...' : 'Turn off'}
        </button>
      ) : (
        <button type="button" className="button-primary" onClick={beginEnroll} disabled={!ctx.token || busy}>
          {busy ? 'Starting...' : 'Set up two-factor authentication'}
        </button>
      )}
      <AsyncMessage state={asyncState} />
      <p className="setting-desc">{SCOPE_NOTE}</p>
    </div>
  );
}

export const totpMethod: AuthMethod = { id: 'totp', load, Action: TotpAction };
