import { useCallback, useEffect, useMemo, useState } from 'react';
import { toast } from 'sonner';
import {
  ChevronDown,
  ChevronUp,
  Home,
  MoreHorizontal,
  Pencil,
  Plus,
  Search,
  Trash2,
  Users as UsersIcon,
  X,
} from 'lucide-react';
import { useSearchParams } from 'react-router-dom';
import Breadcrumbs from '../components/my-breadcrumbs';
import TableSkeleton from '../components/skeleton/table-skeleton';
import ModalDialog from '../components/modal-dialog';
import type { AppUserModel, UserRole } from '@/domains/user';
import { UserRoleEnum } from '@/domains/user';
import { getApiUrl, authenticatedFetch } from '@/config/api.config';
import { useAuth } from '@/auth/AuthContext';
import UserDrawer from './user-drawer';

type SortKey = keyof Pick<AppUserModel, 'email' | 'role' | 'banned' | 'createdAt'>;
type SortConfig = { key: SortKey; direction: 'asc' | 'desc' } | null;
type RoleChip = 'all' | UserRole;
type StatusChip = 'all' | 'active' | 'banned';

const PER_PAGE = 10;

const ROLE_CHIPS: { value: RoleChip; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: UserRoleEnum.Administrator, label: 'Administrator' },
  { value: UserRoleEnum.Writer, label: 'Writer' },
];

const STATUS_CHIPS: { value: StatusChip; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'active', label: 'Active' },
  { value: 'banned', label: 'Banned' },
];

function getRoleLabel(role: UserRole | null): string {
  if (role === UserRoleEnum.Administrator) return 'Administrator';
  if (role === UserRoleEnum.Writer) return 'Writer';
  return 'Unknown';
}

function getRoleBadgeClass(role: UserRole | null): string {
  if (role === UserRoleEnum.Administrator) return 'badge-primary';
  if (role === UserRoleEnum.Writer) return 'badge-secondary';
  return 'badge-ghost';
}

function RoleBadge({ user }: { user: AppUserModel }) {
  return <span className={`badge badge-sm ${getRoleBadgeClass(user.role)}`}>{getRoleLabel(user.role)}</span>;
}

function StatusBadge({ user }: { user: AppUserModel }) {
  return user.banned ? (
    <span className="badge badge-sm badge-error">Banned</span>
  ) : (
    <span className="badge badge-sm badge-success">Active</span>
  );
}

const matchesSearch = (user: AppUserModel, needle: string) =>
  !needle || user.email.toLowerCase().includes(needle) || (user.fullName ?? '').toLowerCase().includes(needle);
const matchesRole = (user: AppUserModel, chip: RoleChip) => chip === 'all' || user.role === chip;
const matchesStatus = (user: AppUserModel, chip: StatusChip) =>
  chip === 'all' || (chip === 'banned' ? user.banned : !user.banned);

function closeMenu(target: HTMLElement) {
  const menu = target.closest('details');
  menu?.removeAttribute('open');
  // Move focus to the still-visible trigger so a dialog opened from the menu returns focus there.
  menu?.querySelector('summary')?.focus();
}

export default function AdminUsersListPage() {
  const { token, userInfo } = useAuth();
  const [users, setUsers] = useState<AppUserModel[]>([]);
  const [pageLoading, setPageLoading] = useState(true);
  const [loadError, setLoadError] = useState(false);
  const [sortConfig, setSortConfig] = useState<SortConfig>(null);
  const [search, setSearch] = useState('');
  const [roleChip, setRoleChip] = useState<RoleChip>('all');
  const [statusChip, setStatusChip] = useState<StatusChip>('all');
  const [userToDelete, setUserToDelete] = useState<AppUserModel | null>(null);
  const [isDeleting, setIsDeleting] = useState(false);
  const [currentPage, setCurrentPage] = useState(1);

  const currentUserId = userInfo?.id;

  const loadUsers = useCallback(async () => {
    try {
      setPageLoading(true);
      setLoadError(false);
      const url = `${getApiUrl('/users')}?page=1&perPage=200`;
      const response = await authenticatedFetch(url, token, { cache: 'no-store' });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      const res = await response.json();
      setUsers(Array.isArray(res.data) ? res.data : []);
    } catch (error) {
      console.error('Failed to load users:', error);
      setUsers([]);
      setLoadError(true);
    } finally {
      setPageLoading(false);
    }
  }, [token]);

  useEffect(() => { void loadUsers(); }, [loadUsers]);

  // Drawer state lives in `?user=new|<id>`; filters, sort and page are component state and survive it.
  const [params, setParams] = useSearchParams();
  const drawerId = params.get('user');
  const openUser = (id: string) =>
    setParams((p) => {
      p.set('user', id);
      return p;
    }, { replace: true });
  const closeUser = useCallback(
    () =>
      setParams((p) => {
        p.delete('user');
        return p;
      }, { replace: true }),
    [setParams],
  );
  const handleDrawerDone = () => {
    closeUser();
    void loadUsers();
  };

  const handleDeleteClick = (user: AppUserModel) => setUserToDelete(user);
  const cancelDelete = () => {
    if (!isDeleting) setUserToDelete(null);
  };

  const confirmDelete = async () => {
    if (!userToDelete) return;

    try {
      setIsDeleting(true);
      const response = await authenticatedFetch(
        getApiUrl(`/users/${userToDelete.id}`),
        token,
        { method: 'DELETE' },
      );

      if (response.ok) {
        const deletedId = userToDelete.id;
        setUsers((prev) => prev.filter((u) => u.id !== deletedId));
        setUserToDelete(null);
        if (drawerId === deletedId) closeUser();
        toast.success('User deleted successfully');
      } else {
        let errorMessage = 'Failed to delete user';
        try {
          const errorData = await response.json();
          errorMessage = errorData?.errors?.[0] ?? errorMessage;
        } catch {
          // ignore JSON parse failure and fall back to default message
        }
        toast.error(errorMessage);
      }
    } catch (error) {
      console.error('Error deleting user:', error);
      toast.error('An error occurred while deleting the user');
    } finally {
      setIsDeleting(false);
    }
  };

  const changeSearch = (value: string) => {
    setSearch(value);
    setCurrentPage(1);
  };
  const changeRole = (chip: RoleChip) => {
    setRoleChip(chip);
    setCurrentPage(1);
  };
  const changeStatus = (chip: StatusChip) => {
    setStatusChip(chip);
    setCurrentPage(1);
  };
  const clearFilters = () => {
    setSearch('');
    setRoleChip('all');
    setStatusChip('all');
    setCurrentPage(1);
  };

  const hasActiveFilters = Boolean(search || roleChip !== 'all' || statusChip !== 'all');
  const needle = search.trim().toLowerCase();

  const stats = useMemo(
    () => [
      { label: 'Total', value: users.length },
      { label: 'Administrators', value: users.filter((u) => u.role === UserRoleEnum.Administrator).length },
      { label: 'Writers', value: users.filter((u) => u.role === UserRoleEnum.Writer).length },
      { label: 'Banned', value: users.filter((u) => u.banned).length },
    ],
    [users],
  );

  // A chip's count: users matching the search and the other group's chip.
  const roleCount = (chip: RoleChip) =>
    users.filter((u) => matchesSearch(u, needle) && matchesStatus(u, statusChip) && matchesRole(u, chip)).length;
  const statusCount = (chip: StatusChip) =>
    users.filter((u) => matchesSearch(u, needle) && matchesRole(u, roleChip) && matchesStatus(u, chip)).length;

  const filteredAndSortedUsers = useMemo(() => {
    const result = users.filter(
      (u) => matchesSearch(u, needle) && matchesRole(u, roleChip) && matchesStatus(u, statusChip),
    );

    if (sortConfig) {
      const { key, direction } = sortConfig;
      result.sort((a, b) => {
        const av = a[key];
        const bv = b[key];
        if (av == null && bv == null) return 0;
        if (av == null) return direction === 'asc' ? -1 : 1;
        if (bv == null) return direction === 'asc' ? 1 : -1;
        if (av < bv) return direction === 'asc' ? -1 : 1;
        if (av > bv) return direction === 'asc' ? 1 : -1;
        return 0;
      });
    }

    return result;
  }, [users, needle, roleChip, statusChip, sortConfig]);

  const filteredCount = filteredAndSortedUsers.length;
  const totalPages = Math.max(1, Math.ceil(filteredCount / PER_PAGE));
  // A delete can shrink the list below the current page.
  const page = Math.min(currentPage, totalPages);
  const paginatedUsers = filteredAndSortedUsers.slice((page - 1) * PER_PAGE, page * PER_PAGE);
  const from = filteredCount === 0 ? 0 : (page - 1) * PER_PAGE + 1;
  const to = (page - 1) * PER_PAGE + paginatedUsers.length;

  const sortBy = (key: SortKey) => {
    let direction: 'asc' | 'desc' = 'asc';
    if (sortConfig?.key === key && sortConfig.direction === 'asc') {
      direction = 'desc';
    }
    setSortConfig({ key, direction });
  };

  const SortIcon = ({ columnKey }: { columnKey: SortKey }) => {
    if (sortConfig?.key !== columnKey) return null;
    return sortConfig.direction === 'asc' ? (
      <ChevronUp className="inline w-4 h-4 ml-1" />
    ) : (
      <ChevronDown className="inline w-4 h-4 ml-1" />
    );
  };

  const drawerUser = drawerId ? (users.find((u) => u.id === drawerId) ?? null) : null;

  const newUserButton = (
    <button type="button" className="btn btn-primary gap-2" onClick={() => openUser('new')}>
      <Plus className="w-4 h-4" />
      New user
    </button>
  );

  return (
    <div className="max-w-7xl mx-auto w-full flex flex-col gap-6">
      <Breadcrumbs
        items={[
          { label: 'Admin', href: '/admin', icon: <Home className="w-4 h-4" /> },
          { label: 'Users' },
        ]}
      />

      <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold">Users</h1>
          <p className="text-base-content/60 text-sm">Manage administrator and writer accounts</p>
        </div>
        {newUserButton}
      </div>

      <div className="stats stats-vertical sm:stats-horizontal w-full border border-base-300 bg-base-100" aria-label="User summary">
        {stats.map((stat) => (
          <div key={stat.label} className="stat">
            <div className="stat-title">{stat.label}</div>
            <div className="stat-value text-2xl">{pageLoading ? '—' : stat.value}</div>
          </div>
        ))}
      </div>

      <div className="card bg-base-100 border border-base-300">
        <div className="card-body gap-4 p-4">
          <div className="flex flex-col lg:flex-row lg:items-center gap-3">
            <label className="input input-bordered flex items-center gap-2 w-full lg:max-w-sm">
              <Search className="w-4 h-4 opacity-50" aria-hidden="true" />
              <input
                type="search"
                aria-label="Search users"
                placeholder="Search by email or name"
                className="grow"
                value={search}
                onChange={(e) => changeSearch(e.target.value)}
              />
            </label>
            <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Filter by role">
              <span className="text-sm text-base-content/60">Role</span>
              {ROLE_CHIPS.map((chip) => (
                <button
                  key={chip.value}
                  type="button"
                  aria-pressed={roleChip === chip.value}
                  className={`btn btn-sm gap-1 ${roleChip === chip.value ? 'btn-primary' : 'btn-ghost border-base-300'}`}
                  onClick={() => changeRole(chip.value)}
                >
                  {chip.label}
                  <span className="badge badge-sm">{roleCount(chip.value)}</span>
                </button>
              ))}
            </div>
            <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Filter by status">
              <span className="text-sm text-base-content/60">Status</span>
              {STATUS_CHIPS.map((chip) => (
                <button
                  key={chip.value}
                  type="button"
                  aria-pressed={statusChip === chip.value}
                  className={`btn btn-sm gap-1 ${statusChip === chip.value ? 'btn-primary' : 'btn-ghost border-base-300'}`}
                  onClick={() => changeStatus(chip.value)}
                >
                  {chip.label}
                  <span className="badge badge-sm">{statusCount(chip.value)}</span>
                </button>
              ))}
            </div>
            {hasActiveFilters && (
              <button type="button" className="btn btn-sm btn-outline gap-1 lg:ml-auto" onClick={clearFilters}>
                <X className="w-4 h-4" aria-hidden="true" />
                Clear
              </button>
            )}
          </div>
        </div>
      </div>

      <div className="card bg-base-100 border border-base-300">
        <div className="overflow-x-auto">
          {pageLoading ? (
            <div className="p-4">
              <TableSkeleton rows={5} columns={5} showHeader={true} className="w-full" />
            </div>
          ) : loadError ? (
            <div className="p-4">
              <div role="alert" className="alert alert-error">
                <span>Could not load users.</span>
                <button type="button" className="btn btn-sm min-h-11" onClick={() => void loadUsers()}>
                  Retry
                </button>
              </div>
            </div>
          ) : users.length === 0 || filteredCount === 0 ? (
            <div className="flex flex-col items-center justify-center py-16 px-4">
              <div className="bg-base-200 rounded-full p-4 mb-4">
                <UsersIcon className="w-8 h-8 text-base-content/60" aria-hidden="true" />
              </div>
              {users.length === 0 ? (
                <>
                  <h3 className="text-lg font-semibold mb-1">No users yet</h3>
                  <p className="text-base-content/60 text-center mb-4">Get started by creating your first user</p>
                  {newUserButton}
                </>
              ) : (
                <>
                  <h3 className="text-lg font-semibold mb-1">No users match your filters</h3>
                  <p className="text-base-content/60 text-center mb-4">Try adjusting your search or filter criteria</p>
                  <button type="button" className="btn btn-ghost btn-sm min-h-11" onClick={clearFilters}>
                    Clear
                  </button>
                </>
              )}
            </div>
          ) : (
            <table className="table">
              <thead>
                <tr className="bg-base-200/50">
                  <th className="cursor-pointer hover:bg-base-200 transition-colors" onClick={() => sortBy('email')}>
                    Email
                    <SortIcon columnKey="email" />
                  </th>
                  <th>Full name</th>
                  <th className="hidden md:table-cell">Phone</th>
                  <th className="cursor-pointer hover:bg-base-200 transition-colors" onClick={() => sortBy('role')}>
                    Role
                    <SortIcon columnKey="role" />
                  </th>
                  <th className="cursor-pointer hover:bg-base-200 transition-colors" onClick={() => sortBy('banned')}>
                    Status
                    <SortIcon columnKey="banned" />
                  </th>
                  <th
                    className="hidden md:table-cell cursor-pointer hover:bg-base-200 transition-colors"
                    onClick={() => sortBy('createdAt')}
                  >
                    Created
                    <SortIcon columnKey="createdAt" />
                  </th>
                  <th className="w-16">
                    <span className="sr-only">Actions</span>
                  </th>
                </tr>
              </thead>
              <tbody>
                {paginatedUsers.map((user) => {
                  const isSelf = Boolean(currentUserId && user.id === currentUserId);
                  return (
                    <tr
                      key={user.id}
                      tabIndex={0}
                      aria-label={`Open user ${user.email}`}
                      className="cursor-pointer hover:bg-base-200/40 transition-colors"
                      onClick={() => openUser(user.id)}
                      onKeyDown={(e) => {
                        if (e.target !== e.currentTarget) return;
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault();
                          openUser(user.id);
                        }
                      }}
                    >
                      <td className="font-medium">
                        <div className="flex items-center gap-2">
                          <span className="break-all">{user.email}</span>
                          {isSelf && <span className="badge badge-outline badge-sm">You</span>}
                        </div>
                      </td>
                      <td className="text-base-content/80">
                        {user.fullName ?? <span className="text-base-content/60">—</span>}
                      </td>
                      <td className="hidden md:table-cell text-base-content/80">
                        {user.phone ?? <span className="text-base-content/60">—</span>}
                      </td>
                      <td>
                        <RoleBadge user={user} />
                      </td>
                      <td>
                        <StatusBadge user={user} />
                      </td>
                      <td className="hidden md:table-cell text-base-content/70 text-sm">
                        {new Date(user.createdAt).toLocaleDateString()}
                      </td>
                      <td onClick={(e) => e.stopPropagation()} onKeyDown={(e) => e.stopPropagation()}>
                        <details className="dropdown dropdown-end">
                          <summary
                            className="btn btn-ghost btn-sm btn-square"
                            aria-label={`Actions for ${user.email}`}
                          >
                            <MoreHorizontal className="w-4 h-4" aria-hidden="true" />
                          </summary>
                          <ul className="dropdown-content menu bg-base-100 rounded-box border border-base-300 shadow z-20 w-60 p-2">
                            <li>
                              <button
                                type="button"
                                onClick={(e) => {
                                  closeMenu(e.currentTarget);
                                  openUser(user.id);
                                }}
                              >
                                <Pencil className="w-4 h-4" aria-hidden="true" />
                                Edit
                              </button>
                            </li>
                            <li className={isSelf ? 'menu-disabled' : undefined}>
                              <button
                                type="button"
                                className="text-error"
                                disabled={isSelf}
                                onClick={(e) => {
                                  closeMenu(e.currentTarget);
                                  handleDeleteClick(user);
                                }}
                              >
                                <Trash2 className="w-4 h-4" aria-hidden="true" />
                                Delete
                              </button>
                              {isSelf && (
                                <span className="text-xs text-base-content/70">
                                  {"You can't delete your own account"}
                                </span>
                              )}
                            </li>
                          </ul>
                        </details>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          )}
        </div>

        {!pageLoading && !loadError && filteredCount > 0 && (
          <div className="card-body border-t border-base-300 py-3">
            <div className="flex flex-col sm:flex-row items-center justify-between gap-3">
              <div className="text-sm text-base-content/60 flex flex-wrap gap-x-3">
                <span>{`Showing ${from}–${to} of ${filteredCount} users`}</span>
                <span>{`Page ${page} of ${totalPages}`}</span>
              </div>
              {totalPages > 1 && (
                <div className="join">
                  <button
                    type="button"
                    className="join-item btn btn-sm"
                    disabled={page === 1}
                    onClick={() => setCurrentPage(page - 1)}
                  >
                    Previous
                  </button>
                  {Array.from({ length: totalPages }, (_, i) => i + 1)
                    .filter((p) => {
                      if (totalPages <= 5) return true;
                      if (p === 1 || p === totalPages) return true;
                      return Math.abs(p - page) <= 1;
                    })
                    .map((p, index, arr) => (
                      <span key={p}>
                        {index > 0 && arr[index - 1] !== p - 1 && (
                          <button type="button" className="join-item btn btn-sm btn-disabled">...</button>
                        )}
                        <button
                          type="button"
                          className={`join-item btn btn-sm ${page === p ? 'btn-active' : ''}`}
                          onClick={() => setCurrentPage(p)}
                        >
                          {p}
                        </button>
                      </span>
                    ))}
                  <button
                    type="button"
                    className="join-item btn btn-sm"
                    disabled={page === totalPages}
                    onClick={() => setCurrentPage(page + 1)}
                  >
                    Next
                  </button>
                </div>
              )}
            </div>
          </div>
        )}
      </div>

      {drawerId && (
        <UserDrawer
          id={drawerId}
          user={drawerUser}
          isSelf={Boolean(currentUserId && drawerId === currentUserId)}
          badges={drawerUser && <><RoleBadge user={drawerUser} /><StatusBadge user={drawerUser} /></>}
          onClose={closeUser}
          onDone={handleDrawerDone}
          onDelete={handleDeleteClick}
        />
      )}

      {userToDelete && (
        <ModalDialog role="alertdialog" labelledBy="delete-user-title" dismissible={!isDeleting} onClose={cancelDelete}>
          <div className="modal-box">
            <h3 id="delete-user-title" className="font-bold text-lg">Confirm Deletion</h3>
            <p className="py-4">
              Are you sure you want to delete the user{' '}
              <span className="font-semibold">"{userToDelete.email}"</span>? This action cannot be
              undone.
            </p>
            <div className="modal-action">
              <button type="button" className="btn btn-ghost" data-autofocus onClick={cancelDelete} disabled={isDeleting}>
                Cancel
              </button>
              <button type="button" className="btn btn-error" onClick={() => void confirmDelete()} disabled={isDeleting}>
                {isDeleting ? (
                  <>
                    <span className="loading loading-spinner loading-sm"></span>
                    Deleting...
                  </>
                ) : (
                  'Delete'
                )}
              </button>
            </div>
          </div>
        </ModalDialog>
      )}
    </div>
  );
}
