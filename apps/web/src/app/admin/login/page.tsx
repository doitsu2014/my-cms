import { useEffect, useState } from 'react';
import { useForm } from 'react-hook-form';
import { zodResolver } from '@hookform/resolvers/zod';
import { useNavigate, useSearchParams } from 'react-router-dom';
import { LogIn, Mail, Lock } from 'lucide-react';
import { toast } from 'sonner';
import { LoginSchema, type LoginInput } from './schema';
import { getSupabaseClient } from '@/auth/supabase';
import {
  isOAuthAuthorizeReturn,
  oauthHandoffBase,
  submitOAuthHandoff,
} from '@/auth/oauth-handoff';

export default function AdminLoginPage() {
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const from = searchParams.get('from') ?? '/admin';
  const oauthReturn = isOAuthAuthorizeReturn(from);
  const [signedInToken, setSignedInToken] = useState<string | null>(null);
  const [handingOff, setHandingOff] = useState(false);

  // An already signed-in visitor gets a button, never an automatic submit (no loop).
  useEffect(() => {
    if (!oauthReturn) return;
    let active = true;
    void getSupabaseClient()
      .auth.getSession()
      .then(({ data }) => {
        if (active) setSignedInToken(data.session?.access_token ?? null);
      });
    return () => {
      active = false;
    };
  }, [oauthReturn]);

  const handOff = (accessToken: string) => {
    setHandingOff(true);
    submitOAuthHandoff(oauthHandoffBase(), accessToken, from);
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

    if (oauthReturn) {
      const accessToken = signIn?.session?.access_token;
      if (!accessToken) {
        toast.error('Sign-in did not return a session. Try again.');
        return;
      }
      handOff(accessToken);
      return;
    }

    navigate(from, { replace: true });
  };

  return (
    <div className="flex items-center justify-center min-h-screen bg-base-200 p-4">
      <div className="card bg-base-100 shadow-xl w-full max-w-md">
        <div className="card-body">
          <h1 className="card-title text-2xl justify-center">
            <LogIn className="w-6 h-6" />
            Sign in
          </h1>
          <p className="text-center text-gray-500 mb-4">
            Enter your email and password to access the admin panel.
          </p>

          {oauthReturn && (
            <div className="alert alert-info mb-4" role="note">
              An MCP client asked to connect to this CMS. Sign in to review and allow or deny
              the request.
            </div>
          )}

          {oauthReturn && signedInToken && (
            <button
              type="button"
              className="btn btn-secondary w-full mb-4"
              disabled={handingOff}
              onClick={() => handOff(signedInToken)}
            >
              Continue to authorization
            </button>
          )}

          <p className="sr-only" aria-live="polite">
            {handingOff ? 'Continuing to the authorization page…' : ''}
          </p>

          <form onSubmit={handleSubmit(onSubmit)} className="space-y-4" noValidate>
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
                <span className="label-text-alt text-error mt-1">
                  {errors.email.message}
                </span>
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
                <span className="label-text-alt text-error mt-1">
                  {errors.password.message}
                </span>
              )}
            </div>

            <button
              type="submit"
              className="btn btn-primary w-full"
              disabled={isSubmitting}
            >
              {isSubmitting ? (
                <span className="loading loading-spinner" />
              ) : (
                <>
                  <LogIn className="w-4 h-4" />
                  Sign in
                </>
              )}
            </button>
          </form>
        </div>
      </div>
    </div>
  );
}
