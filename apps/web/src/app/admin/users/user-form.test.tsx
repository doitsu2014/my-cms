import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { toast } from 'sonner';
import { authenticatedFetch } from '@/config/api.config';
import { UserRoleEnum } from '@/domains/user';
import UserForm from './user-form';

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock('@/auth/AuthContext', () => ({ useAuth: () => ({ token: 'tok', userInfo: { id: 'me', roles: [] } }) }));
vi.mock('@/config/api.config', async () => ({
  ...(await vi.importActual('@/config/api.config')),
  authenticatedFetch: vi.fn(),
}));

const fetchMock = vi.mocked(authenticatedFetch);
const reply = (body: unknown, status = 200) =>
  ({ ok: status < 400, status, json: async () => body }) as Response;

const user42 = {
  id: 'u-42',
  email: 'writer@example.com',
  fullName: 'Writer One',
  phone: null,
  role: UserRoleEnum.Writer,
  banned: false,
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
  lastSignInAt: null,
};

const calls = (method: string) =>
  fetchMock.mock.calls.filter(([, , init]) => ((init as RequestInit | undefined)?.method ?? 'GET') === method);

function renderForm(props: Partial<Parameters<typeof UserForm>[0]> = {}) {
  const handlers = { onDone: vi.fn(), onCancel: vi.fn(), onLoadError: vi.fn() };
  render(<UserForm {...handlers} {...props} />);
  return handlers;
}

describe('UserForm', () => {
  beforeEach(() => {
    fetchMock.mockReset();
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
  });

  // AC-15
  it('create: an empty submit lists the errors in a summary and inline, and sends nothing', async () => {
    const user = userEvent.setup();
    renderForm();
    await user.click(screen.getByRole('button', { name: 'Create user' }));
    const summary = await screen.findByRole('alert');
    expect(summary).toHaveTextContent('Fix these fields');
    expect(within(summary).getByText('Invalid email')).toBeInTheDocument();
    expect(within(summary).getByText('Password must be at least 8 characters')).toBeInTheDocument();
    expect(screen.getAllByText('Invalid email')).toHaveLength(2);
    expect(screen.getAllByText('Password must be at least 8 characters')).toHaveLength(2);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('create: valid data posts the same body as before, toasts the password and calls onDone', async () => {
    fetchMock.mockResolvedValue(reply({ data: {} }));
    const user = userEvent.setup();
    const { onDone } = renderForm();
    await user.type(screen.getByPlaceholderText('user@example.com'), 'new@example.com');
    await user.type(screen.getByPlaceholderText('Alice Example'), 'New Person');
    await user.type(screen.getByPlaceholderText('At least 8 characters'), 'password123');
    await user.click(screen.getByRole('button', { name: 'Create user' }));
    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    const posts = calls('POST');
    expect(posts).toHaveLength(1);
    expect(String(posts[0][0])).toMatch(/\/users$/);
    expect(JSON.parse(String((posts[0][2] as RequestInit).body))).toEqual({
      email: 'new@example.com',
      password: 'password123',
      role: UserRoleEnum.Writer,
      fullName: 'New Person',
    });
    expect(toast.success).toHaveBeenCalledWith('User created. Share this password securely: password123', {
      duration: 30000,
    });
  });

  it('edit: a confirmed password reset posts the new password, toasts the temporary one and calls onDone', async () => {
    fetchMock.mockImplementation(async (url, _token, init) => {
      if ((init as RequestInit | undefined)?.method === 'POST') return reply({ data: { temporaryPassword: 'temp-123' } });
      expect(String(url)).toMatch(/\/users\/u-42$/);
      return reply({ data: user42 });
    });
    const user = userEvent.setup();
    const { onDone } = renderForm({ id: 'u-42' });
    await waitFor(() => expect(screen.getByPlaceholderText('user@example.com')).toHaveValue('writer@example.com'));
    await user.click(screen.getByRole('button', { name: 'Reset' }));
    const dialog = screen.getByRole('dialog', { name: 'Reset password' });
    expect(within(dialog).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    await user.type(within(dialog).getByPlaceholderText('At least 8 characters'), 'brand-new-pass');
    await user.click(within(dialog).getByRole('button', { name: 'Reset password' }));
    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    const posts = calls('POST');
    expect(posts).toHaveLength(1);
    expect(String(posts[0][0])).toMatch(/\/users\/u-42\/reset-password$/);
    expect(JSON.parse(String((posts[0][2] as RequestInit).body))).toEqual({ password: 'brand-new-pass' });
    expect(toast.success).toHaveBeenCalledWith('Password reset. Share this securely: temp-123', { duration: 30000 });
  });

  // AC-10, reviewer note 4
  it('edit: a 404 toasts "Failed to load user" and reports the load error', async () => {
    fetchMock.mockResolvedValue(reply({}, 404));
    const { onLoadError } = renderForm({ id: 'unknown' });
    await waitFor(() => expect(onLoadError).toHaveBeenCalledTimes(1));
    expect(toast.error).toHaveBeenCalledWith('Failed to load user');
  });

  it('edit: a rejected request toasts "Error loading user" and reports the load error', async () => {
    fetchMock.mockRejectedValue(new Error('network down'));
    const { onLoadError } = renderForm({ id: 'u-42' });
    await waitFor(() => expect(onLoadError).toHaveBeenCalledTimes(1));
    expect(toast.error).toHaveBeenCalledWith('Error loading user');
  });

  // AC-14
  it('edit: the ban toggle is locked with a visible reason for the signed-in admin only', async () => {
    fetchMock.mockResolvedValue(reply({ data: user42 }));
    const { unmount } = render(<UserForm id="u-42" isSelf onDone={vi.fn()} onCancel={vi.fn()} onLoadError={vi.fn()} />);
    await waitFor(() => expect(screen.getByRole('checkbox', { name: 'Ban this user' })).toBeDisabled());
    expect(screen.getByText("You can't ban your own account")).toBeVisible();
    unmount();

    renderForm({ id: 'u-42' });
    await waitFor(() => expect(screen.getByPlaceholderText('user@example.com')).toHaveValue('writer@example.com'));
    expect(screen.getByRole('checkbox', { name: 'Ban this user' })).toBeEnabled();
    expect(screen.queryByText("You can't ban your own account")).not.toBeInTheDocument();
  });

  it('edit: Enter in the reset-password field resets the password and never submits the user form', async () => {
    fetchMock.mockImplementation(async (_url, _token, init) =>
      (init as RequestInit | undefined)?.method === 'POST'
        ? reply({ data: { temporaryPassword: 'temp-123' } })
        : reply({ data: user42 }),
    );
    const user = userEvent.setup();
    const { onDone } = renderForm({ id: 'u-42' });
    await waitFor(() => expect(screen.getByPlaceholderText('user@example.com')).toHaveValue('writer@example.com'));
    await user.click(screen.getByRole('button', { name: 'Reset' }));
    const dialog = screen.getByRole('dialog', { name: 'Reset password' });
    await user.type(within(dialog).getByPlaceholderText('At least 8 characters'), 'brand-new-pass{Enter}');
    await waitFor(() => expect(onDone).toHaveBeenCalledTimes(1));
    expect(calls('PUT')).toHaveLength(0);
    expect(calls('POST')).toHaveLength(1);
    expect(String(calls('POST')[0][0])).toMatch(/\/users\/u-42\/reset-password$/);
  });

  it('cancel calls onCancel', async () => {
    const user = userEvent.setup();
    const { onCancel } = renderForm();
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(onCancel).toHaveBeenCalledTimes(1);
  });
});
