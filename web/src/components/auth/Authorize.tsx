import { useEffect, useState } from 'react';
import { ApiError, approveOAuth, getOAuthClient, type Session } from '../../lib/api';
import { Logo } from './Splash';

/**
 * `/authorize`: the consent step of an AI assistant's OAuth sign-in
 * (`sync-server/src/oauth.rs`). The query is the client's authorization
 * request; the server vets `client_id` + `redirect_uri` before this page will
 * send the browser anywhere, and Allow trades this browser's session for a
 * single-use code bound to the client's PKCE challenge.
 */
export function Authorize({
  session,
  params,
  onSessionExpired,
}: {
  session: Session;
  params: URLSearchParams;
  onSessionExpired: () => void;
}) {
  const clientId = params.get('client_id') ?? '';
  const redirectUri = params.get('redirect_uri') ?? '';
  const [client, setClient] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    getOAuthClient(clientId, redirectUri)
      .then((c) => setClient(c.name))
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, [clientId, redirectUri]);

  /** Back to the client, with `state` echoed as RFC 6749 requires. */
  const finish = (result: Record<string, string>) => {
    const url = new URL(redirectUri);
    for (const [k, v] of Object.entries(result)) url.searchParams.set(k, v);
    const state = params.get('state');
    if (state !== null) url.searchParams.set('state', state);
    window.location.assign(url.toString());
  };

  const allow = async () => {
    if (params.get('response_type') !== 'code') return finish({ error: 'unsupported_response_type' });
    setBusy(true);
    try {
      const { code } = await approveOAuth(session.token, {
        clientId,
        redirectUri,
        codeChallenge: params.get('code_challenge') ?? '',
        codeChallengeMethod: params.get('code_challenge_method') ?? '',
      });
      finish({ code });
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) return onSessionExpired();
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  return (
    <div className="auth-container">
      <div className="auth-card">
        <div className="auth-card-header">
          <Logo size={40} />
          <h2 className="auth-title">{client ? `Connect ${client}?` : 'Connect an assistant'}</h2>
          <p className="auth-subtitle">Signed in as {session.name}</p>
        </div>
        {error ? (
          <div className="form-error">{error}</div>
        ) : (
          client && (
            <>
              <p className="passkey-note">
                {client} will be able to see, add, change, tick off and delete your events, to-dos and habits. You can
                disconnect it any time from Settings › Sessions in the app.
              </p>
              <div className="form-actions">
                <button type="button" className="btn-primary" onClick={allow} disabled={busy}>
                  {busy ? 'Connecting…' : 'Allow'}
                </button>
                <button type="button" className="btn-text" onClick={() => finish({ error: 'access_denied' })}>
                  Deny
                </button>
              </div>
            </>
          )
        )}
      </div>
    </div>
  );
}
