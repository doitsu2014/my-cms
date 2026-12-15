# Intent: implement @docs/plans/auth-mcp-ux-plan.md  and @docs/plans/auth-mcp-structure-report.md

Sources (untracked, authoritative): `docs/plans/auth-mcp-ux-plan.md` ("UX"), `docs/plans/auth-mcp-structure-report.md` ("STR"), `docs/plans/auth-mcp-ux-mockups.html` (S1-S8). IDs below are the sources' own. Spot-checked against the code on 2026-12-15 (branch `main`, `fc31c67`).

## Problem

Three things hurt, all in `apps/api/domain_auth`, `apps/api/domain_mcp` and the web admin (`/admin/login`, `/admin/mcp`).

**1. Connecting an AI app is confusing and cannot be undone by the user (UX §2).**
- Sign in: "The user isn't told *which* client is asking"; a signed-in user sees "a secondary button above an empty login form, so it's unclear which one to use."
- Handoff: "Nothing visible." Failures are plain text on a blank page. Confirmed: `domain_auth/src/oauth/session.rs:109-122` returns `"too many requests"`, `"origin not allowed"`, `"invalid token"`.
- Consent: "Unstyled HTML: raw `mcp:read` scope and the resource URL, two bare buttons, no account shown, no CMS branding."
- Return: an instant 302; the tab shows "whatever the client renders".
- Errors: plain text mixed with developer wording ("invalid redirect_uri", "access_denied").
- Manage access: "OAuth-connected apps are not visible and **cannot be revoked by the user**."

**2. The admin site and MCP apps use two different sign-in and token models (UX §6.1).**
The admin SPA calls GoTrue directly and the API trusts JWT `app_metadata` role claims, which are "stale until the JWT refreshes". MCP uses opaque CMS tokens with a live role lookup. A role removal therefore does not reliably take effect for a signed-in admin user.

**3. `domain_auth` and `domain_mcp` do not follow the repo's domain layout and cross domain boundaries (STR §1-§3).**
"both are flat, and each file mixes HTTP, business rules, SQL and env reads." Confirmed: `domain_mcp/src/oauth_bearer.rs:1` is `use domain_auth::oauth::store;` (F1); `domain_mcp/src/tools.rs` has 8 deep `domain_posts::` imports (F2); `domain_auth/src/lib.rs` is 634 lines (F6); `domain_auth/src/main.rs` is a 3-line stub with a `[[bin]]` entry (F5). Security-critical logic (PKCE, single-use codes, refresh rotation) is covered "mainly by `tests/oauth_http.rs` (822 lines)", not at unit level (F7).

**Proposed by requester (solution, recorded not designed here):** implement UX phases P1-P3 and STR phases P1-P3 as written, including the named mechanisms (`CmsTokenLayer`, `cms-admin` first-party client, `CMS_API_RESOURCE_URL`, `ADMIN_AUTH_MODE`, `GET /oauth/grants` + `DELETE /oauth/grants/{client_id}`, `domain_posts::commands`, the STR §4 target layout).

**Already decided by the user on 2026-12-15 (not open):**
- UX §4-1: show the client name on the login page, always labelled "not verified".
- UX §4-2: "Access granted" interstitial after Allow for third-party clients only; Deny and `cms-admin` redirect immediately.
- UX §4-3: Connected apps + revoke are in this plan (P2).
- UX §4-4: consent and error pages stay server-rendered by `domain_auth` with hand-written inline CSS; CSRF, Origin and cookie handling do not move.
- UX §6 scope: "Full: the admin site becomes an OAuth client".
- UX §6.6-5: admin refresh token lifetime stays 8 h, no separate lifetime for `cms-admin`.
- UX §6.6-6: the SPA keeps the refresh token in `sessionStorage` (XSS-readable; accepted risk).
- UX §6.6-7: role-cache TTL 30 s per `sub`.

## Who

- **Writers and administrators** who connect an AI app (e.g. Claude Desktop) to the CMS, and who sign in to the admin site.
- **Maintainers of the Rust API**, who review and change security code in `domain_auth` / `domain_mcp`.
- **Asked by / decides:** the repository owner (author of both plans; made the 2026-12-15 decisions). No other stakeholder is named in the sources.

## Outcome

When this is done:

- **O1 (UX P1; S1a, S1b, S2, S3, S4, S5).** A person connecting an app always sees which app is asking (labelled "not verified"), which account they are acting as, what is being granted in plain language, and one next action on every error. No step shows unstyled HTML or a plain-text body.
- **O2 (UX P2; S6).** In `/admin/mcp` a user can find the server URL, see the apps they have connected (connected on, last used) and revoke any of them; fallback credentials show status, created and expiry.
- **O3 (UX P3 / §6; S7, S8).** The admin site signs in through the same authorization server as MCP apps: one sign-in page, one token model, one live role rule. GoTrue is only the identity check behind the login page. Admin and MCP tokens are not interchangeable. Rollout follows UX §6.5 steps 1-3.
- **O4 (STR P1: F5, F6, F8).** Dead code is gone, the JWT middleware is out of the crate root, and names and migration folders match the other domains.
- **O5 (STR P2: F1, F2, F3, F4).** `domain_mcp` reaches `domain_auth` and `domain_posts` only through a declared public surface; the writer/admin role check exists once; environment is read only in config (plus the documented role-lookup exception, R5 exception 1).
- **O6 (STR P3: F7).** OAuth and MCP code is split into the repo's `api/` / `handlers/` / `domain/` / `infra/` / `migrations/` layout (STR §4), and PKCE, code single-use and refresh rotation are unit-tested without the HTTP harness.
- **Invariants.** STR P1-P3 change no behavior and keep the public API. UX P1-P2 change no protocol, token lifetime or security check (CSRF, Origin, PKCE, role re-checks). MCP still rejects GoTrue JWTs. Bearer-only rule ts07 stays true. Errors never link to an unverified `redirect_uri` (R11a).

Phasing given by the sources: STR "each phase is one PR"; UX P1, P2, then P3 as three PRs (§6.5). The only stated cross-plan dependency: `CmsTokenLayer` (UX P3) "builds on the facade from structure-report F1/F3", so STR P2 precedes UX P3.

## Signals of success

UX P1
- **S-1 (S1a).** Opening `/oauth/authorize` for a registered client with no session lands on a login page titled "Connect an app to My CMS" with a Sign in / Review / Done step indicator and the client's name plus "not verified". A `client_name` containing `<script>` is shown as text; a 150-char name is cut to 100.
- **S-2 (S1b).** With an existing session, the page shows "Continue as {email}" as the primary action and no login form until "Use another account" is clicked. Nothing auto-submits.
- **S-3 (S2).** During the `/oauth/session` POST the login card shows a visible "continuing" state with the form disabled.
- **S-4 (S3).** The consent page shows client name + "not verified", redirect host, "Signed in as {email}" with a "Not you?" link, and Allow / Deny. Permissions are plain language; the "Create and edit drafts" row appears only when `MCP_MUTATIONS_ENABLED` is on. The response references no external asset (inline CSS only).
- **S-5 (S4).** Allow for a third-party client returns an HTML "Access granted" page that forwards to the registered `redirect_uri?code&state` after about 1 s and has a "Return to app now" button. Deny returns an immediate redirect with `error=access_denied`. `cms-admin` never gets this page.
- **S-6 (S5).** Each of the six conditions in the UX "Error copy" table (unknown client / bad `redirect_uri`, no role, CSRF/Origin, invalid token on `/oauth/session`, 429, 500) returns the branded template with that table's title, message and action. No `/oauth/*` browser response has a `text/plain` body. The unknown-client page contains no link to the supplied `redirect_uri`.
- **S-7.** `domain_auth/tests/oauth_http.rs` passes with the same security assertions as before (CSRF, Origin, PKCE, role re-check).

UX P2
- **S-8 (S6).** `/admin/mcp` shows three blocks: Connect (server URL with Copy, 3 numbered steps, protocol text collapsed under "Technical details"), Connected apps, Fallback credentials (collapsed by default; status badge, created and expires).
- **S-9.** `GET /oauth/grants` returns only the caller's own grants and never `cms-admin`. User B cannot see or revoke user A's grant (test).
- **S-10.** After `DELETE /oauth/grants/{client_id}`, that client's access token gets 401 on `/mcp` and its refresh token is refused at `/oauth/token` (test).
- **S-11.** "Last used" changes after an MCP call; repeated calls within one minute cause at most one write of `last_used_at` (test).

UX P3 (acceptance from UX §6.5)
- **S-12.** A user with the writer or admin role opens `/admin/posts` signed out, signs in, and returns to `/admin/posts` without ever seeing the consent page. A user with no CMS role gets S5 "You don't have access".
- **S-13.** An MCP-audience token gets 401 from the admin API, and an admin-API-audience token gets 401 from `/mcp` (tests).
- **S-14.** A writer token gets 403 on administrator routes (test).
- **S-15.** After a role is removed, the next admin API call later than 30 s is rejected and the SPA shows S8 "Your access changed".
- **S-16.** A revoked admin user is signed out within one refresh cycle (<= 1 h). When refresh fails the SPA shows S8 "Your session expired" with "Sign in again".
- **S-17 (S7).** `/admin/auth/callback` with a mismatched `state` or a reused `code` shows a callback error with "Start again" and stores no token.
- **S-18.** Sign out calls `/oauth/revoke` and GoTrue `signOut`; afterwards the refresh token is refused and the login page no longer offers "Continue as".
- **S-19.** Dynamic client registration cannot produce a first-party client: a `POST /oauth/register` that tries to set the flag yields a client that still gets the consent page (test).
- **S-20.** Rollout step 1: with `ADMIN_AUTH_MODE=both` the existing gateway auth tests pass and both token types are accepted. Step 3: with `oauth`, a GoTrue JWT gets 401 on protected routes; at the end `grep -r ADMIN_AUTH_MODE apps/` and a search for `SupabaseAuthLayer` in the gateway both return nothing, and `docs/architecture/software-architecture.md` (auth section) describes the new flow.

Structure
- **S-21 (all STR phases).** `cargo test` for the API workspace and `pnpm lint` pass on every PR; no existing test assertion is weakened; public re-exports of `domain_auth` are unchanged apart from the two additions in STR §4.
- **S-22 (F5).** `domain_auth/src/main.rs`, `observability.rs`, `domain/env.rs` and the `[[bin]]` entry no longer exist; the comments at `domain_media/src/observability/mod.rs:5` and `domain_user/src/observability/mod.rs:5` no longer point to the deleted file.
- **S-23 (F6).** `domain_auth/src/lib.rs` contains only `mod` and `pub use` lines; `factory.rs` is gone.
- **S-24 (F8).** One JWT-shape check remains; `domain_mcp/src/auth.rs` is renamed to a policy module; `credentials.rs` is split into domain and infra parts; both crates keep migrations under `src/migrations/`.
- **S-25 (F1).** `grep -r "domain_auth::oauth::store" apps/api/domain_mcp` returns nothing and the store module is `pub(crate)`.
- **S-26 (F2).** `grep -r "domain_posts::handlers" apps/api/domain_mcp` returns nothing; `software-architecture.md` "Data and integration boundaries" records the MCP -> posts dependency.
- **S-27 (F3).** The four call sites named in STR F3 call one shared function; the old helper bodies (`role_allowed`, `current_role_allows`, `authorize_actor`, `issue_allowed`) no longer each repeat the lookup.
- **S-28 (F4).** `grep -rn "env::var" apps/api/domain_auth/src apps/api/domain_mcp/src` (non-test code) matches only config modules and the documented role-lookup exception; `MCP_MUTATIONS_ENABLED` is not read per tool call.
- **S-29 (F7).** Both crates have the STR §4 directories; nothing under `handlers/` imports `axum`; unit tests exist at handler level for PKCE verification, code single-use and refresh rotation, and run without starting an HTTP server.

## Out of scope

Not done, with the sources' reason:
- **`ports/` traits for auth or MCP** (STR §1): one store each, "a trait would be an interface with one implementation."
- **Changing the protocol, token lifetimes or security checks** in UX P1-P2 (UX §3): "presentation only, plus the S4 page and the one new grants API."
- **A separate refresh lifetime for `cms-admin`** (UX §6.6-5, decided).
- **HttpOnly-cookie BFF for the refresh token** (UX §6.6-6): "a possible follow-up; it needs its own security review because of bearer-only rule ts07."
- **Client-side rendering of consent/error pages** (UX §4-4, decided).
- **Listing `cms-admin` in Connected apps** (UX §3).
- **MCP accepting GoTrue JWTs; changes to `domain_user`'s service-role use; the Supabase debug menu** (UX §6.3 "Unchanged").
- **Removing the per-call `from_env()` in the role lookup** (STR F3): documented exception R5-1, "it can stay".
- **Final visual design**: the mockups are "static wireframes for review, not final visuals."
- **F8 sub-item, sharing `ENV_LOCK` / `with_env_var` via `test_helpers`**: STR calls it "low priority" and its P1 row does not list it. Left out unless Q5 says otherwise.

Open questions (owner: repository owner):
- **Q1 - BLOCKING (design of S8).** Must unsaved edits survive re-sign-in? The S8 mockup says "A modal over the current page, not a hard redirect ... Unsaved changes on this page are kept until you're back", but UX §6.3 says "one retry on 401, then a full redirect to authorize". A full redirect discards in-page state unless drafts are persisted, which neither document scopes.
- **Q2 - BLOCKING (design of STR P1 vs UX P3).** STR F6 moves the Supabase JWT middleware into a new `jwt.rs`; UX §6.5 step 3 removes `SupabaseAuthLayer` "from the gateway". After the flip, is that middleware deleted from `domain_auth`, or kept? If deleted, is the F6 move still wanted?
- **Q3.** Delivery shape: the sources call for about 6-8 separate PRs (STR "each phase is one PR", UX §6.5 "each step is one PR"). One intent with several PRs, or child intents per phase? Only the STR P2 -> UX P3 order is stated; the rest of the order is not.
- **Q4.** UX §6.5 step 3 (flip to `oauth`, delete the flag): is there a required soak period in `both` mode before the flip, and is this intent complete only after the flag is deleted?
- **Q5.** F8 `ENV_LOCK` sharing: include or leave (see above)?
- **Q6.** S6 mockup details the plan text does not state: a "Remove" action on expired grants, and "The 'Upgrade note' alert is dropped once all clients have reconnected" (no checkable condition given). In or out?
- **Q7.** S-16 "revoked": does this mean the refresh token/grant was revoked, the user was banned or deleted in Supabase, or both? The acceptance line does not say.
- **Q8.** The UX plan header still reads "Status: draft for review" while §4 and §6.6 are marked decided. Is the rest of the plan approved as written? Should `docs/plans/` be committed (`docs/README.md`: "New change records belong in an AI-DLC intent, not a separate spec tree")?
