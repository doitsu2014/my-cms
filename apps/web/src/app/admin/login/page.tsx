import { useEffect, useState } from 'react';
import { useForm } from 'react-hook-form';
import { zodResolver } from '@hookform/resolvers/zod';
import { useSearchParams } from 'react-router-dom';
import { LogIn, Mail, Lock } from 'lucide-react';
import { toast } from 'sonner';
import { LoginSchema, type LoginInput } from './schema';
import { getSupabaseClient } from '@/auth/supabase';
import { beginSignIn } from '@/auth/admin-oauth';
import {
  isOAuthAuthorizeReturn,
  oauthHandoffBase,
  submitOAuthHandoff,
} from '@/auth/oauth-handoff';

const MAX_CLIENT_NAME = 100;
const ADMIN_CLIENT_ID = 'cms-admin';

/** `client_id` of the authorization request carried in `from`. */
function clientIdOf(from: string): string | null {
  return new URLSearchParams(from.split('?')[1] ?? '').get('client_id');
}

/** Display-only, attacker-chosen: rendered as text and truncated (S1a). */
function truncateName(name: string | null): string {
  return Array.from(name ?? '')
    .slice(0, MAX_CLIENT_NAME)
    .join('');
}

type ExistingSession = { token: string; email: string };

function Stepper({ steps }: { steps: string[] }) {
  return (
    <ol className="steps w-full mb-4 text-sm" aria-label="Progress">
      {steps.map((step, i) => (
        <li key={step} className={`step ${i === 0 ? 'step-primary' : ''}`}>
          {step}
        </li>
      ))}
    </ol>
  );
}

export default function AdminLoginPage() {
  const [searchParams] = useSearchParams();
  const from = searchParams.get('from') ?? '/admin';
  const oauthReturn = isOAuthAuthorizeReturn(from);
  const mcpConnect = oauthReturn && clientIdOf(from) !== ADMIN_CLIENT_ID;
  const signedOut = searchParams.get('signed_out') === '1';
  const switchAccount = searchParams.get('switch') === '1';
  const clientName = truncateName(searchParams.get('client_name'));
  const [existing, setExisting] = useState<ExistingSession | null>(null);
  const [handingOff, setHandingOff] = useState(false);

  // The admin itself signs in through the authorization server (D7): without an OAuth
  // `from`, start that flow, unless the user just signed out.
  useEffect(() => {
    if (!oauthReturn && !signedOut) void beginSignIn(from);
  }, [oauthReturn, signedOut, from]);

  // An already signed-in visitor gets a button, never an automatic submit (no loop).
  // `switch=1` ("Not you?") signs GoTrue out first so the form is shown.
  useEffect(() => {
    if (!oauthReturn) return;
    let active = true;
    const auth = getSupabaseClient().auth;
    const load = async () => {
      if (switchAccount) {
        await auth.signOut();
        return;
      }
      const { data } = await auth.getSession();
      const session = data.session;
      if (active && session?.access_token) {
        setExisting({ token: session.access_token, email: session.user?.email ?? '' });
      }
    };
    void load();
    return () => {
      active = false;
    };
  }, [oauthReturn, switchAccount]);

  const handOff = (accessToken: string) => {
    setHandingOff(true);
    submitOAuthHandoff(oauthHandoffBase(), accessToken, from);
  };

  const switchToAnotherAccount = async () => {
    await getSupabaseClient().auth.signOut();
    setExisting(null);
  };

  const {
    register,
    handleSubmit,
    formState: { errors, isSubmitting },
  } = useForm<LoginInput>({
    resolver: zodResolver(LoginSchema),
  });

  const onSubmit = async (data: LoginInput) => {
    const { data: signIn, error } = await getSupabaseClient().auth.signInWithPassword({
      email: data.email,
      password: data.password,
    });

    if (error) {
      toast.error(error.message);
      return;
    }

    const accessToken = signIn?.session?.access_token;
    if (!accessToken) {
      toast.error('Sign-in did not return a session. Try again.');
      return;
    }
    handOff(accessToken);
  };

  const submitLabel = 'Sign in and continue';

  const loginForm = (
    <form onSubmit={handleSubmit(onSubmit)} className="space-y-4" noValidate>
      <fieldset disabled={handingOff} className="space-y-4">
        <div className="form-control">
          <label className="label" htmlFor="email">
            <span className="label-text">Email</span>
          </label>
          <div className="join w-full">
            <span className="join-item btn btn-square btn-ghost no-animation pointer-events-none">
              <Mail className="w-4 h-4" />
            </span>
            <input
              id="email"
              type="email"
              autoComplete="email"
              className={`input input-bordered join-item w-full ${errors.email ? 'input-error' : ''}`}
              placeholder="you@example.com"
              {...register('email')}
            />
          </div>
          {errors.email && (
            <span className="label-text-alt text-error mt-1">{errors.email.message}</span>
          )}
        </div>

        <div className="form-control">
          <label className="label" htmlFor="password">
            <span className="label-text">Password</span>
          </label>
          <div className="join w-full">
            <span className="join-item btn btn-square btn-ghost no-animation pointer-events-none">
              <Lock className="w-4 h-4" />
            </span>
            <input
              id="password"
              type="password"
              autoComplete="current-password"
              className={`input input-bordered join-item w-full ${errors.password ? 'input-error' : ''}`}
              placeholder="••••••••"
              {...register('password')}
            />
          </div>
          {errors.password && (
            <span className="label-text-alt text-error mt-1">{errors.password.message}</span>
          )}
        </div>

        <button type="submit" className="btn btn-primary w-full" disabled={isSubmitting}>
          {isSubmitting ? (
            <span className="loading loading-spinner" />
          ) : (
            <>
              <LogIn className="w-4 h-4" />
              {submitLabel}
            </>
          )}
        </button>
      </fieldset>
    </form>
  );

  const handoffState = handingOff && (
    <div className="text-center space-y-3 my-4" role="status">
      <span className="loading loading-spinner loading-md" aria-hidden="true" />
      <p className="font-medium">Taking you to the permission review…</p>
      <button type="button" className="btn btn-ghost btn-sm" onClick={() => setHandingOff(false)}>
        Stuck here? Try again
      </button>
    </div>
  );

  const continueCard = existing && (
    <div className="space-y-3 mb-4">
      <button
        type="button"
        className="btn btn-primary w-full"
        disabled={handingOff}
        onClick={() => handOff(existing.token)}
      >
        Continue as {existing.email}
      </button>
      <p className="text-center text-sm text-gray-500">or</p>
      <button
        type="button"
        className="btn btn-ghost w-full"
        disabled={handingOff}
        onClick={() => void switchToAnotherAccount()}
      >
        Use another account
      </button>
    </div>
  );

  if (mcpConnect) {
    return (
      <div className="flex items-center justify-center min-h-screen bg-base-200 p-4">
        <div className="card bg-base-100 shadow-xl w-full max-w-md">
          <div className="card-body">
            <Stepper steps={['Sign in', 'Review', 'Done']} />
            <h1 className="card-title text-2xl justify-center">Connect an app to My CMS</h1>
            <p className="text-center text-gray-500 mb-2">
              Sign in to review what this app is asking for. Nothing is shared until you allow it.
            </p>
            <div className="flex items-center gap-2 rounded-box border border-base-300 p-3 mb-4">
              <span className="font-semibold break-all">{clientName || 'An app'}</span>
              <span className="badge badge-warning badge-outline">not verified</span>
              <span className="text-xs text-gray-500 ml-auto">Name provided by the app</span>
            </div>
            {handoffState}
            {existing ? continueCard : loginForm}
          </div>
        </div>
      </div>
    );
  }

  if (!oauthReturn) {
    return (
      <div className="flex items-center justify-center min-h-screen bg-base-200 p-4">
        <div className="card bg-base-100 shadow-xl w-full max-w-md">
          <div className="card-body items-center text-center">
            {signedOut ? (
              <>
                <h1 className="card-title text-2xl">Signed out</h1>
                <p className="text-gray-500">You signed out of My CMS on this tab.</p>
                <button
                  type="button"
                  className="btn btn-primary mt-2"
                  onClick={() => void beginSignIn('/admin')}
                >
                  <LogIn className="w-4 h-4" />
                  Sign in
                </button>
              </>
            ) : (
              <p role="status">Taking you to sign in…</p>
            )}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex items-center justify-center min-h-screen bg-base-200 p-4">
      <div className="card bg-base-100 shadow-xl w-full max-w-md">
        <div className="card-body">
          <Stepper steps={['Sign in', 'Verify access', 'Open admin']} />
          <h1 className="card-title text-2xl justify-center">Sign in to My CMS</h1>
          <p className="text-center text-gray-500 mb-4">
            Sign in with your CMS account to open the admin.
          </p>
          {handoffState}
          {existing ? continueCard : loginForm}
        </div>
      </div>
    </div>
  );
}
