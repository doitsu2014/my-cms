import React, { useEffect, type ReactNode } from 'react';
import { useLocation } from 'react-router-dom';
import { useAuth } from './AuthContext';
import { beginSignIn } from './admin-oauth';

interface ProtectedRouteProps {
  children: ReactNode;
}

/** Waits for a CMS token; a signed-out visitor starts the sign-in at the authorization
 * server and comes back here (initial sign-in, so there are no edits to keep). */
export const ProtectedRoute: React.FC<ProtectedRouteProps> = ({ children }) => {
  const { authenticated, loading } = useAuth();
  const location = useLocation();
  const signInNeeded = !loading && !authenticated;

  useEffect(() => {
    if (signInNeeded) void beginSignIn(location.pathname + location.search);
  }, [signInNeeded, location.pathname, location.search]);

  if (loading || !authenticated) {
    return (
      <div className="flex items-center justify-center min-h-screen">
        <div className="text-center">
          <div className="loading loading-spinner loading-lg"></div>
          <p className="mt-4 text-gray-600">{loading ? 'Loading...' : 'Signing you in…'}</p>
        </div>
      </div>
    );
  }

  return <>{children}</>;
};
