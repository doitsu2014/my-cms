import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter, useLocation } from 'react-router-dom';
import { toast } from 'sonner';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { authenticatedFetch } from '@/config/api.config';
import { UserRoleEnum, type AppUserModel } from '@/domains/user';
import AdminUsersListPage from './page';

vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }));
vi.mock('@/auth/AuthContext', () => ({
  useAuth: () => ({ token: 'tok', userInfo: { id: 'me', roles: [UserRoleEnum.Administrator] } }),
}));
vi.mock('@/config/api.config', async () => ({
  ...(await vi.importActual('@/config/api.config')),
  authenticatedFetch: vi.fn(),
}));

const fetchMock = vi.mocked(authenticatedFetch);
const reply = (body: unknown, status = 200) =>
  ({ ok: status < 400, status, json: async () => body }) as Response;

const makeUser = (i: number, over: Partial<AppUserModel> = {}): AppUserModel => ({
  id: `u-${i}`,
  email: `user${String(i).padStart(2, '0')}@example.com`,
  fullName: `Person Number${i}`,
  phone: null,
  role: UserRoleEnum.Writer,
  banned: false,
  createdAt: `2026-01-${String(i).padStart(2, '0')}T00:00:00Z`,
  updatedAt: '2026-01-01T00:00:00Z',
  lastSignInAt: null,
  ...over,
});

// 12 users: 3 Administrators (one is `me`), 9 Writers, 2 banned.
const fixture: AppUserModel[] = [
  makeUser(1, { id: 'me', email: 'me@example.com', fullName: 'Signed In Admin', role: UserRoleEnum.Administrator }),
  makeUser(2, { role: UserRoleEnum.Administrator }),
  makeUser(3, { role: UserRoleEnum.Administrator, fullName: 'Zelda Quartermaine' }),
  ...Array.from({ length: 9 }, (_, k) => makeUser(k + 4, { banned: k < 2 })),
];

function stubUsers(users: AppUserModel[] = fixture, extra?: (url: string, init?: RequestInit) => Response | undefined) {
  fetchMock.mockImplementation(async (url, _token, init) => {
    const custom = extra?.(String(url), init as RequestInit | undefined);
    if (custom) return custom;
    if (/\/users\?page=1&perPage=200$/.test(String(url))) return reply({ data: users });
    const id = String(url).match(/\/users\/([^/?]+)$/)?.[1];
    if (id && ((init as RequestInit | undefined)?.method ?? 'GET') === 'GET') {
      const found = users.find((u) => u.id === id);
      return found ? reply({ data: found }) : reply({}, 404);
    }
    return reply({});
  });
}

function LocationProbe() {
  const location = useLocation();
  return <div data-testid="location">{location.search}</div>;
}

const renderUsers = (path = '/admin/users') =>
  render(
    <MemoryRouter initialEntries={[path]}>
      <AdminUsersListPage />
      <LocationProbe />
    </MemoryRouter>,
  );

const search = () => screen.getByTestId('location').textContent;

const bodyRows = () => screen.getAllByRole('row').slice(1);
const chip = (group: string, name: RegExp) =>
  within(screen.getByRole('group', { name: group })).getByRole('button', { name });

describe('Users list page', () => {
  beforeEach(() => {
    fetchMock.mockReset();
    stubUsers();
  });

  it('loads once with page=1&perPage=200 and no role/email params', async () => {
    renderUsers();
    await screen.findByText('me@example.com');
    const listCalls = fetchMock.mock.calls.filter(([url]) => /\/users\?/.test(String(url)));
    expect(listCalls).toHaveLength(1);
    expect(String(listCalls[0][0])).toMatch(/\/users\?page=1&perPage=200$/);
  });

  // AC-12
  it('filters by chips and search; counts follow the other filters; Clear resets all', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByText('me@example.com');
    const summary = screen.getByLabelText('User summary');
    expect(summary).toHaveTextContent('Total12');

    const writer = chip('Filter by role', /^Writer/);
    expect(writer).toHaveTextContent('9');
    await user.click(writer);
    expect(writer).toHaveAttribute('aria-pressed', 'true');
    expect(bodyRows()).toHaveLength(9);
    expect(screen.getByText('Showing 1–9 of 9 users')).toBeInTheDocument();
    expect(summary).toHaveTextContent('Total12');

    await user.click(chip('Filter by status', /^Banned/));
    expect(bodyRows()).toHaveLength(2);
    expect(chip('Filter by role', /^Administrator/)).toHaveTextContent('0');

    await user.click(screen.getByRole('button', { name: 'Clear' }));
    expect(chip('Filter by role', /^All/)).toHaveAttribute('aria-pressed', 'true');
    expect(chip('Filter by status', /^All/)).toHaveAttribute('aria-pressed', 'true');

    await user.type(screen.getByRole('searchbox', { name: 'Search users' }), 'quarterm');
    expect(bodyRows()).toHaveLength(1);
    expect(screen.getByText('user03@example.com')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Clear' }));
    expect(screen.getByRole('searchbox', { name: 'Search users' })).toHaveValue('');
    expect(screen.getByText('Showing 1–10 of 12 users')).toBeInTheDocument();
  });

  // AC-13
  it('count text matches the rows shown on each page', async () => {
    const user = userEvent.setup();
    renderUsers();
    await screen.findByText('me@example.com');
    expect(bodyRows()).toHaveLength(10);
    expect(screen.getByText('Showing 1–10 of 12 users')).toBeInTheDocument();
    expect(screen.getByText('Page 1 of 2')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Next' }));
    expect(bodyRows()).toHaveLength(2);
    expect(screen.getByText('Showing 11–12 of 12 users')).toBeInTheDocument();
    expect(screen.getByText('Page 2 of 2')).toBeInTheDocument();
  });

  // AC-14 (row part)
  it('marks the signed-in row and locks its Delete with a visible reason', async () => {
    const user = userEvent.setup();
    renderUsers();
    const meRow = (await screen.findByText('me@example.com')).closest('tr')!;
    expect(within(meRow).getByText('You')).toBeInTheDocument();
    await user.click(within(meRow).getByLabelText('Actions for me@example.com'));
    expect(within(meRow).getByRole('button', { name: 'Delete' })).toBeDisabled();
    expect(within(meRow).getByText("You can't delete your own account")).toBeVisible();

    const otherRow = screen.getByText('user02@example.com').closest('tr')!;
    expect(within(otherRow).queryByText('You')).not.toBeInTheDocument();
    await user.click(within(otherRow).getByLabelText('Actions for user02@example.com'));
    expect(within(otherRow).getByRole('button', { name: 'Delete' })).toBeEnabled();
    expect(within(otherRow).queryByText("You can't delete your own account")).not.toBeInTheDocument();
  });

  // AC-16 (row part), AC-7 (confirm)
  it('row menu Delete opens a confirm alertdialog with Cancel focused; DELETE only after Confirm', async () => {
    const user = userEvent.setup();
    renderUsers();
    const row = (await screen.findByText('user02@example.com')).closest('tr')!;
    await user.click(within(row).getByLabelText('Actions for user02@example.com'));
    await user.click(within(row).getByRole('button', { name: 'Delete' }));
    const dialog = screen.getByRole('alertdialog', { name: 'Confirm Deletion' });
    expect(within(dialog).getByRole('button', { name: 'Cancel' })).toHaveFocus();
    const deletes = () => fetchMock.mock.calls.filter(([, , init]) => (init as RequestInit | undefined)?.method === 'DELETE');
    expect(deletes()).toHaveLength(0);

    await user.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument());
    expect(deletes()).toHaveLength(1);
    expect(String(deletes()[0][0])).toMatch(/\/users\/u-2$/);
    expect(screen.queryByText('user02@example.com')).not.toBeInTheDocument();
  });

  // AC-17
  it('shows skeleton, empty, no-match and error states', async () => {
    fetchMock.mockReturnValue(new Promise(() => {}));
    const { unmount } = renderUsers();
    expect(document.querySelector('.skeleton')).not.toBeNull();
    unmount();

    stubUsers([]);
    const empty = renderUsers();
    expect(await screen.findByText('No users yet')).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'New user' }).length).toBeGreaterThan(1);
    empty.unmount();

    stubUsers();
    const user = userEvent.setup();
    const noMatch = renderUsers();
    await screen.findByText('me@example.com');
    await user.type(screen.getByRole('searchbox', { name: 'Search users' }), 'nobody-matches-this');
    expect(screen.getByText('No users match your filters')).toBeInTheDocument();
    noMatch.unmount();

    fetchMock.mockRejectedValue(new Error('network down'));
    renderUsers();
    expect(await screen.findByRole('alert')).toHaveTextContent('Could not load users.');
    stubUsers();
    await user.click(screen.getByRole('button', { name: 'Retry' }));
    expect(await screen.findByText('me@example.com')).toBeInTheDocument();
  });

  describe('user drawer (?user=)', () => {
    const listCalls = () => fetchMock.mock.calls.filter(([url]) => /\/users\?page=1/.test(String(url)));
    const methodCalls = (method: string) =>
      fetchMock.mock.calls.filter(([, , init]) => (init as RequestInit | undefined)?.method === method);

    beforeEach(() => {
      vi.mocked(toast.error).mockReset();
      vi.mocked(toast.success).mockReset();
    });

    // AC-9
    it('a row opens the drawer at ?user=<id> over the unchanged list; New user opens ?user=new', async () => {
      const user = userEvent.setup();
      renderUsers();
      await screen.findByText('me@example.com');
      await user.click(chip('Filter by role', /^Writer/));
      await user.click(screen.getByText('user04@example.com').closest('tr')!);
      expect(search()).toBe('?user=u-4');
      const dialog = screen.getByRole('dialog', { name: 'user04@example.com' });
      await waitFor(() => expect(within(dialog).getByPlaceholderText('user@example.com')).toHaveValue('user04@example.com'));
      expect(screen.getByRole('table')).toBeInTheDocument();
      expect(chip('Filter by role', /^Writer/)).toHaveAttribute('aria-pressed', 'true');

      await user.click(within(dialog).getByRole('button', { name: 'Close' }));
      expect(search()).toBe('');
      await user.click(screen.getByRole('button', { name: 'New user' }));
      expect(search()).toBe('?user=new');
      const create = screen.getByRole('dialog', { name: 'New user' });
      expect(within(create).getByPlaceholderText('At least 8 characters')).toBeInTheDocument();
      expect(within(create).getByRole('button', { name: 'Create user' })).toBeInTheDocument();
    });

    // AC-7
    it('Escape closes the drawer, drops the param and returns focus to the row', async () => {
      const user = userEvent.setup();
      renderUsers();
      const row = (await screen.findByText('user02@example.com')).closest('tr')!;
      await user.click(row);
      expect(document.querySelector('dialog[open]')).not.toBeNull();
      await user.keyboard('{Escape}');
      expect(document.querySelector('dialog[open]')).toBeNull();
      expect(search()).toBe('');
      expect(document.activeElement).toBe(screen.getByText('user02@example.com').closest('tr'));
    });

    it('Enter on a focused row opens the drawer', async () => {
      const user = userEvent.setup();
      renderUsers();
      const row = (await screen.findByText('user02@example.com')).closest('tr')!;
      row.focus();
      await user.keyboard('{Enter}');
      expect(search()).toBe('?user=u-2');
    });

    // AC-10
    it('an unknown id toasts the load error and removes the param', async () => {
      renderUsers('/admin/users?user=unknown');
      await waitFor(() => expect(toast.error).toHaveBeenCalledWith('Failed to load user'));
      await waitFor(() => expect(search()).toBe(''));
      expect(document.querySelector('dialog[open]')).toBeNull();
    });

    // AC-14 (drawer part)
    it('locks Delete user and the ban toggle with visible reasons in the signed-in admin drawer only', async () => {
      renderUsers('/admin/users?user=me');
      const dialog = await screen.findByRole('dialog', { name: 'me@example.com' });
      expect(within(dialog).getByText('You')).toBeInTheDocument();
      expect(within(dialog).getByRole('button', { name: 'Delete user' })).toBeDisabled();
      expect(within(dialog).getByText("You can't delete your own account")).toBeVisible();
      await waitFor(() => expect(within(dialog).getByRole('checkbox', { name: 'Ban this user' })).toBeDisabled());
      expect(within(dialog).getByText("You can't ban your own account")).toBeVisible();
    });

    it('keeps Delete user and the ban toggle enabled for another user', async () => {
      renderUsers('/admin/users?user=u-2');
      const dialog = await screen.findByRole('dialog', { name: 'user02@example.com' });
      expect(within(dialog).getByRole('button', { name: 'Delete user' })).toBeEnabled();
      await waitFor(() => expect(within(dialog).getByPlaceholderText('user@example.com')).toHaveValue('user02@example.com'));
      expect(within(dialog).getByRole('checkbox', { name: 'Ban this user' })).toBeEnabled();
      expect(within(dialog).queryByText(/You can't/)).not.toBeInTheDocument();
    });

    // AC-15 (list part)
    it('creating a user in the drawer posts, closes the drawer and refetches the list', async () => {
      const user = userEvent.setup();
      renderUsers('/admin/users?user=new');
      await screen.findByText('me@example.com');
      const dialog = screen.getByRole('dialog', { name: 'New user' });
      await user.type(within(dialog).getByPlaceholderText('user@example.com'), 'fresh@example.com');
      await user.type(within(dialog).getByPlaceholderText('At least 8 characters'), 'password123');
      expect(listCalls()).toHaveLength(1);
      await user.click(within(dialog).getByRole('button', { name: 'Create user' }));
      await waitFor(() => expect(search()).toBe(''));
      expect(methodCalls('POST')).toHaveLength(1);
      expect(String(methodCalls('POST')[0][0])).toMatch(/\/users$/);
      await waitFor(() => expect(listCalls()).toHaveLength(2));
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });

    // AC-16 (drawer part)
    it('drawer Delete user opens the confirm on top; DELETE only after Confirm, then the drawer closes', async () => {
      const user = userEvent.setup();
      renderUsers('/admin/users?user=u-2');
      const drawer = await screen.findByRole('dialog', { name: 'user02@example.com' });
      await user.click(within(drawer).getByRole('button', { name: 'Delete user' }));
      const confirm = screen.getByRole('alertdialog', { name: 'Confirm Deletion' });
      expect(within(confirm).getByRole('button', { name: 'Cancel' })).toHaveFocus();
      expect(methodCalls('DELETE')).toHaveLength(0);
      const open = document.querySelectorAll('dialog[open]');
      expect(open[open.length - 1]).toBe(confirm);

      await user.click(within(confirm).getByRole('button', { name: 'Delete' }));
      await waitFor(() => expect(methodCalls('DELETE')).toHaveLength(1));
      expect(String(methodCalls('DELETE')[0][0])).toMatch(/\/users\/u-2$/);
      await waitFor(() => expect(search()).toBe(''));
      expect(document.querySelector('dialog[open]')).toBeNull();
    });
  });

  describe('review fixes', () => {
    const openDeleteFromMenu = async (user: ReturnType<typeof userEvent.setup>, email: string) => {
      const row = (await screen.findByText(email)).closest('tr')!;
      await user.click(within(row).getByLabelText(`Actions for ${email}`));
      await user.click(within(row).getByRole('button', { name: 'Delete' }));
      return row;
    };

    it('interactive rows have an accessible name', async () => {
      renderUsers();
      await screen.findByText('user02@example.com');
      expect(screen.getByRole('row', { name: 'Open user user02@example.com' })).toBeInTheDocument();
    });

    it('the delete confirm cannot be cancelled or dismissed while the request is in flight', async () => {
      let finish!: (r: Response) => void;
      stubUsers(fixture, (_url, init) =>
        init?.method === 'DELETE' ? (new Promise<Response>((resolve) => { finish = resolve; }) as unknown as Response) : undefined,
      );
      const user = userEvent.setup();
      renderUsers();
      await openDeleteFromMenu(user, 'user02@example.com');
      const dialog = screen.getByRole('alertdialog', { name: 'Confirm Deletion' });
      await user.click(within(dialog).getByRole('button', { name: 'Delete' }));
      expect(within(dialog).getByRole('button', { name: 'Cancel' })).toBeDisabled();

      await user.keyboard('{Escape}');
      await user.click(dialog.querySelector('.modal-backdrop')!);
      expect(screen.getByRole('alertdialog', { name: 'Confirm Deletion' })).toHaveAttribute('open');

      finish(reply({}));
      await waitFor(() => expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument());
    });

    it('cancelling a delete opened from the row menu returns focus to the visible menu trigger', async () => {
      const user = userEvent.setup();
      renderUsers();
      const row = await openDeleteFromMenu(user, 'user02@example.com');
      await user.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Cancel' }));
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
      expect(within(row).getByLabelText('Actions for user02@example.com')).toHaveFocus();
    });

    it('drawer standalone actions meet the 44px touch target', async () => {
      stubUsers();
      renderUsers('/admin/users?user=u-2');
      const drawer = await screen.findByRole('dialog');
      await waitFor(() => expect(within(drawer).getByRole('button', { name: 'Reset' })).toBeEnabled());
      for (const name of ['Close', 'Reset', 'Delete user']) {
        expect(within(drawer).getByRole('button', { name })).toHaveClass('min-h-11');
      }
    });
  });
});
