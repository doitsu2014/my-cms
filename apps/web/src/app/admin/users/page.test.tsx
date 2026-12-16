import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router-dom';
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

const renderUsers = (path = '/admin/users') =>
  render(
    <MemoryRouter initialEntries={[path]}>
      <AdminUsersListPage />
    </MemoryRouter>,
  );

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
});
