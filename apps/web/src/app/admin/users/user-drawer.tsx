import type { ReactNode } from 'react';
import { Trash2, X } from 'lucide-react';
import type { AppUserModel } from '@/domains/user';
import ModalDialog from '../components/modal-dialog';
import UserForm from './user-form';

export interface UserDrawerProps {
  /** `new` or a user id. */
  id: string;
  /** The user from the loaded list, for the header and danger zone; null until it is known. */
  user: AppUserModel | null;
  isSelf: boolean;
  /** Role and status badges for the header (same rendering as the list). */
  badges?: ReactNode;
  onClose: () => void;
  onDone: () => void;
  onDelete: (user: AppUserModel) => void;
}

function initials(user: AppUserModel | null): string {
  const source = user?.fullName?.trim() || user?.email || '';
  const parts = source.split(/[\s@._-]+/).filter(Boolean);
  return (parts.slice(0, 2).map((part) => part[0]?.toUpperCase()).join('') || '+').slice(0, 2);
}

/** Right-side drawer for creating (`id === 'new'`) or editing a user. */
export default function UserDrawer({ id, user, isSelf, badges, onClose, onDone, onDelete }: UserDrawerProps) {
  const isNew = id === 'new';
  const title = isNew ? 'New user' : (user?.email ?? 'Edit user');

  return (
    <ModalDialog className="modal modal-end" labelledBy="user-drawer-title" onClose={onClose}>
      <div className="modal-box w-full sm:w-[520px] max-w-none h-full max-h-none rounded-none p-0 flex flex-col">
        <header className="flex items-start gap-3 p-6 border-b border-base-300">
          <div className="avatar avatar-placeholder">
            <div className="bg-primary/10 text-primary w-12 rounded-full">
              <span aria-hidden="true">{isNew ? '+' : initials(user)}</span>
            </div>
          </div>
          <div className="flex-1 min-w-0">
            <h2 id="user-drawer-title" className="text-lg font-bold break-all">{title}</h2>
            {!isNew && (
              <div className="flex flex-wrap gap-2 mt-1">
                {badges}
                {isSelf && <span className="badge badge-outline badge-sm">You</span>}
              </div>
            )}
          </div>
          <button type="button" className="btn btn-ghost btn-sm btn-square min-h-11 min-w-11" aria-label="Close" onClick={onClose}>
            <X className="w-4 h-4" aria-hidden="true" />
          </button>
        </header>

        <div className="p-6 flex flex-col gap-6">
          <UserForm
            key={id}
            id={isNew ? undefined : id}
            isSelf={isSelf}
            onDone={onDone}
            onCancel={onClose}
            onLoadError={onClose}
          />

          {!isNew && user && (
            <section aria-labelledby="user-danger-title" className="rounded-box border border-error bg-error/5 p-4 flex flex-col gap-2">
              <h3 id="user-danger-title" className="font-semibold text-error">Danger zone</h3>
              <p className="text-sm text-base-content/70">Deleting a user cannot be undone.</p>
              <div>
                <button type="button" className="btn btn-error btn-outline btn-sm min-h-11 gap-2" disabled={isSelf} onClick={() => onDelete(user)}>
                  <Trash2 className="w-4 h-4" aria-hidden="true" />
                  Delete user
                </button>
              </div>
              {isSelf && <p className="text-sm text-base-content/70">{"You can't delete your own account"}</p>}
            </section>
          )}
        </div>
      </div>
    </ModalDialog>
  );
}
