import React, { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import {
  beginSignIn,
  fetchMe,
  getCmsAccessToken,
  on,
  refresh,
  setCurrentUser,
  signOut as signOutOfCms,
  startReauth,
  type Me,
} from "./admin-oauth";
import SessionModal, { type SessionState } from "./SessionModal";

/** `/oauth/me` adapted to the fields the admin pages already read. */
type CmsUser = { id: string; email: string | null; roles: string[] };

interface AuthContextType {
  user: CmsUser | null;
  session: { access_token: string } | null;
  isLoading: boolean;
  getAccessToken: () => Promise<string | null>;
  signOut: () => Promise<void>;

  authenticated: boolean;
  loading: boolean;
  token: string | null;
  userInfo: {
    id?: string;
    name?: string;
    email?: string;
    username?: string;
    picture?: string;
    roles: string[];
  } | null;
  login: () => void;
  logout: () => Promise<void>;
}

const AuthContext = createContext<AuthContextType | null>(null);

/** The only token source of the admin site (D7): the CMS access token in memory, else a
 * refresh from `sessionStorage`, else signed out. Session problems open `SessionModal`
 * over the current page, which keeps its state. */
export function AuthProvider({ children }: { children: React.ReactNode }) {
  const navigate = useNavigate();
  const [token, setToken] = useState<string | null>(getCmsAccessToken());
  const [me, setMe] = useState<Me | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [modal, setModal] = useState<SessionState | null>(null);
  const [meLoading, setMeLoading] = useState(false);
  const meRef = useRef<Me | null>(null);
  const initializing = useRef(true);

  const loadMe = useCallback(async () => {
    setMeLoading(true);
    try {
      const next = await fetchMe();
      meRef.current = next;
      setCurrentUser(next);
      setMe(next);
    } catch {
      // the session events report what went wrong
    } finally {
      setMeLoading(false);
    }
  }, []);

  useEffect(() => {
    const offs = [
      on("token", (next) => {
        setToken(next);
        if (next && !meRef.current) void loadMe();
      }),
      on("expired", () => {
        if (!initializing.current && meRef.current) setModal({ kind: "expired" });
      }),
      on("access-changed", () => setModal({ kind: "access-changed" })),
      on("popup-blocked", (url) => setModal({ kind: "popup-blocked", url })),
      on("wrong-account", (accounts) => setModal({ kind: "wrong-account", ...accounts })),
      on("reauth-done", (next) => {
        meRef.current = next;
        setMe(next);
        setModal(null);
      }),
    ];
    void (async () => {
      if (getCmsAccessToken() || (await refresh())) await loadMe();
      initializing.current = false;
      setIsLoading(false);
    })();
    return () => offs.forEach((off) => off());
  }, [loadMe]);

  const signOut = useCallback(() => signOutOfCms(), []);

  const signInAgain = (options?: { switchAccount?: boolean }) => {
    setModal({ kind: "waiting" });
    void startReauth(options);
  };

  const user: CmsUser | null = me
    ? { id: me.sub, email: me.email, roles: me.roles }
    : null;

  const userInfo: AuthContextType["userInfo"] = me
    ? { id: me.sub, email: me.email ?? undefined, roles: me.roles }
    : null;

  if (isLoading) {
    return (
      <div className="flex items-center justify-center min-h-screen">
        <div className="text-center">
          <div className="loading loading-spinner loading-lg"></div>
          <p className="mt-4 text-gray-600">Authenticating...</p>
        </div>
      </div>
    );
  }

  return (
    <AuthContext.Provider
      value={{
        user,
        session: token ? { access_token: token } : null,
        isLoading,
        getAccessToken: async () => getCmsAccessToken(),
        signOut,
        authenticated: !!me,
        loading: isLoading || meLoading,
        token,
        userInfo,
        login: () => void beginSignIn("/admin"),
        logout: signOut,
      }}
    >
      {children}
      {modal && (
        <SessionModal
          state={modal}
          onSignInAgain={signInAgain}
          onSignOut={() => void signOut()}
          onDashboard={() => {
            setModal(null);
            navigate("/admin");
          }}
        />
      )}
    </AuthContext.Provider>
  );
}

// eslint-disable-next-line react-refresh/only-export-components -- hook is the public API of this context module
export function useAuth() {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error("useAuth must be used within AuthProvider");
  return ctx;
}
