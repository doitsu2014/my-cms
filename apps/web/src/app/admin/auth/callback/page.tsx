import { useCallback, useEffect, useRef, useState } from 'react';
import { useNavigate, useSearchParams } from 'react-router-dom';
import {
  AUTH_CHANNEL,
  REAUTH_WINDOW,
  TokenError,
  beginSignIn,
  exchangeCode,
  pendingReturnTo,
} from '@/auth/admin-oauth';

const REAUTH_WAIT_MS = 5000;

type View = 'working' | 'expired' | 'unreachable' | 'reauth-done' | 'reauth-lost';

/** `/admin/auth/callback` (S7). A normal sign-in redeems its code here; a re-auth code
 * (`state` starting with `r.`) belongs to another tab and is only handed over. */
export default function AdminAuthCallbackPage() {
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const started = useRef(false);
  const code = params.get('code');
  const state = params.get('state');
  const error = params.get('error');
  const malformed = !!error || !code || !state;
  const [view, setView] = useState<View>(malformed ? 'expired' : 'working');

  const redeem = useCallback(() => {
    if (!code || !state) return;
    exchangeCode(code, state)
      .then((returnTo) => navigate(returnTo, { replace: true }))
      .catch((e: unknown) =>
        setView(e instanceof TokenError && e.kind === 'network' ? 'unreachable' : 'expired'),
      );
  }, [code, state, navigate]);

  useEffect(() => {
    if (started.current || malformed) return;
    started.current = true;
    if (state?.startsWith('r.')) {
      const channel = new BroadcastChannel(AUTH_CHANNEL);
      const timeout = setTimeout(() => {
        channel.close();
        setView('reauth-lost');
      }, REAUTH_WAIT_MS);
      channel.onmessage = (event: MessageEvent) => {
        const msg = event.data as { type?: string; state?: string } | null;
        if (msg?.type !== 'cms-admin-reauth-done' || msg.state !== state) return;
        clearTimeout(timeout);
        channel.close();
        if (window.name === REAUTH_WINDOW) window.close();
        else setView('reauth-done');
      };
      channel.postMessage({ type: 'cms-admin-callback', code, state });
      window.history.replaceState(null, '', window.location.pathname);
      return;
    }
    redeem();
  }, [code, state, malformed, redeem]);

  let title = 'Signing you in…';
  let body: string | null = null;
  let action: { label: string; run: () => void } | null = null;
  switch (view) {
    case 'expired':
      title = 'Sign-in link expired';
      body = 'This sign-in link was already used or is no longer valid.';
      action = { label: 'Start again', run: () => void beginSignIn(pendingReturnTo()) };
      break;
    case 'unreachable':
      title = "Can't reach the server";
      body = 'Check your connection, then retry.';
      action = {
        label: 'Retry',
        run: () => {
          setView('working');
          redeem();
        },
      };
      break;
    case 'reauth-done':
      title = "You're signed in again";
      body = 'Return to the tab where you were working.';
      action = { label: 'Close this tab', run: () => window.close() };
      break;
    case 'reauth-lost':
      title = "We couldn't find the tab that asked to sign in";
      body = 'It may have been closed.';
      action = { label: 'Open the admin here', run: () => void beginSignIn('/admin') };
      break;
    case 'working':
      break;
  }

  return (
    <div className="flex items-center justify-center min-h-screen bg-base-200 p-4">
      <div className="card bg-base-100 shadow-xl w-full max-w-md">
        <div className="card-body items-center text-center" role="status">
          {view === 'working' && <span className="loading loading-spinner loading-md" aria-hidden="true" />}
          <h1 className="card-title text-xl">{title}</h1>
          {body && <p className="text-gray-500">{body}</p>}
          {action && (
            <button type="button" className="btn btn-primary mt-2" onClick={action.run}>
              {action.label}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
