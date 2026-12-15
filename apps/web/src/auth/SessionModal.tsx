import { useEffect, useRef, type KeyboardEvent, type ReactNode } from 'react';

/** S8 session states. The modal renders over the page; nothing here navigates this tab
 * except the explicit "Go to dashboard" and "Sign out" choices. */
export type SessionState =
  | { kind: 'expired' }
  | { kind: 'waiting' }
  | { kind: 'popup-blocked'; url: string }
  | { kind: 'wrong-account'; newEmail: string | null; oldEmail: string | null }
  | { kind: 'access-changed' };

type Props = {
  state: SessionState;
  onSignInAgain: (options?: { switchAccount?: boolean }) => void;
  onSignOut: () => void;
  onDashboard: () => void;
};

const FOCUSABLE = 'a[href], button:not([disabled])';

export default function SessionModal({ state, onSignInAgain, onSignOut, onDashboard }: Props) {
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    box.current?.querySelector<HTMLElement>(FOCUSABLE)?.focus();
  }, [state.kind]);

  // Focus stays inside the dialog; Esc does not dismiss it.
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
    if (event.key !== 'Tab' || !box.current) return;
    const items = Array.from(box.current.querySelectorAll<HTMLElement>(FOCUSABLE));
    if (items.length === 0) return;
    const first = items[0];
    const last = items[items.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  };

  let title: string;
  let body: ReactNode;
  let actions: ReactNode;
  switch (state.kind) {
    case 'expired':
      title = 'Your session expired';
      body = 'Sign in again to keep working. Your changes on this page stay here.';
      actions = (
        <button type="button" className="btn btn-primary" onClick={() => onSignInAgain()}>
          Sign in again
        </button>
      );
      break;
    case 'waiting':
      title = 'Finish signing in';
      body = 'Finish signing in in the other window or tab. This page stays as it is.';
      actions = (
        <button type="button" className="btn" onClick={() => onSignInAgain()}>
          Open the window again
        </button>
      );
      break;
    case 'popup-blocked':
      title = 'Pop-up was blocked';
      body = 'Your browser blocked the sign-in window. Try again, or open sign-in in a new tab.';
      actions = (
        <>
          <button type="button" className="btn" onClick={() => onSignInAgain()}>
            Try again
          </button>
          <a className="btn btn-primary" href={state.url} target="_blank" rel="noopener">
            Open sign-in in a new tab
          </a>
        </>
      );
      break;
    case 'wrong-account':
      title = "That's a different account";
      body = `You signed in as ${state.newEmail ?? 'another account'}, but this page belongs to ${
        state.oldEmail ?? 'your account'
      }. Sign in again as ${state.oldEmail ?? 'your account'} to keep your changes.`;
      actions = (
        <>
          <button type="button" className="btn" onClick={onSignOut} aria-describedby="session-signout-note">
            Sign out
          </button>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => onSignInAgain({ switchAccount: true })}
          >
            Sign in again
          </button>
          <p id="session-signout-note" className="text-xs text-gray-500 w-full">
            Signing out loses unsaved changes on this page.
          </p>
        </>
      );
      break;
    case 'access-changed':
      title = 'Your access changed';
      body = 'Your account no longer has access to this. Go to the dashboard or sign out.';
      actions = (
        <>
          <button type="button" className="btn" onClick={onSignOut}>
            Sign out
          </button>
          <button type="button" className="btn btn-primary" onClick={onDashboard}>
            Go to dashboard
          </button>
        </>
      );
      break;
  }

  return (
    <div className="modal modal-open" role="presentation">
      <div
        ref={box}
        className="modal-box"
        role="dialog"
        aria-modal="true"
        aria-labelledby="session-modal-title"
        aria-describedby="session-modal-body"
        onKeyDown={onKeyDown}
      >
        <h3 id="session-modal-title" className="font-bold text-lg">
          {title}
        </h3>
        <p id="session-modal-body" className="py-4">
          {body}
        </p>
        <div className="modal-action flex-wrap">{actions}</div>
      </div>
    </div>
  );
}
