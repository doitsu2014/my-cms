import { useEffect, useRef, useState } from 'react';
import { useForm, type Resolver } from 'react-hook-form';
import { zodResolver } from '@hookform/resolvers/zod';
import { toast } from 'sonner';
import {
  createUserSchema,
  modifyUserSchema,
  resetPasswordSchema,
  type CreateUserFormData,
  type ModifyUserFormData,
} from '@/schemas/user.schema';
import {
  UserRoleEnum,
  type AppUserModel,
  type UserRole,
} from '@/domains/user';
import { getApiUrl, authenticatedFetch } from '@/config/api.config';
import { useAuth } from '@/auth/AuthContext';
import ModalDialog from '../components/modal-dialog';
import {
  User as UserIcon,
  Mail,
  KeyRound,
  Shield,
  ShieldOff,
  ShieldCheck,
  Phone,
  IdCard,
} from 'lucide-react';

type UserFormValues = {
  email: string;
  password: string;
  role: UserRole;
  banned: boolean;
  fullName: string;
  phone: string;
};

export interface UserFormProps {
  id?: string;
  /** The signed-in admin's own account: the ban toggle is locked. */
  isSelf?: boolean;
  /** After a successful create, update or password reset. */
  onDone: () => void;
  onCancel: () => void;
  /** After the user could not be loaded (the error toast is already shown). */
  onLoadError: () => void;
}

export default function UserForm({ id, isSelf = false, onDone, onCancel, onLoadError }: UserFormProps) {
  const { token } = useAuth();
  const [fetchingData, setFetchingData] = useState(false);
  const [resetOpen, setResetOpen] = useState(false);
  const [resetPassword, setResetPassword] = useState('');
  const [resetting, setResetting] = useState(false);
  const isEdit = Boolean(id);

  const {
    register,
    handleSubmit,
    reset,
    watch,
    formState: { errors, isSubmitting },
  } = useForm<UserFormValues>({
    resolver: zodResolver(
      isEdit ? modifyUserSchema : createUserSchema,
    ) as unknown as Resolver<UserFormValues>,
    defaultValues: {
      email: '',
      password: '',
      role: UserRoleEnum.Writer,
      banned: false,
      fullName: '',
      phone: '',
    },
  });

  const bannedValue = watch('banned');

  const isLoading = isSubmitting || fetchingData;

  const onLoadErrorRef = useRef(onLoadError);
  useEffect(() => {
    onLoadErrorRef.current = onLoadError;
  }, [onLoadError]);

  useEffect(() => {
    // A late response after the drawer closed neither toasts nor reports.
    let cancelled = false;
    if (id) {
      const fetchUser = async () => {
        setFetchingData(true);
        try {
          const response = await authenticatedFetch(
            getApiUrl(`/users/${id}`),
            token,
            { cache: 'no-store' },
          );
          if (cancelled) return;
          if (response && response.ok) {
            const res: { data: AppUserModel } = await response.json();
            if (cancelled) return;
            reset({
              email: res.data.email,
              password: '',
              role: (res.data.role ?? UserRoleEnum.Writer) as UserRole,
              banned: res.data.banned,
              fullName: res.data.fullName ?? '',
              phone: res.data.phone ?? '',
            });
          } else {
            toast.error('Failed to load user');
            onLoadErrorRef.current?.();
          }
        } catch (error) {
          if (cancelled) return;
          console.error('Failed to load user:', error);
          toast.error('Error loading user');
          onLoadErrorRef.current?.();
        } finally {
          if (!cancelled) setFetchingData(false);
        }
      };

      fetchUser();
    } else {
      reset({
        email: '',
        password: '',
        role: UserRoleEnum.Writer,
        banned: false,
        fullName: '',
        phone: '',
      });
    }
    return () => {
      cancelled = true;
    };
  }, [id, reset, token]);

  const onSubmit = async (data: UserFormValues) => {
    try {
      if (id) {
        const updatePayload: ModifyUserFormData = {
          email: data.email,
          role: data.role,
          banned: data.banned,
          fullName: data.fullName || undefined,
          phone: data.phone || undefined,
        };

        const updateResponse = await authenticatedFetch(
          getApiUrl(`/users/${id}`),
          token,
          {
            method: 'PUT',
            headers: {
              'Content-Type': 'application/json',
            },
            body: JSON.stringify(updatePayload),
          },
        );

        if (updateResponse.ok) {
          toast.success('User updated');
          onDone();
        } else {
          const errorData = await updateResponse.json();
          console.error(errorData, updateResponse.status);
          toast.error(errorData?.message ?? 'Failed to update user');
        }
      } else {
        const createPayload: CreateUserFormData = {
          email: data.email,
          password: data.password,
          role: data.role,
          fullName: data.fullName || undefined,
          phone: data.phone || undefined,
        };

        const createResponse = await authenticatedFetch(
          getApiUrl('/users'),
          token,
          {
            method: 'POST',
            headers: {
              'Content-Type': 'application/json',
            },
            body: JSON.stringify(createPayload),
          },
        );

        if (createResponse.ok) {
          toast.success(
            `User created. Share this password securely: ${data.password}`,
            { duration: 30000 },
          );
          onDone();
        } else {
          const errorData = await createResponse.json();
          console.error(errorData, createResponse.status);
          toast.error(errorData?.message ?? 'Failed to create user');
        }
      }
    } catch (error) {
      console.error('Error submitting form:', error);
      toast.error('Network error. Please try again.');
    }
  };

  const onResetPassword = async () => {
    const parsed = resetPasswordSchema.safeParse({ password: resetPassword });
    if (!parsed.success) {
      toast.error(parsed.error.issues[0]?.message ?? 'Invalid password');
      return;
    }
    if (!id) return;
    try {
      setResetting(true);
      const response = await authenticatedFetch(
        getApiUrl(`/users/${id}/reset-password`),
        token,
        {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ password: parsed.data.password }),
        },
      );
      if (response.ok) {
        const res: { data: { temporaryPassword: string } } = await response.json();
        toast.success(
          `Password reset. Share this securely: ${res.data.temporaryPassword}`,
          { duration: 30000 },
        );
        setResetOpen(false);
        setResetPassword('');
        onDone();
      } else {
        const errorData = await response.json();
        toast.error(errorData?.message ?? 'Failed to reset password');
      }
    } catch (error) {
      console.error('Error resetting password:', error);
      toast.error('Network error. Please try again.');
    } finally {
      setResetting(false);
    }
  };

  const errorMessages = Object.values(errors)
    .map((error) => error?.message)
    .filter((message): message is string => Boolean(message));

  return (
    <form onSubmit={handleSubmit(onSubmit)} className="space-y-6 w-full">
      {!isEdit && errorMessages.length > 0 && (
        <div role="alert" className="alert alert-error">
          <div>
            <p className="font-semibold">Fix these fields</p>
            <ul className="list-disc pl-5 text-sm">
              {errorMessages.map((message) => (
                <li key={message}>{message}</li>
              ))}
            </ul>
          </div>
        </div>
      )}

      {/* Identity */}
      <div className="card bg-base-100 shadow-lg border-t-4 border-t-primary hover:shadow-xl transition-shadow duration-300">
        <div className="card-body">
          <div className="flex items-start gap-4">
            <div className="bg-primary/10 p-3 rounded-xl">
              <UserIcon className="w-6 h-6 text-primary" />
            </div>
            <div className="flex-1">
              <h2 className="card-title text-lg">Identity</h2>
              <p className="text-sm text-base-content/60">
                The user's contact details and how they'll be identified in the system
              </p>
            </div>
          </div>

          <div className="divider my-2"></div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <label className="form-control w-full">
              <div className="label py-1">
                <span className="label-text font-medium">Email</span>
              </div>
              <label className={`input input-bordered flex items-center gap-2 w-full focus-within:input-primary ${errors.email ? 'input-error' : ''}`}>
                <Mail className="w-4 h-4 opacity-50 shrink-0" />
                <input
                  type="email"
                  {...register('email')}
                  className="grow bg-transparent border-0 outline-none focus:outline-none"
                  placeholder="user@example.com"
                  disabled={isLoading}
                />
              </label>
              <div className="label py-1">
                <span className={`label-text-alt ${errors.email ? 'text-error' : 'text-base-content/50'}`}>
                  {errors.email?.message ?? 'Used for sign-in and notifications'}
                </span>
              </div>
            </label>

            <label className="form-control w-full">
              <div className="label py-1">
                <span className="label-text font-medium">Full name</span>
              </div>
              <label className={`input input-bordered flex items-center gap-2 w-full focus-within:input-primary ${errors.fullName ? 'input-error' : ''}`}>
                <IdCard className="w-4 h-4 opacity-50 shrink-0" />
                <input
                  type="text"
                  {...register('fullName')}
                  className="grow bg-transparent border-0 outline-none focus:outline-none"
                  placeholder="Alice Example"
                  disabled={isLoading}
                  maxLength={120}
                />
              </label>
              <div className="label py-1">
                <span className={`label-text-alt ${errors.fullName ? 'text-error' : 'text-base-content/50'}`}>
                  {errors.fullName?.message ?? 'Up to 120 characters'}
                </span>
              </div>
            </label>

            <label className="form-control w-full md:col-span-2">
              <div className="label py-1">
                <span className="label-text font-medium">Phone</span>
              </div>
              <label className={`input input-bordered flex items-center gap-2 w-full focus-within:input-primary ${errors.phone ? 'input-error' : ''}`}>
                <Phone className="w-4 h-4 opacity-50 shrink-0" />
                <input
                  type="tel"
                  {...register('phone')}
                  className="grow bg-transparent border-0 outline-none focus:outline-none"
                  placeholder="+14155550100"
                  disabled={isLoading}
                />
              </label>
              <div className="label py-1">
                <span className={`label-text-alt ${errors.phone ? 'text-error' : 'text-base-content/50'}`}>
                  {errors.phone?.message ?? 'Optional · E.164 format, e.g. +14155550100'}
                </span>
              </div>
            </label>
          </div>
        </div>
      </div>

      {/* Credentials (create mode: password) / Security actions (edit mode) */}
      <div className="card bg-base-100 shadow-lg border-t-4 border-t-warning hover:shadow-xl transition-shadow duration-300">
        <div className="card-body">
          <div className="flex items-start gap-4">
            <div className="bg-warning/10 p-3 rounded-xl">
              {isEdit ? (
                <Shield className="w-6 h-6 text-warning" />
              ) : (
                <KeyRound className="w-6 h-6 text-warning" />
              )}
            </div>
            <div className="flex-1">
              <h2 className="card-title text-lg">
                {isEdit ? 'Security actions' : 'Credentials'}
              </h2>
              <p className="text-sm text-base-content/60">
                {isEdit
                  ? 'Ban or reset password for this user. Changes take effect on their next sign-in.'
                  : 'Set the initial password the user will use to sign in.'}
              </p>
            </div>
          </div>

          <div className="divider my-2"></div>

          {!isEdit ? (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <label className="form-control w-full">
                <div className="label py-1">
                  <span className="label-text font-medium">Password</span>
                </div>
                <label className={`input input-bordered flex items-center gap-2 w-full focus-within:input-primary ${errors.password ? 'input-error' : ''}`}>
                  <KeyRound className="w-4 h-4 opacity-50 shrink-0" />
                  <input
                    type="password"
                    {...register('password')}
                    className="grow bg-transparent border-0 outline-none focus:outline-none"
                    placeholder="At least 8 characters"
                    disabled={isLoading}
                  />
                </label>
                <div className="label py-1">
                  <span className={`label-text-alt ${errors.password ? 'text-error' : 'text-base-content/50'}`}>
                    {errors.password?.message ?? 'At least 8 characters · share securely after creation'}
                  </span>
                </div>
              </label>
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              {/* Banned toggle */}
              <div className="form-control w-full">
                <div className="label py-1">
                  <span className="label-text font-medium">Account status</span>
                </div>
                <div className="flex items-center justify-between gap-3 px-4 py-3 rounded-xl border border-base-300 bg-base-100">
                  <span className="flex items-center gap-2 text-sm">
                    {bannedValue ? (
                      <ShieldOff className="w-4 h-4 text-error" />
                    ) : (
                      <Shield className="w-4 h-4 text-success" />
                    )}
                    <span className="font-medium">{bannedValue ? 'Banned' : 'Active'}</span>
                  </span>
                  <input
                    type="checkbox"
                    {...register('banned')}
                    className="toggle toggle-error"
                    disabled={isLoading || isSelf}
                    aria-label="Ban this user"
                  />
                </div>
                <div className="label py-1">
                  <span className={`label-text-alt ${errors.banned ? 'text-error' : 'text-base-content/60'}`}>
                    {errors.banned?.message ??
                      (isSelf ? "You can't ban your own account" : 'Banned users cannot sign in until reinstated')}
                  </span>
                </div>
              </div>

              {/* Reset password */}
              <div className="form-control w-full">
                <div className="label py-1">
                  <span className="label-text font-medium">Reset password</span>
                </div>
                <div className="flex items-center justify-between gap-3 px-4 py-3 rounded-xl border border-base-300 bg-base-100">
                  <span className="flex items-center gap-2 text-sm text-base-content/70">
                    <KeyRound className="w-4 h-4 opacity-60" />
                    <span>Force a new password</span>
                  </span>
                  <button
                    type="button"
                    className="btn btn-sm btn-outline btn-warning min-h-11 gap-2"
                    onClick={() => setResetOpen(true)}
                    disabled={isLoading}
                  >
                    <KeyRound className="w-3.5 h-3.5" />
                    Reset
                  </button>
                </div>
                <div className="label py-1">
                  <span className="label-text-alt text-base-content/50">
                    You'll see the new temporary password once after submission
                  </span>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Authorisation */}
      <div className="card bg-base-100 shadow-lg border-t-4 border-t-secondary hover:shadow-xl transition-shadow duration-300">
        <div className="card-body">
          <div className="flex items-start gap-4">
            <div className="bg-secondary/10 p-3 rounded-xl">
              <ShieldCheck className="w-6 h-6 text-secondary" />
            </div>
            <div className="flex-1">
              <h2 className="card-title text-lg">Authorisation</h2>
              <p className="text-sm text-base-content/60">
                What this user is allowed to do inside the CMS
              </p>
            </div>
          </div>

          <div className="divider my-2"></div>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <label className="form-control w-full">
              <div className="label py-1">
                <span className="label-text font-medium">Role</span>
              </div>
              <select
                {...register('role')}
                className={`select select-bordered w-full focus:select-primary ${errors.role ? 'select-error' : ''}`}
                disabled={isLoading}
              >
                <option value={UserRoleEnum.Administrator}>Administrator</option>
                <option value={UserRoleEnum.Writer}>Writer</option>
              </select>
              <div className="label py-1">
                <span className={`label-text-alt ${errors.role ? 'text-error' : 'text-base-content/50'}`}>
                  {errors.role?.message ?? 'Administrators can manage users and all content'}
                </span>
              </div>
            </label>
          </div>
        </div>
      </div>

      {resetOpen && (
        <ModalDialog
          labelledBy="reset-password-title"
          onClose={() => {
            setResetOpen(false);
            setResetPassword('');
          }}
        >
          <div className="modal-box">
            <h3 id="reset-password-title" className="font-bold text-lg">Reset password</h3>
            <p className="py-2 text-sm text-base-content/60">
              Set a new password for this user. You will see it once after submission; share it
              with the user out-of-band.
            </p>
            <label className="form-control w-full">
              <div className="label">
                <span className="label-text font-medium">New password</span>
              </div>
              <input
                type="password"
                className="input input-bordered w-full"
                placeholder="At least 8 characters"
                value={resetPassword}
                onChange={(e) => setResetPassword(e.target.value)}
                onKeyDown={(e) => {
                  // The dialog sits inside the user <form>: Enter here resets, never submits the user form.
                  if (e.key !== 'Enter') return;
                  e.preventDefault();
                  void onResetPassword();
                }}
                disabled={resetting}
              />
            </label>
            <div className="modal-action">
              <button
                type="button"
                className="btn btn-ghost"
                data-autofocus
                onClick={() => {
                  setResetOpen(false);
                  setResetPassword('');
                }}
                disabled={resetting}
              >
                Cancel
              </button>
              <button
                type="button"
                className="btn btn-warning"
                onClick={onResetPassword}
                disabled={resetting}
              >
                {resetting ? (
                  <>
                    <span className="loading loading-spinner loading-sm"></span>
                    Resetting...
                  </>
                ) : (
                  'Reset password'
                )}
              </button>
            </div>
          </div>
        </ModalDialog>
      )}

      <div className="sticky bottom-0 z-10 bg-base-100 border-t border-base-300 py-4 flex justify-end gap-2">
        <button type="button" className="btn btn-ghost" onClick={onCancel} disabled={isLoading}>
          Cancel
        </button>
        <button type="submit" className="btn btn-primary" disabled={isLoading}>
          {isSubmitting && <span className="loading loading-spinner loading-sm" aria-hidden="true"></span>}
          {isEdit ? 'Save changes' : 'Create user'}
        </button>
      </div>
    </form>
  );
}
