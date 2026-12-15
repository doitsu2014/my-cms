# Auth + MCP connect: UX/UI improvement plan

Date: 2026-12-15 · Status: **reviewed** (decisions 2026-12-15)
Scope: the browser parts of the MCP OAuth flow served by `domain_auth`
(`/oauth/*`) and the web admin (`/admin/login`, `/admin/mcp`). The admin
website's own sign-in also moves onto the same OAuth flow (§6, decided
2026-12-15: "Full: the admin site becomes an OAuth client").
Mockups: [auth-mcp-ux-mockups.html](auth-mcp-ux-mockups.html). Open it in a browser.
Related: [structure report](auth-mcp-structure-report.md) (backend refactor, independent of this plan).

## 1. Flow overview (as built today)

```mermaid
sequenceDiagram
    autonumber
    actor U as User
    participant C as MCP client<br/>(e.g. Claude Desktop)
    participant B as Browser
    participant W as Web admin<br/>/admin/login
    participant G as Supabase GoTrue
    participant A as domain_auth<br/>/oauth/*
    participant R as Supabase Admin API<br/>(role lookup)
    participant M as domain_mcp<br/>/mcp

    C->>M: POST /mcp initialize (no token)
    M-->>C: 401 WWW-Authenticate (resource_metadata, scope=mcp:read)
    C->>A: GET /.well-known/oauth-protected-resource/mcp
    C->>A: GET /.well-known/oauth-authorization-server
    C->>A: POST /oauth/register (DCR: name, redirect_uris)
    A-->>C: client_id
    C->>B: open /oauth/authorize?client_id&redirect_uri&code_challenge(S256)&state

    rect rgb(255, 244, 230)
    Note over B,A: UX step 1: Sign in
    B->>A: GET /oauth/authorize
    A-->>B: 302 /admin/login?from=/oauth/authorize?...  (no oauth_session cookie)
    U->>W: email + password  (or "Continue to authorization" if already signed in)
    W->>G: signInWithPassword
    G-->>W: GoTrue access token
    end

    rect rgb(230, 244, 255)
    Note over B,A: UX step 2: Handoff (invisible today)
    W->>A: hidden form POST /oauth/session (access_token, return_to)
    A->>A: check Origin, return_to, JWT
    A-->>B: 303 return_to + Set-Cookie oauth_session (HttpOnly, /oauth, 10 min)
    end

    rect rgb(235, 250, 235)
    Note over B,R: UX step 3: Consent
    B->>A: GET /oauth/authorize (with cookie)
    A->>R: current roles of sub (writer / admin?)
    R-->>A: roles
    A-->>B: consent page + csrf cookie
    U->>A: POST /oauth/authorize decision=allow|deny (csrf, Origin)
    A->>R: re-check roles
    A-->>B: 302 redirect_uri?code&state  (cookie cleared)
    end

    rect rgb(245, 235, 250)
    Note over B,C: UX step 4: Return to the client
    B->>C: redirect_uri (loopback / app scheme) delivers code
    C->>A: POST /oauth/token (code + code_verifier)
    A->>R: re-check roles
    A-->>C: access_token (1 h) + refresh_token (8 h, rotating)
    end

    C->>M: POST /mcp (Bearer access_token)
    M->>A: verify access token (audience = /mcp)
    M->>R: current roles
    M-->>C: tools/list, tools/call ...

    Note over U,M: UX step 6: Manage access later in /admin/mcp<br/>(today: only the mcp_ fallback credentials are listed)
```

Error exits happen at every step and are UX step 5 (see §2).

## 2. Steps, current problems, proposals

| # | Step | Today | Proposal | Mockup |
|---|---|---|---|---|
| 1 | **Sign in** `/admin/login?from=/oauth/…` | Generic "Sign in to the admin panel" card with an info alert added. The user isn't told *which* client is asking. An already signed-in user gets a secondary button above an empty login form, so it's unclear which one to use. | A dedicated OAuth variant: header "Connect an app to My CMS", a step indicator (Sign in → Review → Done). If a session exists, show a **"Continue as {email}"** primary card with a "Use another account" link, and hide the form until that link is clicked. | S1a, S1b |
| 2 | **Handoff** (`POST /oauth/session`) | Nothing visible. The only feedback is screen-reader text. Failures return **plain-text** bodies (`invalid token`, `origin not allowed`) on a blank white page. | A visible "Continuing to authorization…" state on the login card (spinner, disabled form). Server refusals render the shared error page (S5) with a "Sign in again" action. | S2 |
| 3 | **Consent** `GET /oauth/authorize` | Unstyled HTML: raw `mcp:read` scope and the resource URL, two bare buttons, no account shown, no CMS branding. | A styled, self-contained page (inline CSS, no external assets, so CSP stays simple). It shows: the client name with a "not verified" badge, the redirect host, **"Signed in as {email} · Not you?"**, the permissions in plain language ("Read posts, categories, tags"; and if `MCP_MUTATIONS_ENABLED`, "Create and edit drafts"), and **Allow** (primary) / **Deny** (secondary). | S3 |
| 4 | **Return to client** | Immediate 302 to `redirect_uri`. The browser tab then shows whatever the client renders, often a bare "you can close this". | After **Allow**, render a short "Access granted, returning to {client}…" page that forwards to `redirect_uri?code&state` (meta refresh about 1 s, plus a "Return to app now" button). **Deny** still redirects immediately with `error=access_denied`. Not shown for the first-party `cms-admin` client (§6). | S4 |
| 5 | **Errors** | Mix of plain text (`too many requests`, session refusals) and the unstyled `error_html` with developer wording ("invalid redirect_uri", "access_denied"). | One branded error template (same CSS as S3) with a human title, one-line reason, and **one next action**. See the table below. | S5 |
| 6 | **Manage access** `/admin/mcp` | A long paragraph of protocol text (`/.well-known/...`, `MCP_RESOURCE_URL`), the upgrade warning, and fallback credentials listed with only "Expires …". OAuth-connected apps are not visible and **cannot be revoked by the user**. | Restructure into three blocks: **(1) Connect**: the server URL with Copy, plus 3 numbered steps; protocol detail goes in a collapsed "Technical details". **(2) Connected apps**: one row per OAuth client with name, connected on, last used, Revoke. **(3) Fallback credentials**: collapsed by default, with status badges and created/expires dates. | S6 |

### Error copy (S5)

| Condition (source) | Title | Message | Action |
|---|---|---|---|
| unknown client / bad `redirect_uri` (`authorize.rs`) | This link isn't valid | The app sent an authorization request this CMS doesn't recognise. Start the connection again from your app. | — (no redirect, by design R11a) |
| no writer/admin role | You don't have access | Your account needs the Writer or Administrator role to connect apps. Ask an administrator. | Sign out / use another account |
| CSRF / Origin failure | This page expired | For your security, reload the request from your app. | — |
| `invalid token` on `/oauth/session` | Your sign-in expired | Sign in again to continue. | Sign in again (→ `/admin/login?from=…`) |
| 429 | Too many attempts | Wait a minute, then try again. | — |
| 500 | Something went wrong | Try again in a moment. | Retry |

## 3. Backend/frontend changes implied

| Change | Where | Size |
|---|---|---|
| OAuth-mode login variant + "Continue as" card + handoff state | `apps/web/src/app/admin/login/page.tsx` | S |
| Pass the client name to the login page | `authorize.rs`: add `client_name` to the login redirect. It is display-only, rendered as text (never HTML), truncated to 100 chars, and always labelled "not verified". | S |
| "Access granted" page (S4) | `authorize.rs` `authorize_post`: on allow for non-first-party clients, return an HTML page instead of a 302. The forward URL is the registered `redirect_uri` that is already validated, HTML-escaped. | S |
| Styled consent + error template, plain-language scopes, signed-in email | `oauth/consent_page.rs`, `authorize.rs`, `session.rs` (route `refuse` + `too_many` through `error_html`) | M |
| "Connected apps" list + revoke | **New**: `GET /oauth/grants` and `DELETE /oauth/grants/{client_id}` (revoke all of the caller's access and refresh tokens for that client) in `domain_auth`. Scoped to the caller's own `sub`; first-party clients (`cms-admin`) are not listed. "Last used" needs a `last_used_at` column on access tokens, written at most once a minute. UI in `admin/mcp/page.tsx`. | M |
| `/admin/mcp` restructure | `admin/mcp/page.tsx` | S |

No change to the protocol, token lifetimes or security checks (CSRF, Origin,
PKCE, role re-checks). This is presentation only, plus the S4 page and the one new grants API.

## 4. Decisions (decided 2026-12-15)

1. **Show the client name on the login page: yes.** Always labelled "not verified", the same as on consent.
2. **Step 4 interstitial: yes.** It's shown after Allow for third-party clients only; Deny and `cms-admin` redirect immediately.
3. **Connected apps + revoke: yes, in this plan** (P2).
4. **Consent and error pages stay server-rendered** by `domain_auth`, restyled
   with hand-written inline CSS that matches the admin's daisyUI look. CSRF,
   Origin and cookie handling don't move.

## 5. Phasing

1. **P1 (no new API):** S1 (with client name), S2, S3, S4, S5. This fixes the main "where am I / what am I approving" confusion.
2. **P2:** S6 restructure, plus Connected apps (new grants API).
3. **P3:** admin website on the OAuth flow (§6), in its own rollout steps (§6.5).

## 6. Admin website sign-in follows the MCP flow

### 6.1 Today vs. target

| | Today (admin) | MCP (today) | Target (admin) |
|---|---|---|---|
| Who signs in | SPA calls GoTrue `signInWithPassword` directly | `/oauth/authorize` → login page → `/oauth/session` → consent | **Same as MCP** |
| Token the API sees | GoTrue JWT (in Supabase client localStorage) | Opaque CMS access token, audience `/mcp` | Opaque CMS access token, audience = **API resource** |
| Role check | JWT `app_metadata` claims, stale until the JWT refreshes | Live lookup (Supabase Admin API) on every check | **Live lookup** (short cache, §6.3) |
| Gateway layer | `SupabaseAuthLayer` (`auth_layer_from_env`) | `verify_bearer` in `domain_mcp` | New `CmsTokenLayer` in `domain_auth` |
| Sign out | GoTrue `signOut` | `/oauth/revoke` | `/oauth/revoke` + GoTrue `signOut` |

The result is one sign-in page, one authorization server, one token model and
one role rule for both humans in the admin site and AI apps. GoTrue stays as
the identity check behind the login page only.

### 6.2 Admin sign-in sequence (target)

```mermaid
sequenceDiagram
    autonumber
    actor U as User
    participant S as Admin SPA<br/>/admin/*
    participant L as Login page<br/>/admin/login
    participant G as Supabase GoTrue
    participant A as domain_auth<br/>/oauth/*
    participant R as Supabase Admin API<br/>(role lookup)
    participant API as Gateway API<br/>(CmsTokenLayer)

    U->>S: open /admin/posts
    S->>S: no CMS token in memory → create PKCE verifier + state (sessionStorage)
    S->>A: GET /oauth/authorize?client_id=cms-admin&redirect_uri=/admin/auth/callback<br/>&resource=<API>&code_challenge&state
    alt no oauth_session cookie
        A-->>L: 302 /admin/login?from=/oauth/authorize?...
        Note over L,G: Same screens as MCP (S1a / S1b / S2)
        U->>L: credentials, or "Continue as {email}"
        L->>G: signInWithPassword (only when there is no GoTrue session)
        L->>A: POST /oauth/session (GoTrue token, return_to)
        A-->>S: 303 /oauth/authorize?... + oauth_session cookie
    end
    A->>R: current roles of sub
    alt writer or admin
        Note over A: cms-admin is first-party → consent skipped (role check still runs)
        A-->>S: 302 /admin/auth/callback?code&state
    else no CMS role
        A-->>S: S5 "You don't have access"
    end
    S->>S: S7 "Signing you in…" (check state)
    S->>A: POST /oauth/token (code + code_verifier)
    A->>R: re-check roles
    A-->>S: access_token (1 h) + refresh_token (rotating)
    S->>S: access token in memory, refresh token in sessionStorage
    S->>S: return to /admin/posts

    loop every API call
        S->>API: Bearer CMS access token
        API->>A: verify token (audience = API resource)
        API->>R: current roles (cached ≤ 30 s)
        API-->>S: 200, or 401 / 403
    end

    opt access token expiring or 401
        S->>A: POST /oauth/token grant_type=refresh_token
        A->>R: re-check roles
        A-->>S: new pair, or 400 → S8 "Session expired" → restart at step 3
    end

    U->>S: Sign out
    S->>A: POST /oauth/revoke (refresh token)
    S->>G: signOut (ends the GoTrue session, so "Continue as" disappears)
```

### 6.3 Design

- **First-party client `cms-admin`.** A migration seeds it with a fixed `redirect_uri`
  (`{WEB_ORIGIN}/admin/auth/callback`) and a `first_party` column. Only first-party
  clients skip consent. Dynamic client registration can never set the flag. The role
  check, CSRF and Origin checks still run.
- **Two resources, two audiences.** Admin tokens are bound to a new
  `CMS_API_RESOURCE_URL` and MCP tokens stay bound to `MCP_RESOURCE_URL`. The store
  already checks the audience, so an MCP token can't call the admin API and the
  reverse is also true.
- **`CmsTokenLayer` (in `domain_auth`).** It replaces `SupabaseAuthLayer` on the
  `protected` and `administrator` mounts. It reads the Bearer token, calls
  `verify_access_token(audience = API)`, does the live role lookup, inserts
  `AuthenticatedActor` (same extension as today, so handlers don't change), and
  keeps the same required-role lists. This builds on the facade from
  structure-report F1/F3.
- **Role lookup cost.** Each request costs one indexed DB read plus a role lookup.
  Roles are cached per `sub` for 30 s. The ceiling: a role removal takes up to 30 s
  to apply, which is still far better than today's JWT claims that stay stale until
  the JWT refreshes.
- **SPA.** `AuthContext` becomes the only token source: PKCE via `crypto.subtle` (no
  new library), a new `/admin/auth/callback` route, silent refresh before expiry,
  one retry on 401; if refresh then fails, show the S8 modal over the current
  page and re-authorize without leaving it (popup or new tab), so unsaved edits
  are kept (decided 2026-12-15, overrides a full redirect). `createAuthHeaders` is
  unchanged. `ProtectedRoute` waits for a CMS token instead of a GoTrue session.
- **The GoTrue session becomes the "identity session"** and is used only by the login
  page. It powers S1b "Continue as" for both the admin site and MCP apps.
- **CORS.** `/oauth/token` and `/oauth/revoke` must allow the web origin when the
  API is on another origin.
- **Unchanged.** MCP still rejects GoTrue JWTs. `domain_user` still uses the
  service-role key server-side. The Supabase debug menu stays dev-only.

### 6.4 New screens

| Id | Screen | Mockup |
|---|---|---|
| S7 | `/admin/auth/callback`: "Signing you in…", plus a callback error (state mismatch or code reused) with "Start again" | S7 |
| S8 | In-app session states: "Session expired, sign in again" (refresh failed) and "Your access changed" (403 after a role removal) | S8 |
| — | Login, handoff and errors reuse S1a/S1b, S2 and S5. Consent (S3) is never shown for `cms-admin`. | — |

### 6.5 Rollout (each step is one PR)

1. `domain_auth`: add `first_party` + seed `cms-admin`, add `CMS_API_RESOURCE_URL`, `CmsTokenLayer` and the role cache. The gateway accepts **both** tokens behind `ADMIN_AUTH_MODE=both`.
2. Web: PKCE, callback, `AuthContext` switch, refresh, sign out (S7, S8).
3. Flip to `ADMIN_AUTH_MODE=oauth` and remove `SupabaseAuthLayer` from the gateway, then delete the flag. Update `software-architecture.md` (auth section) and the gateway tests (ts07 bearer-only stays true).

Acceptance: an admin user is signed out within one refresh cycle (≤ 1 h) of being
revoked, and blocked within 30 s of losing their role. A writer can't reach
administrator routes. An MCP token is rejected by the admin API and the reverse.
Existing gateway auth tests pass in both modes.

### 6.6 Decisions for this part (decided 2026-12-15)

5. **Refresh token lifetime for the admin site: keep 8 h** (re-login about once a
   work day). No separate lifetime for `cms-admin`.
6. **Where the SPA keeps the refresh token: `sessionStorage`** (per tab, survives a
   reload). Known risk: an XSS script can read it. The HttpOnly-cookie BFF stays a
   possible follow-up; it needs its own security review because of bearer-only rule ts07.
7. **Role-cache TTL: 30 s**, per `sub`. A role removal takes effect within 30 s.
8. **Session expiry (S8): modal, keep edits.** No full-page redirect while the
   user has unsaved work.
9. **Delivery:** one intent, shipped as about 6–8 PRs. The admin-OAuth rollout
   is done only after §6.5 step 3 (flip to `oauth`, flag deleted).
