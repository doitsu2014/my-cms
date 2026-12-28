import { render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { authenticatedFetch } from '@/config/api.config';
import { UserRoleEnum } from '@/domains/user';

const auth = {
  authenticated: true,
  loading: false,
  token: 'tok',
  userInfo: { id: 'me', name: 'User', email: 'user@example.com', roles: [] as string[] },
};

vi.mock('@/auth/admin-oauth', () => ({ beginSignIn: vi.fn() }));
vi.mock('@/auth/AuthContext', () => ({
  AuthProvider: ({ children }: { children: React.ReactNode }) => <>{children}</>,
  useAuth: () => auth,
}));
vi.mock('./app/admin/layout', () => ({
  default: ({ children }: { children: React.ReactNode }) => <div data-testid="admin-layout">{children}</div>,
}));
vi.mock('@/infrastructure/utilities.auth', () => ({
  getAuthHeaders: async () => ({ Authorization: 'Bearer gotrue', 'Content-Type': 'application/json' }),
}));
vi.mock('@/config/api.config', async () => ({
  ...(await vi.importActual('@/config/api.config')),
  authenticatedFetch: vi.fn(),
}));

const userAbc = {
  id: 'abc',
  email: 'abc@example.com',
  fullName: 'Abc User',
  phone: null,
  role: UserRoleEnum.Writer,
  banned: false,
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
  lastSignInAt: null,
};

const reply = (body: unknown, status = 200) =>
  ({ ok: status < 400, status, json: async () => body }) as Response;

const NO_PERMISSION = 'You do not have permission to access this page.';

const visit = (path: string) => {
  window.history.pushState({}, '', path);
  return render(<App />);
};

describe('admin routes and guards', () => {
  beforeEach(() => {
    auth.authenticated = true;
    auth.userInfo.roles = [];
    vi.stubGlobal('fetch', vi.fn(async () => ({ ok: true, status: 200, json: async () => [] })));
    vi.mocked(authenticatedFetch).mockReset().mockImplementation(async (url) => {
      if (/\/users\?/.test(String(url))) return reply({ data: [userAbc] });
      if (/\/users\/abc$/.test(String(url))) return reply({ data: userAbc });
      return reply({}, 404);
    });
  });

  // AC-2 (Writer)
  it.each(['/admin/users', '/admin/users/create', '/admin/users/edit/abc', '/admin/backup', '/admin/ai-settings'])(
    'a Writer gets the permission alert on %s',
    (path) => {
      auth.userInfo.roles = [UserRoleEnum.Writer];
      visit(path);
      expect(screen.getByText(NO_PERMISSION)).toBeInTheDocument();
      expect(authenticatedFetch).not.toHaveBeenCalled();
    },
  );

  // AC-2 (neither role)
  it('a user with neither role gets the insufficient-role alert on /admin/authorization and /admin/mcp', () => {
    const first = visit('/admin/authorization');
    expect(
      screen.getByText('Insufficient current role. Writer or administrator is required to manage authorization.'),
    ).toBeInTheDocument();
    first.unmount();
    visit('/admin/mcp');
    expect(
      screen.getByText('Insufficient current role. Writer or administrator is required to connect MCP apps.'),
    ).toBeInTheDocument();
  });

  // AC-11
  it('an Administrator on /admin/users/create lands on ?user=new with the drawer open, by replace', async () => {
    auth.userInfo.roles = [UserRoleEnum.Administrator];
    window.history.pushState({}, '', '/admin/users/create');
    const length = window.history.length;
    render(<App />);
    await waitFor(() => expect(window.location.pathname + window.location.search).toBe('/admin/users?user=new'));
    expect(screen.getByRole('dialog', { name: 'New user' })).toBeInTheDocument();
    expect(window.history.length).toBe(length);
  });

  it('an Administrator on /admin/users/edit/abc lands on ?user=abc with that user in the drawer, by replace', async () => {
    auth.userInfo.roles = [UserRoleEnum.Administrator];
    window.history.pushState({}, '', '/admin/users/edit/abc');
    const length = window.history.length;
    render(<App />);
    await waitFor(() => expect(window.location.pathname + window.location.search).toBe('/admin/users?user=abc'));
    const dialog = await screen.findByRole('dialog', { name: 'abc@example.com' });
    await waitFor(() => expect(within(dialog).getByPlaceholderText('user@example.com')).toHaveValue('abc@example.com'));
    expect(window.history.length).toBe(length);
  });
});
