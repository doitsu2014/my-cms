import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import SessionModal, { type SessionState } from './SessionModal';

function setup(state: SessionState) {
  const handlers = { onSignInAgain: vi.fn(), onSignOut: vi.fn(), onDashboard: vi.fn() };
  render(<SessionModal state={state} {...handlers} />);
  return handlers;
}

describe('SessionModal (S8)', () => {
  it('is a modal dialog that Esc does not dismiss', async () => {
    const handlers = setup({ kind: 'expired' });
    const dialog = screen.getByRole('dialog', { name: 'Your session expired' });
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    await userEvent.keyboard('{Escape}');
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(Object.values(handlers).every((h) => h.mock.calls.length === 0)).toBe(true);
    await userEvent.click(screen.getByRole('button', { name: 'Sign in again' }));
    expect(handlers.onSignInAgain).toHaveBeenCalledTimes(1);
  });

  it('keeps focus inside the dialog', async () => {
    setup({ kind: 'access-changed' });
    const signOut = screen.getByRole('button', { name: 'Sign out' });
    const dashboard = screen.getByRole('button', { name: 'Go to dashboard' });
    expect(signOut).toHaveFocus();
    await userEvent.tab();
    expect(dashboard).toHaveFocus();
    await userEvent.tab();
    expect(signOut).toHaveFocus();
  });

  it('offers a new-tab link when the pop-up was blocked, and nothing targets this tab', async () => {
    const url = 'https://cms.example/oauth/authorize?state=r.abc';
    const handlers = setup({ kind: 'popup-blocked', url });
    const link = screen.getByRole('link', { name: 'Open sign-in in a new tab' });
    expect(link).toHaveAttribute('href', url);
    expect(link).toHaveAttribute('target', '_blank');
    expect(link.getAttribute('rel')).toContain('noopener');
    const dialog = screen.getByRole('dialog');
    for (const a of Array.from(dialog.querySelectorAll('a'))) expect(a).toHaveAttribute('target', '_blank');
    for (const b of Array.from(dialog.querySelectorAll('button'))) expect(b).not.toHaveAttribute('formaction');
    await userEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(handlers.onSignInAgain).toHaveBeenCalledTimes(1);
  });

  it('explains a different account and offers sign in again (switch) or sign out', async () => {
    const handlers = setup({
      kind: 'wrong-account',
      newEmail: 'b@example.com',
      oldEmail: 'a@example.com',
    });
    expect(screen.getByRole('dialog', { name: "That's a different account" })).toHaveTextContent(
      'You signed in as b@example.com, but this page belongs to a@example.com. Sign in again as a@example.com to keep your changes.',
    );
    const signOut = screen.getByRole('button', { name: 'Sign out' });
    expect(signOut).toHaveAccessibleDescription(/unsaved changes/i);
    await userEvent.click(screen.getByRole('button', { name: 'Sign in again' }));
    expect(handlers.onSignInAgain).toHaveBeenCalledWith({ switchAccount: true });
    await userEvent.click(signOut);
    expect(handlers.onSignOut).toHaveBeenCalledTimes(1);
  });

  it('offers dashboard or sign out when access changed', async () => {
    const handlers = setup({ kind: 'access-changed' });
    await userEvent.click(screen.getByRole('button', { name: 'Go to dashboard' }));
    expect(handlers.onDashboard).toHaveBeenCalledTimes(1);
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }));
    expect(handlers.onSignOut).toHaveBeenCalledTimes(1);
  });

  it('shows the waiting state with a way to reopen the window', async () => {
    const handlers = setup({ kind: 'waiting' });
    expect(screen.getByRole('dialog')).toHaveTextContent(
      'Finish signing in in the other window or tab',
    );
    await userEvent.click(screen.getByRole('button', { name: 'Open the window again' }));
    expect(handlers.onSignInAgain).toHaveBeenCalledTimes(1);
  });
});
