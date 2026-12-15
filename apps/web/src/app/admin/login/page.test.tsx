import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, Routes, Route } from 'react-router-dom';
import { toast } from 'sonner';

const signInWithPassword = vi.fn();
const getSession = vi.fn();
const signOut = vi.fn();
const submitOAuthHandoff = vi.fn();

vi.mock('@/auth/supabase', () => ({
  getSupabaseClient: () => ({
    auth: {
      signInWithPassword,
      getSession,
      signOut,
    },
  }),
}));

vi.mock('@/auth/oauth-handoff', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/auth/oauth-handoff')>()),
  oauthHandoffBase: () => 'https://cms.example',
  submitOAuthHandoff: (...args: unknown[]) => submitOAuthHandoff(...args),
}));

const beginSignIn = vi.fn();
vi.mock('@/auth/admin-oauth', () => ({
  beginSignIn: (...args: unknown[]) => beginSignIn(...args),
}));

vi.mock('sonner', () => ({
  toast: {
    error: vi.fn(),
    success: vi.fn(),
  },
}));

import AdminLoginPage from './page';

function renderAt(initialEntry: string) {
  return render(
    <MemoryRouter initialEntries={[initialEntry]}>
      <Routes>
        <Route path="/admin/login" element={<AdminLoginPage />} />
        <Route
          path="/admin"
          element={<div data-testid="admin-landing">Admin Landing</div>}
        />
        <Route
          path="/admin/posts"
          element={<div data-testid="admin-posts">Admin Posts</div>}
        />
        <Route
          path="/oauth/authorize"
          element={<div data-testid="spa-authorize">SPA authorize route</div>}
        />
      </Routes>
    </MemoryRouter>,
  );
}

describe('AdminLoginPage', () => {
  beforeEach(() => {
    signInWithPassword.mockReset();
    getSession.mockReset();
    getSession.mockResolvedValue({ data: { session: null } });
    signOut.mockReset();
    signOut.mockResolvedValue({ error: null });
    submitOAuthHandoff.mockReset();
    beginSignIn.mockReset();
    vi.mocked(toast.error).mockReset();
  });

  const adminAuthorize = '/oauth/authorize?client_id=cms-admin&state=s';
  const adminLogin = `/admin/login?from=${encodeURIComponent(adminAuthorize)}`;

  it('calls signInWithPassword with typed values on valid submit', async () => {
    signInWithPassword.mockResolvedValue({ data: { session: { access_token: 'jwt' } }, error: null });
    const user = userEvent.setup();

    renderAt(adminLogin);

    await user.type(screen.getByLabelText(/email/i), 'admin@example.com');
    await user.type(screen.getByLabelText(/password/i), 'password123');
    await user.click(screen.getByRole('button', { name: /sign in and continue/i }));

    await waitFor(() => {
      expect(signInWithPassword).toHaveBeenCalledTimes(1);
    });
    expect(signInWithPassword).toHaveBeenCalledWith({
      email: 'admin@example.com',
      password: 'password123',
    });
  });

  it('does not call signInWithPassword and shows inline error on invalid email', async () => {
    const user = userEvent.setup();

    renderAt(adminLogin);

    await user.type(screen.getByLabelText(/email/i), 'not-an-email');
    await user.type(screen.getByLabelText(/password/i), 'password123');
    await user.click(screen.getByRole('button', { name: /sign in and continue/i }));

    await waitFor(() => {
      expect(signInWithPassword).not.toHaveBeenCalled();
    });
    expect(await screen.findByText(/invalid email/i)).toBeInTheDocument();
  });

  it('does not call signInWithPassword and shows inline error on short password', async () => {
    const user = userEvent.setup();

    renderAt(adminLogin);

    await user.type(screen.getByLabelText(/email/i), 'admin@example.com');
    await user.type(screen.getByLabelText(/password/i), 'short');
    await user.click(screen.getByRole('button', { name: /sign in and continue/i }));

    expect(signInWithPassword).not.toHaveBeenCalled();
    expect(
      await screen.findByText(/at least 8 characters/i),
    ).toBeInTheDocument();
  });

  it('shows a toast and does not hand off when signInWithPassword returns an error', async () => {
    signInWithPassword.mockResolvedValue({
      data: {},
      error: { message: 'Invalid login credentials' },
    });
    const user = userEvent.setup();

    renderAt(adminLogin);

    await user.type(screen.getByLabelText(/email/i), 'admin@example.com');
    await user.type(screen.getByLabelText(/password/i), 'password123');
    await user.click(screen.getByRole('button', { name: /sign in and continue/i }));

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith('Invalid login credentials');
    });
    expect(submitOAuthHandoff).not.toHaveBeenCalled();
  });

  it('starts the admin sign-in at the authorization server without an OAuth from', async () => {
    renderAt('/admin/login?from=/admin/posts');
    await waitFor(() => expect(beginSignIn).toHaveBeenCalledWith('/admin/posts'));
    expect(screen.queryByLabelText(/email/i)).not.toBeInTheDocument();
  });

  it('defaults the admin sign-in to /admin', async () => {
    renderAt('/admin/login');
    await waitFor(() => expect(beginSignIn).toHaveBeenCalledWith('/admin'));
  });

  it('renders the admin variant for a cms-admin request, without an app card', () => {
    renderAt(adminLogin);
    expect(screen.getByRole('heading', { name: 'Sign in to My CMS' })).toBeInTheDocument();
    const steps = screen.getByRole('list', { name: 'Progress' });
    expect(steps).toHaveTextContent('Sign in');
    expect(steps).toHaveTextContent('Verify access');
    expect(steps).toHaveTextContent('Open admin');
    expect(screen.queryByText('not verified')).not.toBeInTheDocument();
    expect(beginSignIn).not.toHaveBeenCalled();
  });

  it('shows the Signed out card, then no "Continue as" without a GoTrue session (AC35)', async () => {
    const user = userEvent.setup();
    const { unmount } = renderAt('/admin/login?signed_out=1');
    expect(screen.getByRole('heading', { name: 'Signed out' })).toBeInTheDocument();
    expect(beginSignIn).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: /sign in/i }));
    expect(beginSignIn).toHaveBeenCalledWith('/admin');
    unmount();

    getSession.mockResolvedValue({ data: { session: null } });
    renderAt(`/admin/login?from=${encodeURIComponent('/oauth/authorize?client_id=c')}&client_name=App`);
    await waitFor(() => expect(getSession).toHaveBeenCalled());
    expect(screen.getByLabelText(/email/i)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /continue as/i })).not.toBeInTheDocument();
  });

  describe('MCP OAuth return', () => {
    const authorize = '/oauth/authorize?client_id=c&state=s';
    const loginUrl = `/admin/login?from=${encodeURIComponent(authorize)}`;

    function at(clientName: string, extra = '') {
      return `${loginUrl}&client_name=${encodeURIComponent(clientName)}${extra}`;
    }

    async function signIn() {
      const user = userEvent.setup();
      renderAt(loginUrl);
      await user.type(screen.getByLabelText(/email/i), 'admin@example.com');
      await user.type(screen.getByLabelText(/password/i), 'password123');
      await user.click(screen.getByRole('button', { name: /sign in and continue/i }));
    }

    it('names the app as text, labelled not verified, with the connect stepper (S1a)', async () => {
      const { container } = renderAt(at('<script>x</script>'));
      expect(
        screen.getByRole('heading', { name: 'Connect an app to My CMS' }),
      ).toBeInTheDocument();
      const steps = screen.getByRole('list', { name: 'Progress' });
      expect(steps).toHaveTextContent('Sign in');
      expect(steps).toHaveTextContent('Review');
      expect(steps).toHaveTextContent('Done');
      expect(screen.getByText('<script>x</script>')).toBeInTheDocument();
      expect(container.querySelector('script')).toBeNull();
      expect(screen.getByText('not verified')).toBeInTheDocument();
      await waitFor(() => expect(getSession).toHaveBeenCalled());
    });

    it('truncates a long client name to 100 characters', () => {
      renderAt(at('n'.repeat(150)));
      expect(screen.getByText('n'.repeat(100))).toBeInTheDocument();
      expect(screen.queryByText('n'.repeat(101))).not.toBeInTheDocument();
    });

    it('hands off to the OAuth server after sign-in instead of navigating', async () => {
      signInWithPassword.mockResolvedValue({
        data: { session: { access_token: 'gotrue-jwt' } },
        error: null,
      });
      await signIn();

      await waitFor(() => {
        expect(submitOAuthHandoff).toHaveBeenCalledWith('https://cms.example', 'gotrue-jwt', authorize);
      });
      expect(screen.queryByTestId('spa-authorize')).not.toBeInTheDocument();
      expect(screen.queryByTestId('admin-landing')).not.toBeInTheDocument();
    });

    it('offers "Continue as" to a signed-in visitor, with the form hidden (S1b)', async () => {
      getSession.mockResolvedValue({
        data: { session: { access_token: 'existing-jwt', user: { email: 'duc@example.com' } } },
      });
      const user = userEvent.setup();
      renderAt(at('Claude Desktop'));

      const button = await screen.findByRole('button', { name: 'Continue as duc@example.com' });
      expect(screen.queryByLabelText(/email/i)).not.toBeInTheDocument();
      expect(submitOAuthHandoff).not.toHaveBeenCalled();

      await user.click(screen.getByRole('button', { name: 'Use another account' }));
      expect(signOut).toHaveBeenCalledTimes(1);
      expect(await screen.findByLabelText(/email/i)).toBeInTheDocument();
      expect(screen.getByLabelText(/password/i)).toBeInTheDocument();
      expect(button).not.toBeInTheDocument();
      expect(submitOAuthHandoff).not.toHaveBeenCalled();
    });

    it('signs GoTrue out on switch=1 and shows the form', async () => {
      getSession.mockResolvedValue({
        data: { session: { access_token: 'existing-jwt', user: { email: 'duc@example.com' } } },
      });
      renderAt(at('Claude Desktop', '&switch=1'));
      await waitFor(() => expect(signOut).toHaveBeenCalledTimes(1));
      expect(screen.getByLabelText(/email/i)).toBeInTheDocument();
      expect(screen.queryByRole('button', { name: /continue as/i })).not.toBeInTheDocument();
    });

    it('shows the handoff state with controls disabled after "Continue as" (S2)', async () => {
      getSession.mockResolvedValue({
        data: { session: { access_token: 'existing-jwt', user: { email: 'duc@example.com' } } },
      });
      const user = userEvent.setup();
      renderAt(at('Claude Desktop'));
      await user.click(await screen.findByRole('button', { name: 'Continue as duc@example.com' }));

      expect(screen.getByText('Taking you to the permission review…')).toBeVisible();
      expect(submitOAuthHandoff).toHaveBeenCalledTimes(1);
      expect(submitOAuthHandoff).toHaveBeenCalledWith('https://cms.example', 'existing-jwt', authorize);
      expect(screen.getByRole('button', { name: 'Continue as duc@example.com' })).toBeDisabled();
      expect(screen.getByRole('button', { name: 'Use another account' })).toBeDisabled();
      for (const input of screen.queryAllByRole('textbox')) expect(input).toBeDisabled();

      await user.click(screen.getByRole('button', { name: 'Stuck here? Try again' }));
      expect(screen.queryByText('Taking you to the permission review…')).not.toBeInTheDocument();
    });

    it('disables the form while handing off after a password sign-in', async () => {
      signInWithPassword.mockResolvedValue({
        data: { session: { access_token: 'gotrue-jwt' } },
        error: null,
      });
      await signIn();
      expect(await screen.findByText('Taking you to the permission review…')).toBeVisible();
      expect(screen.getByLabelText(/email/i)).toBeDisabled();
      expect(screen.getByLabelText(/password/i)).toBeDisabled();
      expect(screen.getByRole('button', { name: /sign in and continue/i })).toBeDisabled();
    });
  });
});
