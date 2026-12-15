# Spec: implement @docs/plans/auth-mcp-ux-plan.md  and @docs/plans/auth-mcp-structure-report.md

Sources, as committed at `46aea80`: `docs/plans/auth-mcp-ux-plan.md` ("UX", status reviewed), `docs/plans/auth-mcp-structure-report.md` ("STR"), `docs/plans/auth-mcp-ux-mockups.html` (S1-S8). F1-F8, S1-S8, R11a, R5-1 and ts07 are the sources' own IDs. S-1 to S-29 are the intent's signals. O1-O6 are the intent's outcomes.

Settled inputs, applied as requirements and not reopened. Plan approval note, plus user decisions of 2026-12-15:
- **Q1.** S8 is a modal that keeps edits. Re-authorization runs in a pop-up, never a full redirect.
- **Q2.** The GoTrue JWT validator stays in `domain_auth` for `/oauth/session`. The F6 move applies. After the flip, only the gateway stops mounting `SupabaseAuthLayer`.
- **Q3.** One intent, shipped as 8 PR units (§Design D0).
- **Q4.** §6.5 steps 1-3 are in scope.
- **Q5.** `ENV_LOCK` sharing is out of scope.
- **Q6/Q7.** Settled in R18 and R24 below.

## Requirements

Each requirement lists the intent outcome or problem it traces to.

**Structure (STR). No behavior change.**
- **R1 (O4, F5, Problem 3).** Delete dead code from `domain_auth`: `src/main.rs`, its `[[bin]]` entry, `src/observability.rs`, `src/domain/env.rs` and the now-empty `src/domain/mod.rs` content. Fix the comments in `domain_media/src/observability/mod.rs` and `domain_user/src/observability/mod.rs` that point at deleted files.
- **R2 (O4, F6).** Move the Supabase JWT middleware out of `domain_auth/src/lib.rs` into `src/jwt.rs`, and merge `factory.rs` into it. `lib.rs` keeps only `mod` and `pub use` lines.
- **R3 (O4, F8).**
  - Keep one JWT-shape check, `domain_auth::looks_like_jwt`, exported by `domain_auth` and called by `domain_mcp`. `CmsTokenLayer` (in `domain_auth`) needs it too, and `domain_auth` cannot depend on `domain_mcp`.
  - Rename `domain_mcp/src/auth.rs` to `domain/policy.rs`.
  - Split `credentials.rs` into domain and infra parts.
  - Put both crates' migrations under `src/migrations/`.
- **R4 (O5, F1).** `domain_auth` exposes one access-token verification function. `oauth::store` becomes `pub(crate)`. `domain_mcp` production code calls only the facade. Test code in other crates and in `domain_auth/tests/` reaches the store only through a test-only surface, `domain_auth::testing`, behind the cargo feature `test-support` (D2).
- **R5 (O5, F2).** `domain_posts::commands` re-exports the 7 operations MCP uses, plus their request types and `AppError`. `domain_mcp` imports only that module. The MCP → posts dependency is recorded in `software-architecture.md` "Data and integration boundaries".
- **R6 (O5, F3).** One shared function, `current_roles_if_writer`, implements the writer-or-admin role check. All four call sites named in F3 call it.
- **R7 (O5, F4).** Only config modules read the environment in `domain_auth/src` and `domain_mcp/src` non-test code. The one exception is `CurrentRoleLookup::from_env` (R5-1). `MCP_MUTATIONS_ENABLED` is read once per router build. The MCP credential HMAC key (`MCP_CREDENTIAL_HMAC_KEY`, which must differ from `SUPABASE_JWT_SECRET`) is read and validated once, in `domain_mcp`'s config module, into `McpConfig.hmac_key` (F4).
- **R8 (O6, F7).**
  - Both crates use the STR §4 `api/` / `handlers/` / `domain/` / `infra/` / `migrations/` layout.
  - `handlers/` code has no `axum` dependency.
  - Handler-level unit tests cover PKCE verification, code single use and refresh rotation, without an HTTP server.
- **R9 (O4-O6 invariant, S-21).** Every STR PR unit passes:
  - `cargo test -p domain_auth -p domain_mcp -p gateway` and clippy.
  - `pnpm lint`.
  - No change to `tests/oauth_http.rs` or `tests/protocol.rs` expectations. Test helpers may move.
  - No weakened assertion.
  - Every `domain_auth` path that another crate uses today keeps working, as listed in D2 "Public paths". The only additions are the two STR §4 functions, plus `AccessSubject` and `looks_like_jwt`. The only removals are:
    - paths no other crate uses (D2 table);
    - `oauth::store`, which moves behind `testing` (F1);
    - `factory::auth_layer_from_env`, whose single caller (gateway) moves to `domain_auth::auth_layer_from_env` in the same PR (F6).

**UX P1 (O1). Presentation only.**
- **R10 (O1, S1a).**
  - The OAuth login page names the requesting app as text, always labelled "not verified", and truncated to 100 characters.
  - The page has the title "Connect an app to My CMS" and a Sign in / Review / Done stepper.
- **R11 (O1, S1b).** When a GoTrue session already exists, the primary action is "Continue as {email}". The form stays hidden until "Use another account" is clicked. Nothing auto-submits.
- **R12 (O1, S2).** A visible "continuing" state with a disabled form is shown during the `/oauth/session` handoff.
- **R13 (O1, S3).** The consent page is styled with inline CSS only and shows:
  - the client name with "not verified";
  - the redirect host;
  - "Signed in as {email}" with "Not you?";
  - permissions in plain language, with the "Create and edit drafts" row only when `MCP_MUTATIONS_ENABLED` is on;
  - Allow and Deny.
- **R14 (O1, S4).**
  - Allow for a third-party client returns an "Access granted" HTML page. It forwards to the registered `redirect_uri?code&state` after about 1 s and has a "Return to app now" button.
  - Deny still returns an immediate redirect with `error=access_denied`.
  - `cms-admin` never sees this page.
- **R15 (O1, S5).** All six conditions in the UX "Error copy" table use one branded template, with that table's title, message and single action. No `/oauth/*` browser response has a `text/plain` body. No error page links to an unverified `redirect_uri` (R11a). The consent, access-granted and error pages cannot be framed and load nothing external: they send a CSP with `frame-ancestors 'none'` and `X-Frame-Options: DENY` (D4). This hardens the consent page that UX P1 restyles. Nothing in O1 asks for it, but the UX plan's "inline CSS, no external assets, so CSP stays simple" assumes a CSP.
- **R16 (O1/O2 invariant, S-7).** UX P1-P2 change no protocol, token lifetime or security check. `oauth_http.rs` keeps identical security assertions (CSRF, Origin, PKCE, role re-check). Only the S4 response shape changes: 307 becomes 200 HTML.

**UX P2 (O2).**
- **R17 (O2, S6).** `/admin/mcp` has three blocks:
  1. Connect: server URL with Copy, 3 numbered steps, and protocol text collapsed under "Technical details".
  2. Connected apps.
  3. Fallback credentials: collapsed by default, with a status badge, created date and expiry date.
- **R18 (O2, Problem 1, S-9, S-10).**
  - `GET /oauth/grants` lists only the caller's own grants and never a first-party client.
  - `DELETE /oauth/grants/{client_id}` revokes all of the caller's access and refresh tokens for that client.
  - **Q6 choice:** expired grants are listed with a **Remove** action that calls the same DELETE. The "Upgrade note" alert is removed in UX P2 and its text moves into "Technical details", because "all clients reconnected" cannot be checked.
- **R19 (O2, S-11).** Each grant shows connected-on and last-used. `last_used_at` is written at most once a minute per access token.

**UX P3 (O3). Admin site as an OAuth client.**
- **R20 (O3, S-12, S-19).**
  - A first-party client `cms-admin` exists with a fixed redirect URI `{web origin}/admin/auth/callback`.
  - Only first-party clients skip consent. Their role check still runs.
  - Dynamic client registration can never create a first-party client.
- **R21 (O3, S-13).** Admin tokens are bound to `CMS_API_RESOURCE_URL` and MCP tokens to `MCP_RESOURCE_URL`. Each is rejected by the other resource.
- **R22 (O3, Problem 2, S-14, S-15).** `CmsTokenLayer` (in `domain_auth`) authenticates the gateway's `protected`, `administrator` and `AdministratorIngress` mounts with:
  - a CMS access token for the API audience;
  - a live role lookup, cached for 30 s per `sub`;
  - the same required-role lists as today.

  It inserts the same `AuthenticatedActor`, so writers get 403 on administrator routes.
- **R23 (O3, S-12, S-17).**
  - The SPA gets tokens only through the authorization server: PKCE via `crypto.subtle`, `/admin/auth/callback` (S7), the access token in memory, the refresh token in `sessionStorage`, silent refresh before expiry, and one retry on 401.
  - `ProtectedRoute` waits for a CMS token.
  - A callback with a bad `state` or a reused `code` shows S7 "Start again" and stores no token.
- **R24 (O3, S-15, S-16, Q1, Q7).** In-app session states:
  - **"Your session expired"** appears when a refresh fails. It is a modal over the current page. "Sign in again" re-authorizes in a pop-up. When the pop-up is blocked, the modal offers "Open sign-in in a new tab", a user-initiated link. In both cases the editor tab redeems the code, and it never navigates away, so the page and its unsaved edits stay (§6.6-8, Q1). There is no same-tab sign-in path while the modal is open.
  - **"Your access changed"** appears on a role-related 403.
  - **Q7 choice.** "Revoked" covers all of the following, and each is refused at the next refresh (≤ 1 h): the refresh token or grant is revoked, the user is banned or deleted in Supabase, or the user lost the role. A ban, deletion or role loss also blocks API calls within 30 s.
- **R25 (O3, S-18).** Sign out calls `/oauth/revoke` with the refresh token, then GoTrue `signOut`. After that, the refresh token is refused and the login page offers no "Continue as".
- **R26 (O3, UX §6.3 CORS; plan-review note 1). Conditional.** When the web origin differs from the issuer origin, `/oauth/token` and `/oauth/revoke` allow exactly the web origin. When they are the same origin, which is today's deployment, no CORS headers are added.
- **R27 (O3, S-20, Q4).** Rollout follows UX §6.5:
  - **Step 1.** `ADMIN_AUTH_MODE=both` is the default, and both token types are accepted.
  - **Step 2.** The web switches to OAuth.
  - **Step 3.** Flip to `oauth`, stop mounting `SupabaseAuthLayer` in the gateway, delete the flag, and update `software-architecture.md` (auth section) and the gateway tests.

  Gateway auth tests pass in `both` and in `oauth` mode.
- **R28 (Q3).** Delivery is one intent in 8 PR units, in the order of D0. STR P2 merges before UX P3 step 1.
- **R29 (O1-O3 invariants).** These stay true throughout:
  - MCP rejects GoTrue JWTs.
  - Bearer-only rule ts07 holds: no cookie authenticates an API mutation.
  - R11a holds.
  - The admin refresh lifetime stays 8 h and the access lifetime 1 h (§6.6-5).

## Design

### D0. Delivery: 8 PR units, in this order (R28)

| # | Unit | Contents | Gate |
|---|---|---|---|
| 1 | STR P1 | R1, R2, R3 | R9 |
| 2 | STR P2 | R4, R5, R6, R7 | R9 |
| 3 | STR P3 | R8 | R9. Needs a focused security review (large diff in PKCE/rotation code) |
| 4 | UX P1 | R10-R16 | R16. Needs a security review of the S4 page |
| 5 | UX P2 | R17-R19 (+ migration M1) | R16. Needs a security review of the grants API |
| 6 | UX P3 step 1 | R20, R21, R22, R26 (backend), `ADMIN_AUTH_MODE` (default `both`), `GET /oauth/me` | R27 (both modes). Needs a security review |
| 7 | UX P3 step 2 | R23, R24, R25 (web) | Web tests + S-12/S-17/S-18 |
| 8 | UX P3 step 3 | R27: flip, remove the flag, prune, docs | S-20 |

Why STR P3 comes before UX P1: UX P1 then lands in the new `api/` / `handlers/` layout, and STR P3 can be checked against unchanged `oauth_http.rs` expectations before UX P1 changes the S4 shape. Units 4 and 5 do not depend on unit 6. Unit 7 is deployed only after unit 6 is live. Unit 8 merges after unit 7 is verified in the deployed environment. There is no fixed soak period, because the sources set none (Q4).

Paths below are the post-STR-P3 paths (STR §4). Units 1-2 touch the pre-split files named in STR §3.

### D1. STR P1 (R1-R3)
- **R1.** Delete `apps/api/domain_auth/src/main.rs`, the `[[bin]]` entry in `domain_auth/Cargo.toml` (if one exists), `src/observability.rs` and `src/domain/env.rs` with its tests. Remove `pub mod domain;` / `pub mod observability;` from `lib.rs`. Reword the doc comments at `domain_media/src/observability/mod.rs:1-6` and `domain_user/src/observability/mod.rs:1-6` so they name no deleted path (`domain_auth::observability`, `domain_auth::factory`).
- **R2.** Create `src/jwt.rs` with `SupabaseAuthConfig`, `SupabaseClaims`, `SupabaseToken`, `SupabaseAuthLayer`, `SupabaseAuthMiddleware`, `validate_supabase_token`, `extract_app_roles`, `auth_layer_from_env` (from `factory.rs`) and the tests of both files. `lib.rs` re-exports the same names with several short `pub use jwt::...;` lines, each under rustfmt's 100-char width, so no re-export wraps over several lines (AC4). `factory.rs` is deleted (S-23). Its only external user, `gateway/src/main.rs:40`, changes its import to `domain_auth::auth_layer_from_env` in the same PR. This is the one path change outside the crate, listed in D2 "Public paths".
- **R3.**
  - Move the JWT-shape check into `domain_auth/src/jwt.rs` as `pub fn looks_like_jwt(token: &str) -> bool { token.split('.').count() == 3 && !token.starts_with("mcp_") }`. It keeps exactly today's semantics of `credentials.rs:69-72` and `oauth_bearer.rs:14`, and is re-exported as `domain_auth::looks_like_jwt`. Delete `domain_mcp/src/credentials.rs` `looks_like_jwt` and the inline check at `oauth_bearer.rs:14`. Both call `domain_auth::looks_like_jwt`. `CmsTokenLayer` (D6) uses the same function. `domain_auth` cannot depend on `domain_mcp`, which is why the check lives in `domain_auth`.
  - `git mv domain_mcp/src/auth.rs domain_mcp/src/domain/policy.rs`.
  - Split `credentials.rs` (in `domain_mcp`'s `lib.rs`, `pub mod domain; pub mod infra;`):
    - `domain/credential.rs`: token format, hashing, `parse_plaintext` and `VerifyError`;
    - `infra/credential_store.rs`: the SQL functions `issue`, `list_for_user`, `revoke` and `verify`;
    - `hmac_key_from_env` (`credentials.rs:51-60`) moves unchanged into `domain_mcp/src/config.rs`, next to its caller `McpConfig::from_env` (`config.rs:30`). It becomes `domain/config.rs` in unit 3. `service.rs:52` calls it at the new path until unit 2 removes that call (D2 R7).
  - Test imports in `domain_mcp` change accordingly. Only import lines change (AC1):
    - `tests/credentials.rs:2-3` → `domain_mcp::domain::credential::{parse_plaintext, VerifyError}`, `domain_mcp::infra::credential_store::{issue, revoke, verify, list_for_user}` (and line 45-46 `domain_mcp::credentials::list_for_user` → `domain_mcp::infra::credential_store::list_for_user`), and `domain_mcp::config::hmac_key_from_env`;
    - `tests/protocol.rs:14` → `domain_mcp::config::hmac_key_from_env` and `domain_mcp::infra::credential_store::issue`;
    - `tests/protocol.rs:364` → `domain_mcp::domain::policy::mutation_policy`.

    In unit 3 these change again: `domain_mcp::config::*` → `domain_mcp::domain::config::*` (`McpConfig`, `hmac_key_from_env`), `domain_mcp::protocol::mcp_post` (`protocol.rs:16`) → `domain_mcp::api::mcp::mcp_post`, and `domain_mcp::tools::catalog` (`protocol.rs:374`) → `domain_mcp::handlers::tools::catalog`. `domain_mcp::migrations` and `domain_mcp::CREDENTIAL_TTL_HOURS` keep their paths.
  - `domain_auth/src/oauth/migrations.rs` → `src/migrations/mod.rs`, and `domain_mcp/src/migrations.rs` → `src/migrations/mod.rs`. Migration IDs and SQL stay unchanged. The old public path `domain_auth::oauth::migrations` stays as a `pub use crate::migrations;` inside the `oauth` facade (D2 "Public paths").

### D2. STR P2 (R4-R7)
- **R4.** `domain_auth/src/lib.rs` re-exports:
  ```rust
  pub async fn verify_access_token(conn: &impl ConnectionTrait, key: &OAuthSecretKey,
      token: &str, audience: &str, scope: &str) -> Option<AccessSubject>
  pub struct AccessSubject { pub sub: String, pub client_id: Option<String>, pub scope: String }
  ```
  A DB error returns `None` and is logged. That keeps the fail-closed behavior of today's `VerifyError::Unknown` mapping. The `scope` parameter is a deliberate change from STR's 3-argument sketch: today's verifier hard-codes `mcp:read`, and UX P3 needs `cms:api` (D6). `oauth::store` becomes `pub(crate)`. `domain_mcp/src/oauth_bearer.rs` (later `handlers/bearer.rs`) calls only the facade.

  **Test-only store surface.** Tests in other crates and in `domain_auth/tests/` need the store. Today they use:
  - `domain_auth/tests/oauth_store.rs` (whole file) and `oauth_http.rs:421-426`;
  - `domain_mcp/tests/protocol.rs:8`: `TokenGrant`, `insert_access` and `revoke_presented`, at 10+ sites;
  - `domain_backup/src/infra/tests/real_restore.rs:307-359`: `TokenGrant`, `NewCode`, `insert_access`, `insert_code`, `revoke_presented`, `verify_access_token` and `consume_code`;
  - D8's gateway tests, which mint CMS tokens.

  The surface for all of them:
  - `domain_auth/Cargo.toml` gets `[features] test-support = []`.
  - `domain_auth/src/lib.rs` gets `#[cfg(any(test, feature = "test-support"))] #[doc(hidden)] pub mod testing;`. `src/testing.rs` contains only `pub use crate::infra::oauth_store::{...}` lines (before unit 3: `crate::oauth::store::{...}`). It re-exports exactly the store items the tests use, with today's names and signatures: `TokenGrant`, `NewCode`, `AccessRecord`, `insert_client`, `insert_code`, `consume_code`, `insert_access`, `lookup_access`, `insert_refresh`, `consume_refresh`, `revoke_presented`, `purge_expired`, `invalidate_all` and the store's 4-argument `verify_access_token`. Unit 5 adds `list_grants`, `revoke_grant` and `touch_last_used`. Unit 6 adds `ensure_first_party_client`.
  - The feature is enabled only through dev-dependencies:
    - `domain_auth`: `[dev-dependencies] domain_auth = { path = ".", features = ["test-support"] }` (self dev-dependency), so `tests/*.rs` see it;
    - `domain_mcp`, `domain_backup` and `gateway`: a `[dev-dependencies]` entry `domain_auth = { path = "../domain_auth", features = ["test-support"] }`.
  - Test files change one import line each and keep every call site: `use domain_auth::testing as store;`. `real_restore.rs:307` becomes `use domain_auth::{oauth::migrations as oauth_migrations, testing as store};`. No assertion, status or body expectation in `oauth_http.rs` or `protocol.rs` changes (R9). The S-25 grep (`domain_auth::oauth::store` over `apps/api/domain_mcp`, tests included) finds nothing.
  - Known ceiling: the workspace `Cargo.toml` sets no `resolver`, so cargo's resolver 1 unifies dev-dependency features into normal builds, and `testing` is compiled into the gateway binary too. It has no routes and no runtime effect. The boundary is enforced by AC6b: no non-test code names `domain_auth::testing`. Setting `resolver = "2"` is workspace-wide and out of scope.

  **Public paths (R9, AC2).** These are all `domain_auth` paths used outside the crate at `46aea80`, and their status after units 1-3:

  | Path today | Used by | After STR P1-P3 |
  |---|---|---|
  | `domain_auth::DomainAuthService`, `domain_auth::service::DomainAuthService` | gateway, domain_mcp tests | kept (`service.rs` stays) |
  | `domain_auth::oauth::OAuthConfig` (`::from_env`) | `domain_mcp/src/config.rs` | kept: `src/oauth.rs` becomes a facade file of `pub use` lines only: `pub use crate::domain::config::{OAuthConfig, OAuthConfigError};` |
  | `domain_auth::oauth::SCOPE_MCP_READ` (+ `CODE_TTL_SECS`, `ACCESS_TTL_SECS`, `REFRESH_TTL_SECS`) | domain_mcp | kept via the same facade (`pub use crate::domain::config::{SCOPE_MCP_READ, ...}`) |
  | `domain_auth::oauth::migrations` | `domain_auth/tests/common/mod.rs:8`, `domain_mcp/tests/protocol.rs:7`, `real_restore.rs:307` | kept: `pub use crate::migrations;` in the facade |
  | `domain_auth::oauth::store` | domain_mcp src and tests, domain_backup test, domain_auth tests | **removed** (F1). Production uses the facade; tests use `domain_auth::testing` |
  | `domain_auth::current_roles::{has_writer_or_admin, CurrentRoleLookup, ADMIN_ROLE, WRITER_ROLE}` | domain_mcp (`lib.rs`, `protocol.rs`, `routes.rs`) | kept: `src/current_roles.rs` becomes `pub use crate::domain::roles::*; pub use crate::infra::role_lookup::CurrentRoleLookup;`. `domain_mcp` callers move to `current_roles_if_writer` in unit 2, but the path stays |
  | `domain_auth::oauth_secrets::{generate_secret, OAuthSecretKey, OAuthSecretPurpose, oauth_key_from_env}` | domain_mcp src/tests, domain_auth tests | kept: `src/oauth_secrets.rs` becomes `pub use crate::domain::secrets::*; pub use crate::domain::config::oauth_key_from_env;`. The wrapper lives in config, per R7 |
  | `domain_auth::factory::auth_layer_from_env` | `gateway/src/main.rs:40` (only user) | **path removed in unit 1** with `factory.rs` (S-23). The gateway import is updated in the same PR to `domain_auth::auth_layer_from_env`, re-exported from `jwt.rs`. Unit 8 deletes the function |
  | `domain_auth::{SupabaseAuthConfig, SupabaseAuthLayer}` (+ `SupabaseClaims`, `SupabaseToken`, `validate_supabase_token`) | `domain_posts` graphql tests | kept (`pub use jwt::...`) |
  | `domain_auth::observability`, `domain_auth::domain` | only doc comments | **removed** (F5) |
  | `domain_auth::oauth::{authorize, config, consent_page, error, metadata, rate_limit, register, revoke, session, token}`, `oauth::registrations`, `oauth::OAuthError` | no other crate | **made private** under `api/` / `handlers/` / `domain/` (STR §4) |

  Facade files (`oauth.rs`, `current_roles.rs`, `oauth_secrets.rs`, `testing.rs`) contain only `pub use` lines, so the crate root does no work (S-23).
- **R5.** Add `domain_posts/src/commands.rs` (`pub mod commands;`). It re-exports the create/modify category handlers and their traits, the post create/modify handlers and their traits, the 4 request types, `create_standalone_tag`, `rename_standalone_tag` and `AppError`. `domain_mcp/src/tools.rs:1-17` imports only `domain_posts::commands::*`. Add one bullet to `docs/architecture/software-architecture.md` "Data and integration boundaries": "`domain_mcp` calls `domain_posts` only through `domain_posts::commands`."
- **R6.** In `domain_auth/src/current_roles.rs` (later `domain/roles.rs` + `infra/role_lookup.rs`), add and re-export:
  ```rust
  pub enum RoleDenied { Unconfigured, Denied }
  pub async fn current_roles_if_writer(sub: &str) -> Result<Vec<String>, RoleDenied>
  ```
  It does `from_env` → `roles(sub)` → `has_writer_or_admin`, logging the same reason codes as `role_allowed`. The four F3 call sites become one call each: `authorize.rs:179`, `token.rs:124`, `protocol.rs:105` and `routes.rs:155`.

  Each call site keeps its own response mapping. The MCP 401 "role lookup unavailable" versus 403 stays exactly as tested in `tests/protocol.rs`. That is why the function returns `RoleDenied` (`Unconfigured` → no lookup configured, `Denied` → lookup failed or no writer/admin role) instead of an `Option`. STR's sketch said `Option<Vec<String>>`; the name stays.
- **R7.**
  - `McpConfig` gains `mutations_enabled: bool`, parsed with `mutation_policy` once in `McpConfig::from_env`. `protocol.rs:165` uses `cfg.mutations_enabled`. `mutations_allowed()` is deleted.
  - **HMAC key into config (F4).** `McpConfig::from_lookup(lookup)` reads and validates `MCP_CREDENTIAL_HMAC_KEY` through `lookup`, with today's three rules and messages from `credentials.rs:51-60`:
    - it must be set;
    - it must not be blank;
    - it must differ from `SUPABASE_JWT_SECRET`.

    The result goes into `McpConfig.hmac_key`. `hmac_key_from_env()` stays in the same config module (moved there in unit 1) as a thin `pub fn` wrapper over that logic with `std::env::var`, because `tests/credentials.rs:79` and `tests/protocol.rs:227` call it. Its import path is `domain_mcp::config::hmac_key_from_env` in units 1-2 and `domain_mcp::domain::config::hmac_key_from_env` from unit 3. The second read of the key at `service.rs:52` is deleted. Every request-path user takes `cfg.hmac_key`.
  - `DomainMcpService::validate_config` becomes `McpConfig::from_env().map(drop)`, after the required-var presence check (`service.rs:40`) moves into the config module.
  - Fold `oauth_key_from_env` into `OAuthConfig::from_lookup`. It stays re-exported from `lib.rs` as a thin wrapper over `from_lookup`, to keep R9.
  - `auth_layer_from_env` reads env through one helper in `jwt.rs`. That reader is listed in S-28's allowed set as a config read until unit 8 deletes it.
  - The `required_env` presence loop in `domain_auth/src/service.rs:48` moves into `domain/config.rs`.

### D3. STR P3 (R8)
- **Layout.** Use exactly STR §4 for both crates.
- **domain_auth `handlers/oauth/`.** The handlers take plain types and return `Result<_, OAuthError>` (`domain/error.rs`, no axum):
  - `authorize.rs`: `issue_code`, preflight rules;
  - `token.rs`: `exchange_code` (PKCE + single use), `rotate_refresh`;
  - `register.rs`: validation;
  - `revoke.rs`.
- **domain_auth `api/oauth/`.** Extract, rate-limit, call the handler, and map the error. It holds `IntoResponse` in `api/oauth/error.rs`, the page rendering in `consent_page.rs`, and `rate_limit.rs`.
- **Store access.** Handlers reach SQL through `infra/oauth_store.rs` (`pub(crate)`), with no trait (STR §1).
- **domain_mcp.** Same split: `api/mcp.rs`, `api/credentials.rs`, `handlers/{bearer,credentials,tools}.rs`, `domain/{config,policy,credential}.rs`, `infra/credential_store.rs`.
- **Unit tests** go in `domain_auth/src/handlers/oauth/token.rs` `#[cfg(test)]`. They use a test DB through `test_helpers::setup_test_space`; no HTTP server is started. They cover:
  - a wrong `code_verifier` → `InvalidGrant`;
  - a second `exchange_code` with the same code → `InvalidGrant`;
  - a second `rotate_refresh` with the same token → `InvalidGrant`;
  - a refresh with another `client_id` → `InvalidGrant`.

### D4. UX P1 (R10-R16)

**Files.** `domain_auth/src/api/oauth/{authorize,session,consent_page}.rs`, `domain_auth/src/handlers/oauth/authorize.rs`, `apps/web/src/app/admin/login/page.tsx` (+ `page.test.tsx`) and `domain_auth/tests/oauth_http.rs`.

**`consent_page.rs`: one page shell.**
- One `const CSS: &str` inside `<style>`, styled like daisyUI. No `<link>`, `<script>`, `<img src>` or external URL.
- **CSP and clickjacking (choice: add).** Today these pages send neither a CSP nor `frame-ancestors`, so the consent page's Allow button can be framed. Every response from the page shell (consent S3, access granted S4, errors S5) adds:
  - `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'`
  - `X-Frame-Options: DENY`, for older browsers.

  `form-action` is deliberately left out: a `form-action 'self'` would block the browser from following the post-consent redirect to the client's `redirect_uri` in browsers that apply it to redirects, which breaks the protocol. The page has no scripts and no external assets, so the policy changes no rendering. The meta refresh on S4 is not governed by CSP.

  This is a header addition, not a change to any existing check (CSRF, Origin, PKCE, role). UX P1's no-security-check-change rule (R16) therefore holds. The headers come from the shell function, so no page can miss them.
- Functions:
  - `consent_html(req, client, email, csrf, mutations_enabled)`;
  - `granted_html(client_name, forward_url)`;
  - `error_page(kind: ErrorKind, action: Option<Action>) -> Response`.
- `ErrorKind` holds the UX table verbatim:
  - `InvalidLink` (400, no action);
  - `NoAccess` (403, "Use another account");
  - `PageExpired` (403, no action);
  - `SignInExpired` (401, "Sign in again");
  - `TooMany` (429, no action);
  - `ServerError` (500, "Retry").
- Each page shows a "Reference: {code} · {status}" line.
- Every action href is built server-side from validated values only:
  - "Sign in again" = `{login_url}?from=<return_to>`, only when `return_to` passed `return_to_ok`;
  - "Use another account" = `{login_url}?from=/oauth/authorize?{query}&switch=1`;
  - "Retry" = `/oauth/authorize?{query}`, only after the client and redirect URI were verified.
- No action ever points at `redirect_uri` (R11a).

**Error routing.**
- `authorize.rs`:
  - `page(...)` and `too_many()` become `error_page`;
  - unknown client and redirect mismatch → `InvalidLink`;
  - role denied → `NoAccess`;
  - foreign Origin and bad CSRF → `PageExpired`;
  - `server_error` → `ServerError`.
- `session.rs`:
  - `refuse(...)` and the 429 become `error_page`;
  - origin → `PageExpired`;
  - bad `return_to` → `InvalidLink`;
  - invalid or expired token → `SignInExpired`;
  - 429 → `TooMany`.

  Status codes do not change. `redirect_error` (protocol errors after the client is verified) stays a redirect.

**Consent (S3).**
- `session_sub` returns `(sub, email)` from the `SupabaseClaims` already decoded, and `Preflight` gains `email: Option<String>`.
- "Not you?" links to `{login_url}?from=/oauth/authorize?{query}&switch=1`.
- The permission rows:
  - "Read content: Posts, categories and tags".
  - "Create and edit drafts", shown only when `MCP_MUTATIONS_ENABLED` is true. `OAuthConfig` gains `mutations_enabled: bool`, read in `from_lookup` with the same parser as `domain_mcp`'s `mutation_policy`. The parser is moved to `domain_auth::domain::config` and re-used by `McpConfig`, so the flag stays one definition.
- The raw scope, resource and redirect go under `<details>` "Technical details".
- Hidden fields, CSRF cookie and Origin check stay unchanged.

**Login redirect (S1a).**
- `login_redirect` appends `&client_name=<urlencoded name>` to the login URL, outside `from`, for non-first-party clients only. The name is truncated to 100 chars by `chars().take(100)`.
- The login page renders `client_name` as React text only (no `dangerouslySetInnerHTML`), truncates it again to 100, and always shows the "not verified" badge.

**Access granted (S4).**
- In the `authorize_post` adapter, when `decision == "allow"` and `!client.first_party`, render `granted_html` with status 200 instead of `redirect_with`.
- The forward URL is the same URL `redirect_with` builds today: registered and validated `redirect_uri` plus `code` and `state`.
- It is HTML-escaped into `<meta http-equiv="refresh" content="1;url=...">` and into `<a href>` "Return to app now".
- The response carries `Cache-Control: no-store` and `Referrer-Policy: no-referrer` (the code is in the body), and still clears the `oauth_session` cookie.
- Deny stays `redirect_error(..., "access_denied")`.
- Code issuance is unchanged.

**Login page (`apps/web/src/app/admin/login/page.tsx`).**
- OAuth mode: `isOAuthAuthorizeReturn(from)`.
  - When `client_id` parsed from `from` is not `cms-admin`, show the MCP variant: S1a/S1b layout, stepper and "Sign in and continue".
  - When an existing GoTrue session is found, show S1b: the "Continue as {session.user.email}" card. The form is hidden until "Use another account" is clicked. "Use another account", or `switch=1` on load, calls `auth.signOut()` and then shows S1a.
- The existing `handingOff` state renders S2: spinner, "Taking you to the permission review…", the form disabled, and a "Stuck here? Try again" button that resets the state.
- Today's no-auto-submit rule stays.

**Tests (`oauth_http.rs`).** Tests that read the post-Allow `Location` (for example `code_exchange_refresh_rotate_and_logs_omit_secrets`, `redirects_preserve_existing_query`) switch to a helper that parses the forward URL from the S4 page. Their security assertions stay identical. New tests cover S-1, S-4, S-5 and S-6.

### D5. UX P2 (R17-R19)

**Migration M1** (`domain_auth/src/migrations/`, a new idempotent `OauthGrantsMigration`, appended to the OAuth `run` sequence under the same descriptor, as `OauthTokenBindingMigration` is):
```sql
ALTER TABLE oauth_access_tokens  ADD COLUMN IF NOT EXISTS last_used_at TIMESTAMPTZ;
ALTER TABLE oauth_refresh_tokens ADD COLUMN IF NOT EXISTS granted_at   TIMESTAMPTZ;
ALTER TABLE oauth_clients        ADD COLUMN IF NOT EXISTS first_party  BOOLEAN NOT NULL DEFAULT FALSE;
CREATE INDEX IF NOT EXISTS oauth_refresh_tokens_sub_client_idx ON oauth_refresh_tokens (sub, client_id);
CREATE INDEX IF NOT EXISTS oauth_access_tokens_sub_client_idx  ON oauth_access_tokens  (sub, client_id);
```
`first_party` is added here, so "never list first-party" is enforced from the first release of the grants API. Unit 6 only seeds `cms-admin`. The `down` migration drops these columns and indexes.

**Store** (`infra/oauth_store.rs`):
- **`granted_at`.** `insert_refresh` writes `granted_at`: `NOW()` on code exchange, and the consumed row's value on rotation. `consume_refresh` adds `granted_at` to its `RETURNING`.
- **`list_grants(sub)`.**
  ```sql
  SELECT r.client_id, c.name, MIN(r.granted_at) AS granted_at,
         BOOL_OR(r.expires_at > NOW()) AS active,
         (SELECT MAX(a.last_used_at) FROM oauth_access_tokens a
            WHERE a.sub = $1 AND a.client_id = r.client_id) AS last_used_at
  FROM oauth_refresh_tokens r JOIN oauth_clients c ON c.client_id = r.client_id
  WHERE r.sub = $1 AND r.revoked_at IS NULL AND c.first_party = FALSE
  GROUP BY r.client_id, c.name ORDER BY granted_at DESC NULLS LAST
  ```
  Rotated rows are revoked, so each live chain contributes one row. A grant whose last refresh token expired without rotating shows as `active = false` ("expired") until the hourly purge deletes it, 24 h after expiry (`service.rs` `PURGE_GRACE_HOURS`).
- **`revoke_grant(sub, client_id) -> u64`.** One `UPDATE ... SET revoked_at = NOW() WHERE sub=$1 AND client_id=$2 AND revoked_at IS NULL` for each of the access and refresh tables. The statements join the client to refuse `first_party`, and return the rows changed.
- **`touch_last_used(token_hash)`.**
  ```sql
  UPDATE oauth_access_tokens SET last_used_at = NOW()
  WHERE token_hash = $1 AND (last_used_at IS NULL OR last_used_at < NOW() - INTERVAL '60 seconds')
  ```
  The facade `verify_access_token` calls it after a successful lookup. A failure is logged and does not fail verification.

**API** (`api/oauth/grants.rs` + `handlers/oauth/grants.rs`). It is a second `RouteRegistration { mount: Mount::Protected, prefix: "/oauth", router: with_config(...) }` in `domain_auth`'s `registrations`, so the gateway auth layer supplies `AuthenticatedActor`. It uses `SupabaseAuthLayer` until unit 8 and `CmsTokenLayer` after.
- `GET /oauth/grants` → `200 [{client_id, name, connected_at|null, last_used_at|null, status: "active"|"expired"}]` for `actor.user_id` only.
- `DELETE /oauth/grants/{client_id}` → `204` if any row changed, else `404`. That covers another user's client, a first-party client and an unknown client alike, so the response leaks nothing.

**MCP credentials list.** `domain_mcp`'s `ListedBody` adds `created_at`. This is additive, and `mcp_credentials.created_at` already exists.

**Web** (`apps/web/src/app/admin/mcp/page.tsx`, new `use-oauth-grants.ts`, `use-mcp-credentials.ts`, `page.test.tsx`):
- The 3 blocks as in mockup S6.
- Revoke and Remove open a confirmation dialog: an alert dialog with Cancel focused first.
- Loading, empty and error states.
- "Connected" shows "—" when the value is null. "Last used" shows "Never" when null.
- Fallback credentials sit in `<details>` (collapsed) with an active, expired or revoked badge, the created date and the expiry date.
- The "Upgrade note" text moves into "Technical details".

### D6. UX P3 step 1: backend (R20-R22, R26, R27)

**Config** (`domain/config.rs`, `OAuthConfig`):
- **`api_resource_url`.** `CMS_API_RESOURCE_URL` is optional and defaults to `OAUTH_ISSUER`. It is validated like `MCP_RESOURCE_URL` (https when proxied) and must differ from `MCP_RESOURCE_URL`, otherwise config is invalid. It is not added to `required_env`, so existing deployments start unchanged.
- **`web_origin`.** This is today's `login_origin(cfg)` from `session.rs`, moved into config: the origin of an absolute `OAUTH_LOGIN_URL`, otherwise the issuer origin.
- **`SCOPE_CMS_API = "cms:api"`.** A new constant. It is not advertised in the protected-resource metadata of `/mcp`.

**First-party client.**
- `ensure_first_party_client(conn, cfg)` (infra) upserts `('cms-admin', 'My CMS admin', ['{web_origin}/admin/auth/callback'], 'none', first_party = TRUE)` with `ON CONFLICT (client_id) DO UPDATE SET redirect_uris = EXCLUDED.redirect_uris, first_party = TRUE`.
- It is called from `DomainAuthService::startup_health`, next to `spawn_purge`, and from the test harness. The redirect depends on env, which is why this is a startup upsert and not SQL in a migration.
- DCR client IDs are UUIDs, so they cannot collide with `cms-admin`. `insert_client` never writes `first_party`, and `RegisterBody` has no such field (serde ignores unknown keys) (S-19).

**Authorize and token rules** (`handlers/oauth/authorize.rs`, `token.rs`):
- `validate` becomes client-aware:
  - third-party: `resource == MCP_RESOURCE_URL` and `scope == mcp:read`, exactly as today;
  - first-party: `resource` empty or equal to `api_resource_url`, and `scope` empty or equal to `cms:api`. The stored code gets `api_resource_url` and `cms:api`.

  A third-party client asking for the API resource gets `invalid_target`, as today.
- `authorize_get`: after `preflight` passes (client, exact redirect, session, live role), a first-party client gets `issue_code` (307 to the callback). It sees no consent page and no CSRF cookie. Third-party is unchanged.
- **Why `cms-admin` has no CSRF cookie or check.** UX §6.3 says "CSRF and Origin checks still run". They do, wherever a state-changing browser POST exists:
  - the `/oauth/session` handoff keeps its Origin check;
  - third-party consent keeps double-submit CSRF and Origin.

  `cms-admin` has no consent POST, so there is no form to protect. Its code is issued on the GET, and a forged cross-site GET gains the attacker nothing:
  - the code can only go to the fixed same-origin `redirect_uri`;
  - the SPA callback accepts a code only when `state` matches a value it stored in its own `sessionStorage` (S7 error otherwise);
  - redeeming the code needs the PKCE verifier, which exists only in the tab that started the request.

  The live role check still runs on the GET and again at `/oauth/token`.
- `authorize_post` for a first-party client redirects immediately and never renders S4.
- `issue_from_code`:
  - `form.resource`, when present, must be in `{MCP_RESOURCE_URL, api_resource_url}` (pre-check, as today) and equal to `stored.resource`;
  - when absent, the default is `stored.resource`.

  MCP flows behave exactly as today. `issue_pair` defaults the scope by resource instead of always `mcp:read`.

**Role lookup + cache** (`infra/role_lookup.rs`):
- `CurrentRoleLookup::identity(sub) -> Option<CurrentIdentity { roles, email }>`. It reads `email` from the same Admin API user JSON. `roles()` delegates to it.
- `RoleCache { ttl, map: Mutex<HashMap<String, (Instant, CurrentIdentity)>> }`:
  - `RoleCache::new(Duration::from_secs(30))` in production; tests inject a short TTL.
  - Only positive results are cached. A denial or lookup error is never cached, so it re-checks on every request.
  - `// ponytail: per-process unbounded map, entries replaced on read after TTL; bounded by active admins; move to an LRU if that ever grows.`

**`CmsTokenLayer`** (`domain_auth/src/api/cms_token_layer.rs`, re-exported):
```rust
CmsTokenLayer::new(conn: Arc<DatabaseConnection>, cfg: Arc<OAuthConfig>, cache: Arc<RoleCache>,
                   required_roles: Vec<String>, legacy_jwt: Option<SupabaseAuthConfig>)
```
1. It reads `Authorization: Bearer` only. A missing header → 401 `{"error":"Missing Authorization header"}`. Cookies are never read (ts07).
2. A token for which `crate::looks_like_jwt(token)` is true (the single shape check, R3) is handled as follows:
   - when `legacy_jwt` is `Some` (`both` mode), the request runs today's exact `SupabaseAuthMiddleware` logic, with the same bodies and claim roles;
   - otherwise → 401.
3. Any other token goes to `verify_access_token(conn, key, token, cfg.api_resource_url, "cms:api")`. `None` → 401 `{"error":"invalid token"}`.
4. `cache.get_or_lookup(sub)`. The outcomes:
   - lookup not configured → 503 `{"error":"role lookup unavailable"}`;
   - `None`, meaning no CMS role, banned or deleted → 403 `{"error":"Insufficient permissions"}`;
   - roles ∩ required = ∅ → the same 403.
5. Insert `AuthenticatedActor { user_id: sub, email, primary_role: "authenticated", app_roles: roles }` and call the inner service.

**`GET /oauth/me`** (Protected, `api/oauth/me.rs`) returns `{sub, email, roles}` from `AuthenticatedActor`. The SPA uses it for display and UI role gating, so the UI follows the same live rule as the API. It replaces reads of GoTrue `app_metadata`.

**Gateway** (`apps/api/gateway/src/main.rs` `compose_routers_with_limits`):
- It reads `ADMIN_AUTH_MODE` once. The values:
  - `both`: default when unset;
  - `oauth`;
  - anything else → `DomainConfigError::InvalidConfig` at startup (fail closed).
- It builds one `Arc<RoleCache>` and two `CmsTokenLayer`s:
  - writer + administrator, for `protected`;
  - administrator, for `administrator` and the backup `AdministratorIngress` stack, at the same position as `administrator_layer` today.
- `legacy_jwt` = `Some(SupabaseAuthConfig from the same env as auth_layer_from_env)` in `both` mode, and `None` in `oauth` mode.
- `SupabaseAuthLayer` is then no longer mounted directly. Its logic runs inside `CmsTokenLayer` only in `both` mode. This keeps one layer type per mount and avoids a mode-dependent router type.

**CORS (R26)** in `api/oauth/mod.rs`:
- When `cfg.web_origin != cfg.issuer_origin`, `/oauth/token` and `/oauth/revoke` get `tower_http::cors::CorsLayer` with `allow_origin(exact web_origin)`, `allow_methods([POST])` and `allow_headers([CONTENT_TYPE])`, without credentials.
- Otherwise there is no layer.
- `tower-http` (`cors`) is added to `domain_auth/Cargo.toml`; it is already in the workspace lock via `gateway`.
- Other admin API routes keep today's deployment model, which is same-origin or proxied. ts07 "backup routes carry no CORS headers" stays true.

### D7. UX P3 step 2: web (R23-R25)

**New `apps/web/src/auth/admin-oauth.ts`:**
- PKCE:
  - verifier = 32 random bytes from `crypto.getRandomValues`, base64url;
  - challenge = base64url(SHA-256) via `crypto.subtle`;
  - `state` = 16 random bytes, base64url. The alphabet has no `.`, so a normal `state` can never carry the re-auth prefix `r.`.
- `beginSignIn(returnTo)` stores `{verifier, state, returnTo}` in `sessionStorage['cms_admin_pkce']`. `returnTo` must start with `/admin` and not `//`. It then navigates to `{oauthHandoffBase()}/oauth/authorize?response_type=code&client_id=cms-admin&redirect_uri={origin}/admin/auth/callback&code_challenge&code_challenge_method=S256&state`. No resource or scope is sent: the server binds first-party clients (D6).
- `exchangeCode(code, state)` checks `state`, posts `grant_type=authorization_code` to `/oauth/token`, and stores the result.
- Token store:
  - the access token and its expiry in module memory;
  - the refresh token in `sessionStorage['cms_admin_refresh']` (§6.6-6).
- `getCmsAccessToken()` returns the in-memory token.
- `refresh()` runs single-flight: `grant_type=refresh_token&client_id=cms-admin`. It rotates the stored refresh token. On a 400 or network error it clears tokens and emits `expired`.
- A silent refresh timer fires at `expires_in − 60 s`.
- `cmsFetch(input, init)` adds the Bearer header:
  - on 401: one `refresh()`, then one retry;
  - a 403 whose body is `{"error":"Insufficient permissions"}` emits `access-changed`.
- `signOut()`:
  1. POST `/oauth/revoke token=<refresh>`, ignoring the result;
  2. `getSupabaseClient().auth.signOut()`;
  3. clear storage and memory;
  4. navigate to `/admin/login?signed_out=1`.
- **Re-authorization without leaving the page** (S8, Q1, §6.6-8), `startReauth()`:
  1. Create fresh PKCE in this tab's `sessionStorage['cms_admin_reauth'] = {verifier, state}`. The `state` carries the prefix `r.` (for example `r.` + 16 random bytes, base64url), which marks it as a pending re-auth. It builds the authorize URL exactly as `beginSignIn` does, with that `state`.
  2. Open a same-origin `BroadcastChannel('cms-admin-auth')` and listen. A message `{type: 'cms-admin-callback', code, state}` is accepted only when `state` equals this tab's pending `cms_admin_reauth.state`. Every other tab ignores it, because only the tab holding the matching `state` and verifier can redeem. On a match, it calls `exchangeCode` with its own stored verifier, clears `cms_admin_reauth`, and posts `{type: 'cms-admin-reauth-done', state}` on the channel. **Before it installs the new tokens, it checks the identity**, as in step 2a. Only then does it close the modal.

  2a. **Same-user check.** `startReauth` records the expiring session's `sub` (from the last `/oauth/me`) in `cms_admin_reauth.sub`. After the exchange, it calls `GET /oauth/me` with the new access token, before the token is put in the store:
     - **Same `sub`.** Install the tokens and close the modal. The user continues with their unsaved edits.
     - **Different `sub`.** The user picked "Use another account" in the pop-up or new tab. The tab must not continue the old user's unsaved work under another identity.
       - POST `/oauth/revoke` with the new refresh token. Discard the new tokens; nothing is stored.
       - Keep the modal open in the state **"That's a different account"**: "You signed in as {new email}, but this page belongs to {old email}. Sign in again as {old email} to keep your changes."
       - Actions: "Sign in again" (fresh step 1, which shows the S1a form via `switch=1` so the user can pick the right account) and "Sign out" (explicit sign-out of the old session; unsaved edits are lost; the dialog says so on the button's description).

       This keeps §6.6-8: nothing navigates away unless the user chooses Sign out.
     - **`/oauth/me` fails** (network or 401). Treat it like a failed refresh: discard the tokens and return to "Your session expired". BroadcastChannel is same-origin by specification, so no origin check is needed. A code alone is useless without the verifier, which never leaves this tab.
  3. Primary path: `window.open(authorizeUrl, 'cms-reauth', 'popup,width=480,height=640')` inside the "Sign in again" click handler.
  4. A `null` result (pop-up blocked) switches the modal to "Pop-up was blocked", with two user-initiated actions:
     - "Try again" (repeats step 3);
     - **"Open sign-in in a new tab"**, a real `<a href={authorizeUrl} target="_blank" rel="noopener">`. A link click is not subject to pop-up blocking. With `noopener`, the new tab has no `window.opener` and an empty `sessionStorage`; the handoff does not need either.

     No path in the modal navigates the editor tab.
  5. While waiting, the modal shows "Finish signing in in the other window or tab". The pending `state` stays valid until the code expires (`CODE_TTL_SECS`, 10 min). After that, "Sign in again" starts a fresh step 1.

**New `apps/web/src/app/admin/auth/callback/page.tsx` (S7)**, routed in `App.tsx` outside `ProtectedRoute`:
- **Re-auth handoff (pop-up or new tab).** When `state` starts with `r.`, the code belongs to a pending re-auth in another tab, and the callback **never redeems it**:
  1. It posts `{type: 'cms-admin-callback', code, state}` on `BroadcastChannel('cms-admin-auth')`.
  2. It removes `code` from the address bar with `history.replaceState`.
  3. It waits up to 5 s for `cms-admin-reauth-done` with the same `state`:
     - on receipt, in a pop-up (`window.name === 'cms-reauth'`) it calls `window.close()`; in a tab it shows "You're signed in again. Return to the tab where you were working." with a "Close this tab" button (`window.close()`, best effort);
     - on timeout, it shows "We couldn't find the tab that asked to sign in. It may have been closed." with "Open the admin here" (`beginSignIn('/admin')`, a fresh sign-in in this tab only).

  This works whether or not `window.opener` exists.
- **Normal sign-in** (no `r.` prefix): it runs `exchangeCode` against `sessionStorage['cms_admin_pkce']` and calls `navigate(returnTo)`.
- Errors:
  - `state` mismatch, `invalid_grant` or an `error=` parameter → "Sign-in link expired" + "Start again" (`beginSignIn(saved returnTo or '/admin')`);
  - network or 5xx → "Can't reach the server" + Retry.

  No token is stored on any error.

**Modified files:**
- `AuthContext.tsx`: the only token source.
  - On load: an in-memory token, otherwise `refresh()` from `sessionStorage`, otherwise unauthenticated.
  - `user`/`userInfo` come from `GET /oauth/me`, keeping the same context fields (`token`, `authenticated`, `userInfo`, `getAccessToken`, `signOut`/`logout`). `session` and `user` keep their names and are adapted to the `/oauth/me` shape.
  - It subscribes to `expired` / `access-changed` / `popup-blocked` / `reauth-done` and renders `SessionModal`.
- `ProtectedRoute.tsx`: waits for a CMS token. When the user is unauthenticated, it calls `beginSignIn(location.pathname + location.search)`. This is an initial sign-in, so no edits exist yet.
- `/admin/login`:
  - without an OAuth `from`, it calls `beginSignIn(from)` on mount;
  - with `signed_out=1`, it shows the "Signed out" card instead;
  - when `from` carries `client_id=cms-admin`, it renders the admin variant: title "Sign in to My CMS", stepper "Sign in · Verify access · Open admin", no app card.
- `infrastructure/utilities.auth.ts`, `infrastructure/graphQL/graphql-client.ts` and `config/api.config.ts` (`authenticatedFetch`) take tokens from `admin-oauth.ts` and go through `cmsFetch`. `createAuthHeaders` is unchanged.
- `app/admin/components/admin-only-route.tsx`, `left-menu.tsx` and `app/admin/mcp/page.tsx` read roles from `userInfo.roles` (`/oauth/me`) instead of `user.app_metadata.roles`.

**New `apps/web/src/auth/SessionModal.tsx` (S8).** A dialog with `aria-modal`, focus trap and no Esc dismissal. States:
- "Your session expired" → "Sign in again" (`startReauth`, pop-up) → "Finish signing in" (waiting, "Open the window again").
- "That's a different account": shown when re-auth returned another `sub` (D7 step 2a). It offers "Sign in again" or "Sign out", and the Sign out description warns that unsaved changes will be lost.
- "Pop-up was blocked": "Try again" and "Open sign-in in a new tab" (link). Both are user-initiated, and neither navigates this tab. There is no same-tab sign-in option.
- "Your access changed": "Go to dashboard" / "Sign out".

The failed request is not replayed. Page state is untouched, because the modal renders over the page and nothing navigates.

**Unchanged.** `supabase-debug-menu.tsx` stays dev-only and keeps its GoTrue calls (§6.3).

### D8. UX P3 step 3 (R27)
- **Gateway.** Delete the `ADMIN_AUTH_MODE` parsing and pass `legacy_jwt: None`. Remove the `legacy_jwt` parameter and branch from `CmsTokenLayer`. Remove `use domain_auth::auth_layer_from_env` (changed from `factory::` in unit 1).
- **Q2 prune decision.** Delete `auth_layer_from_env`, its tracing-capture tests and its `pub use` in `lib.rs`, because the gateway was the only caller. Keep these in `jwt.rs`:
  - `SupabaseAuthConfig`, `SupabaseClaims` and `validate_supabase_token`, used by `/oauth/session` and `OAuthConfig.gotrue`;
  - `SupabaseAuthLayer` / `SupabaseAuthMiddleware`.

  The layer types are kept because `domain_posts/src/api/post/graphql/tests.rs:42,160` still composes `SupabaseAuthLayer` in tests. Deleting it would mean rewriting those tests against a DB-backed layer, which is out of proportion for this intent. Its doc comment states it is not mounted by the gateway.
- **Gateway tests** (`gateway/src/main.rs` tests module, `tests/mcp_mutations_fail_closed.rs`). The JWT-minting helpers (`mint_token`, `admin_token`, `bearer`, around line 1132) are replaced by CMS tokens issued through `domain_auth::testing::{insert_access, insert_refresh, TokenGrant}`. The gateway already has a dev-dependency on `domain_auth` with `test-support` (D2). The tests use the test Postgres and a wiremock role lookup, the same pattern as `domain_mcp/tests/protocol.rs:119-132`. Add a test that a GoTrue JWT gets 401 on a protected route. ts07 tests stay.
- **Docs and config.**
  - Remove `ADMIN_AUTH_MODE` from every `.env`/compose example under `apps/` and `deployments/`.
  - `docs/architecture/software-architecture.md`: update the flowchart label "domain_auth: Supabase JWT layer" → "authorization server + CMS token layer", the backend-composition row, and the route model ("live role lookup, ≤ 30 s cache"). Add a short "Admin sign-in" subsection that links §6.2.
  - `docs/features/mcp.md`: Connected apps and the S4 page.
  - `docs/postman_collection/D Tech - My Cms.postman_collection.json`: add `GET /oauth/grants`, `DELETE /oauth/grants/{client_id}` and `GET /oauth/me`.

## Diagrams

Use case: actors and goals.

```mermaid
flowchart LR
  W([Writer / Administrator])
  C([MCP client app])
  M([Maintainer])
  subgraph CMS
    U1((Connect an app S1-S5))
    U2((See and revoke connected apps S6))
    U3((Sign in to admin S1/S7))
    U4((Recover an expired session S8))
    U5((Sign out))
    U6((Change auth code safely STR))
  end
  W --> U1 & U2 & U3 & U4 & U5
  C --> U1
  M --> U6
```

Changed MCP connect flow (UX P1, D4).

```mermaid
sequenceDiagram
  autonumber
  actor U as User
  participant C as MCP client
  participant W as Web /admin/login
  participant G as GoTrue
  participant A as domain_auth api/oauth
  participant R as Role lookup (Admin API)
  C->>A: GET /oauth/authorize (client_id, redirect_uri, S256, state)
  A-->>W: 307 /admin/login?from=/oauth/authorize?...&client_name=Claude%20Desktop
  alt GoTrue session exists (S1b)
    U->>W: click "Continue as {email}"
  else no session (S1a)
    U->>W: email + password
    W->>G: signInWithPassword
  end
  W->>W: S2 "Taking you to the permission review..." (form disabled)
  W->>A: form POST /oauth/session
  alt origin/return_to/token bad
    A-->>U: S5 template (PageExpired / InvalidLink / SignInExpired)
  else ok
    A-->>U: 303 /oauth/authorize + oauth_session cookie
  end
  A->>R: current_roles_if_writer(sub)
  alt no role
    A-->>U: S5 NoAccess (403) "Use another account"
  else allowed
    A-->>U: S3 consent (name + not verified, host, Signed in as email, plain scopes)
    U->>A: POST /oauth/authorize decision (csrf, Origin)
    alt allow (third-party)
      A-->>U: 200 S4 "Access granted" (meta refresh 1 s to redirect_uri?code&state)
      U->>C: redirect_uri?code&state
    else deny
      A-->>C: 307 redirect_uri?error=access_denied&state
    end
  end
```

Connected apps (UX P2, D5).

```mermaid
sequenceDiagram
  autonumber
  actor U as User
  participant S as Web /admin/mcp
  participant GW as Gateway protected mount
  participant A as domain_auth grants
  participant DB as oauth_* tables
  participant M as domain_mcp /mcp
  M->>A: verify_access_token(token, MCP, mcp:read)
  A->>DB: lookup + touch_last_used (<= 1 write/min)
  S->>GW: GET /oauth/grants (Bearer)
  GW->>A: AuthenticatedActor(sub)
  A->>DB: list_grants(sub) (first_party = false)
  A-->>S: [{name, connected_at, last_used_at, status}]
  U->>S: Revoke / Remove -> confirm
  S->>GW: DELETE /oauth/grants/{client_id}
  A->>DB: revoke_grant(sub, client_id)
  A-->>S: 204 (or 404 if not the caller's / first-party / unknown)
  Note over M,DB: afterwards the next /mcp call gets 401 and the next refresh at /oauth/token gets invalid_grant
```

Admin sign-in (UX P3, D6 + D7).

```mermaid
sequenceDiagram
  autonumber
  actor U as User
  participant S as SPA (AuthContext, admin-oauth.ts)
  participant L as /admin/login
  participant A as domain_auth /oauth/*
  participant R as Role lookup
  participant GW as Gateway CmsTokenLayer
  U->>S: open /admin/posts
  S->>S: ProtectedRoute: no token -> beginSignIn (PKCE in sessionStorage)
  S->>A: GET /oauth/authorize?client_id=cms-admin&redirect_uri=/admin/auth/callback&S256&state
  alt no oauth_session cookie
    A-->>L: 307 /admin/login?from=...client_id=cms-admin (admin variant S1a/S1b, S2)
    L->>A: POST /oauth/session -> 303 /oauth/authorize + cookie
  end
  A->>R: current_roles_if_writer(sub)
  alt allowed (first_party: consent skipped)
    A-->>S: 307 /admin/auth/callback?code&state
  else no role
    A-->>U: S5 NoAccess
  end
  S->>S: S7 check state
  S->>A: POST /oauth/token (code, verifier, client_id=cms-admin)
  A->>R: re-check roles
  A-->>S: access (1 h, aud = CMS_API_RESOURCE_URL, cms:api) + refresh (8 h)
  S->>GW: API call Bearer access
  GW->>A: verify_access_token(API, cms:api)
  GW->>R: RoleCache.get_or_lookup(sub) (<= 30 s)
  GW-->>S: 200 / 401 / 403
  U->>S: Sign out
  S->>A: POST /oauth/revoke (refresh)
  S->>S: GoTrue signOut, clear storage -> /admin/login?signed_out=1
```

S8 session expired: re-authorization in a pop-up or a new tab that keeps edits (Q1, §6.6-8, D7). The editor tab never navigates.

```mermaid
sequenceDiagram
  autonumber
  actor U as User
  participant T as Editor tab (SPA)
  participant W as Pop-up or new tab
  participant B as BroadcastChannel cms-admin-auth
  participant A as domain_auth /oauth/*
  T->>A: API call -> 401
  T->>A: refresh() -> 400 invalid_grant
  T->>T: SessionModal "Your session expired" (page state untouched)
  U->>T: Sign in again
  T->>T: fresh PKCE, state = r.random, kept in this tab's sessionStorage
  T->>B: listen
  T->>W: window.open(authorize URL, "cms-reauth")
  alt pop-up blocked
    T->>T: modal "Pop-up was blocked" with Try again and Open sign-in in a new tab
    U->>W: click link (target _blank, rel noopener, no opener)
  end
  W->>A: authorize -> /admin/login (S1b) -> /oauth/session -> authorize
  A-->>W: 307 /admin/auth/callback?code&state
  W->>W: state starts with r. so do not redeem
  W->>B: post cms-admin-callback (code, state)
  B-->>T: message
  T->>T: state equals pending state? otherwise ignore
  T->>A: POST /oauth/token (code + own verifier)
  A-->>T: new token pair
  T->>B: post cms-admin-reauth-done (state)
  B-->>W: done
  W->>W: pop-up closes, or tab shows "Return to the tab where you were working"
  T->>A: GET /oauth/me with the new access token
  alt same sub as the expired session
    T->>T: install tokens, close modal, edits still on the page
  else different sub (another account was chosen)
    T->>A: POST /oauth/revoke (new refresh token)
    T->>T: discard tokens, modal "That's a different account" (Sign in again or Sign out)
  end
```

CMS token layer request decision (D6).

```mermaid
flowchart TD
  Q[Request on protected / administrator / backup mount] --> H{Bearer header?}
  H -- no --> E401a[401 Missing Authorization header]
  H -- yes --> J{JWT shape?}
  J -- yes --> MODE{legacy_jwt set? both mode}
  MODE -- yes --> LEG[Supabase validation + claim roles, as today]
  MODE -- no --> E401b[401]
  J -- no --> V{verify_access_token API audience, cms:api}
  V -- none --> E401c[401 invalid token]
  V -- sub --> C{RoleCache hit < 30 s?}
  C -- no --> L[CurrentRoleLookup.identity]
  L -- unconfigured --> E503[503]
  L -- none --> E403[403 Insufficient permissions]
  L -- identity --> C2[cache it]
  C -- yes --> RR{roles intersect required?}
  C2 --> RR
  RR -- no --> E403
  RR -- yes --> OK[insert AuthenticatedActor -> handler]
```

SPA session state (D7).

```mermaid
stateDiagram-v2
  [*] --> Loading
  Loading --> SignedIn: memory token or refresh() ok
  Loading --> SigningIn: no refresh token
  SigningIn --> Callback: redirect back (S7)
  Callback --> SignedIn: state ok + token
  Callback --> CallbackError: state mismatch / invalid_grant / network
  CallbackError --> SigningIn: Start again
  SignedIn --> SignedIn: silent refresh ok
  SignedIn --> Expired: refresh failed (after 1 retry)
  Expired --> Reauth: Sign in again (pop-up)
  Reauth --> SignedIn: code from pop-up or new tab redeemed by this tab
  Reauth --> PopupBlocked: window.open null
  PopupBlocked --> Reauth: Try again
  PopupBlocked --> Reauth: Open sign-in in a new tab (link)
  Reauth --> WrongAccount: code redeemed but sub differs (tokens revoked)
  WrongAccount --> Reauth: Sign in again
  WrongAccount --> SignedOut: Sign out (explicit)
  SignedIn --> AccessChanged: 403 Insufficient permissions
  AccessChanged --> SignedOut: Sign out
  SignedIn --> SignedOut: Sign out (revoke + GoTrue signOut)
  SignedOut --> SigningIn: Sign in
```

ER: columns added to existing OAuth tables (D5).

```mermaid
erDiagram
  oauth_clients ||--o{ oauth_access_tokens : client_id
  oauth_clients ||--o{ oauth_refresh_tokens : client_id
  oauth_clients {
    text client_id PK
    text name
    text redirect_uris
    boolean first_party "NEW, default false"
  }
  oauth_access_tokens {
    bytea token_hash PK
    text client_id
    text sub
    text resource "MCP or CMS API audience"
    text scope "mcp:read or cms:api"
    timestamptz last_used_at "NEW"
  }
  oauth_refresh_tokens {
    bytea token_hash PK
    bytea access_hash
    text client_id
    text sub
    timestamptz granted_at "NEW, carried across rotation"
  }
```

Module dependencies after STR P2/P3 (D2, D3).

```mermaid
flowchart LR
  subgraph domain_mcp
    MA[api/mcp.rs, api/credentials.rs] --> MH[handlers/bearer, credentials, tools]
    MH --> MD[domain/config, policy, credential]
    MH --> MI[infra/credential_store]
  end
  subgraph domain_auth
    AA[api/oauth/*, api/cms_token_layer.rs] --> AH[handlers/oauth/*]
    AH --> AD[domain/config, roles, secrets, error]
    AH --> AI[infra/oauth_store pub crate, infra/role_lookup]
    F[lib.rs facade: verify_access_token, current_roles_if_writer, CmsTokenLayer]
  end
  subgraph domain_posts
    PC[commands.rs]
  end
  MH --> F
  MH --> PC
  GW[gateway main.rs] --> F
```

## Acceptance criteria

Unless stated otherwise, the commands run from `apps/api` (Rust) or `apps/web` (web). "Test" means an automated test committed in the named file.

**Structure (units 1-3)**
- **AC1 (R9, S-21).** On each of units 1, 2 and 3:
  - `cargo test -p domain_auth -p domain_mcp -p gateway` and `cargo test --workspace` exit 0;
  - `cargo clippy -p domain_auth -p domain_mcp -p gateway --all-targets` reports no warning in files the PR changed;
  - `pnpm lint` (apps/web) exits 0;
  - `git diff main -- apps/api/domain_auth/tests/oauth_http.rs apps/api/domain_mcp/tests/protocol.rs` shows no changed `assert`/`assert_eq!`/status/body expectation. Only import paths or helper moves are allowed.
- **AC2 (R9).** A compile-only test, `apps/api/domain_auth/tests/public_paths.rs`, added in unit 1 and kept through unit 3, `use`s every path marked "kept" in the D2 "Public paths" table, plus `domain_auth::looks_like_jwt` from unit 1 and `verify_access_token`, `AccessSubject` and `current_roles_if_writer` from unit 2. `cargo test -p domain_auth --test public_paths` passes on units 1, 2 and 3.
  - `cargo build -p domain_mcp -p domain_backup -p gateway -p domain_posts --all-targets` passes on each STR unit.
  - Non-test code in other crates changes its `domain_auth` usage only where the design asks for it. In `git diff main` of a unit, filtered to lines matching `domain_auth::` outside `apps/api/domain_auth/`, the only changed lines are:
    - unit 1: the gateway's `auth_layer_from_env` import, and `domain_mcp`'s switch to `domain_auth::looks_like_jwt`;
    - unit 2: `domain_mcp`'s switch to `domain_auth::verify_access_token` and `domain_auth::current_roles_if_writer`.
  - This AC does not restrict changes the design itself requires in other crates. These are expected, not exceptions:
    - `domain_mcp` unit 1: `auth.rs` → `domain/policy.rs`, the `credentials.rs` split, `hmac_key_from_env` → `config.rs`, migrations → `src/migrations/`;
    - `domain_mcp` unit 2: `McpConfig` gains `mutations_enabled` and the HMAC validation, `tools.rs` imports `domain_posts::commands`;
    - `domain_posts` unit 2: the new `commands.rs` and its `pub mod`;
    - `domain_mcp` unit 3: the full `api/` / `handlers/` / `domain/` / `infra/` split.
  - In test files outside `domain_auth/src`, the only `domain_auth` import change is `oauth::store` → `testing as store`. `domain_mcp`'s own test imports change as listed in D1 R3 and D2 R7 (import lines only, per AC1).
- **AC3 (R1, S-22).** `ls apps/api/domain_auth/src/main.rs apps/api/domain_auth/src/observability.rs apps/api/domain_auth/src/domain/env.rs` reports all three missing. `grep -n '\[\[bin\]\]' apps/api/domain_auth/Cargo.toml` prints nothing. `grep -rn 'domain_auth::observability\|domain_auth::factory' apps/api/domain_media/src apps/api/domain_user/src` prints nothing.
- **AC4 (R2, S-23).** After `cargo fmt -p domain_auth`, `grep -vE '^\s*(//|#!?\[|pub mod |mod |pub use |$)|^\s+[A-Za-z0-9_:, {}]+,?$|^\s*\}\s*;?$' apps/api/domain_auth/src/lib.rs` prints nothing. The second and third alternatives tolerate rustfmt wrapping a `pub use x::{` list, meaning continuation lines of bare paths and the closing `};`. A line with code, such as `(`, `=`, `fn` or `let ... =`, still fails. `ls apps/api/domain_auth/src/factory.rs` reports missing.
- **AC5 (R3, S-24).**
  - `grep -rnF "split('.')" apps/api/domain_mcp/src apps/api/domain_auth/src` matches exactly one non-test line, inside `domain_auth/src/jwt.rs` `looks_like_jwt`. This catches both the `.count()` form (`oauth_bearer.rs:14`) and the `.collect()` form (`credentials.rs:70`).
  - `grep -rn "looks_like_jwt" apps/api/domain_mcp/src` shows only calls to `domain_auth::looks_like_jwt`, with no `fn looks_like_jwt`.
  - `ls apps/api/domain_mcp/src/auth.rs` reports missing and `apps/api/domain_mcp/src/domain/policy.rs` exists.
  - `domain_mcp/src/domain/credential.rs` and `src/infra/credential_store.rs` exist, and `src/credentials.rs` does not.
  - `ls apps/api/domain_auth/src/migrations apps/api/domain_mcp/src/migrations` succeeds, and `apps/api/domain_auth/src/oauth/migrations.rs` and `apps/api/domain_mcp/src/migrations.rs` are gone.
- **AC6 (R4, S-25).**
  - `grep -rn "domain_auth::oauth::store" apps/api/domain_mcp`, tests included, prints nothing.
  - `grep -rn "oauth::store" apps/api --include=*.rs`, excluding `domain_auth/src`, prints nothing.
  - The store module is declared `pub(crate)`.
  - `domain_mcp/src` (non-test) reaches `domain_auth` token verification only through `domain_auth::verify_access_token`.
  - `cargo test -p domain_mcp --test protocol`, `cargo test -p domain_auth` and `cargo test -p domain_backup real_restore` pass through `domain_auth::testing`, with no assertion change.
- **AC6b (R4).**
  - `grep -rln "domain_auth::testing" apps/api --include=*.rs` lists only files under a `tests/` directory, `*/tests/*.rs` inside `src` test modules (for example `domain_backup/src/infra/tests/`), or `#[cfg(test)]` modules.
  - `grep -n "test-support" apps/api/*/Cargo.toml` shows the feature defined in `domain_auth` and enabled only in `[dev-dependencies]` sections.
  - `domain_auth/src/testing.rs` contains only `pub use` lines.
- **AC7 (R5, S-26).** `grep -rn "domain_posts::handlers\|domain_posts::domain" apps/api/domain_mcp` prints nothing. `apps/api/domain_posts/src/commands.rs` exists. `grep -n "domain_posts::commands" docs/architecture/software-architecture.md` matches inside "Data and integration boundaries".
- **AC8 (R6, S-27).** `grep -rn "CurrentRoleLookup::from_env" apps/api/domain_auth/src apps/api/domain_mcp/src` matches only inside `current_roles_if_writer` and `CmsTokenLayer`'s cache, after unit 6. `role_allowed`, `current_role_allows`, `authorize_actor` and `issue_allowed` either no longer exist or are one-line calls to `current_roles_if_writer`.
- **AC9 (R7, S-28).** `grep -rn "env::var" apps/api/domain_auth/src apps/api/domain_mcp/src`, ignoring `#[cfg(test)]` modules and `tests/`, matches only:
  - the config module in each crate: `domain/config.rs` from unit 3, and `domain_mcp/src/config.rs` / `domain_auth/src/oauth/config.rs` before that. This includes `domain_mcp`'s `hmac_key_from_env` and the HMAC validation; no match remains in `credentials.rs`, `credential.rs`, `credential_store.rs` or `service.rs`;
  - `CurrentRoleLookup::from_env`;
  - the single env reader in `jwt.rs` for `auth_layer_from_env`, until unit 8.

  `grep -rn "mutations_allowed\|MCP_MUTATIONS_ENABLED" apps/api/domain_mcp/src` matches only `domain/config.rs` and tests. The `tests/protocol.rs` mutation-flag tests pass.
- **AC10 (R8, S-29).**
  - The directories `api/ handlers/ domain/ infra/ migrations/` exist under both `domain_auth/src` and `domain_mcp/src`.
  - `grep -rln "axum" apps/api/domain_auth/src/handlers apps/api/domain_mcp/src/handlers` prints nothing.
  - `cargo test -p domain_auth handlers::oauth::token` runs and passes the four tests: wrong verifier, code reused, refresh reused and refresh with another client. Each returns `InvalidGrant`, and none of them builds an axum `Router` or `oneshot` request.

**UX P1 (unit 4)**
- **AC11 (R10, S-1).** In `oauth_http.rs`, given a registered client named `<script>x</script>` and no session, when `GET /oauth/authorize` is requested, then the 307 `Location` carries `client_name` with that raw value URL-encoded outside `from`. Given a client row with a 150-char name, inserted directly in the DB, then `client_name` decodes to 100 chars.

  In `login/page.test.tsx`, given `?from=/oauth/authorize?client_id=x...&client_name=<script>x</script>`, then:
  - the heading reads "Connect an app to My CMS";
  - the stepper shows Sign in / Review / Done;
  - the text `<script>x</script>` is rendered as text, with no `script` element added;
  - a "not verified" badge is shown;
  - a 150-char `client_name` renders 100 chars.
- **AC12 (R11, S-2).** In `login/page.test.tsx`, given a mocked GoTrue session for `duc@example.com` in OAuth mode, then the button "Continue as duc@example.com" is shown and no email input exists. When "Use another account" is clicked, then GoTrue `signOut` is called and the email and password inputs appear. Throughout, the handoff mock is not called until a button is clicked.
- **AC13 (R12, S-3).** In `login/page.test.tsx`, when "Continue as…" is clicked, then the text "Taking you to the permission review…" is visible, inputs and buttons are disabled, and `submitOAuthHandoff` was called once.
- **AC14 (R13, S-4).** In `oauth_http.rs`, given a session for a writer with email `w@example.com`, when `GET /oauth/authorize` returns the consent page, then the body:
  - contains the client name and "not verified", the redirect host, "Signed in as" `w@example.com` and a "Not you?" link containing `switch=1`;
  - contains "Read content" and Allow and Deny buttons;
  - contains no `<link`, `<script`, `src=` or `http(s)://` outside `<details>` and hidden inputs;
  - contains "Create and edit drafts" only when `MCP_MUTATIONS_ENABLED=true`. Run it with both values.
- **AC15 (R14, S-5).** In `oauth_http.rs`:
  - Given a third-party client, when POST `/oauth/authorize decision=allow` (valid CSRF/Origin), then the status is 200 with `text/html`. The body has a `meta http-equiv="refresh"` with `1;url=` to the registered `redirect_uri` with `code` and `state`, and a "Return to app now" link to the same URL. The headers include `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, and a `Set-Cookie` clearing `oauth_session`. The code redeems once at `/oauth/token`.
  - When `decision=deny`, then the status is 307 with `Location` `error=access_denied&state=...`.
  - In unit 6: given `cms-admin`, the GET returns 307 to the callback, never the S4 page.
- **AC16 (R15, S-6).** In `oauth_http.rs`, for each case the response is `text/html` with the UX table's exact title and message, and the expected action:

  | Case | Status | Title | Action |
  |---|---|---|---|
  | unknown client; unregistered `redirect_uri` | 400 | "This link isn't valid" | none, and the body does not contain the supplied `redirect_uri` |
  | no role | 403 | "You don't have access" | "Use another account" |
  | foreign Origin; bad CSRF | 403 | "This page expired" | none |
  | `/oauth/session` invalid token | 401 | "Your sign-in expired" | "Sign in again" link to `/admin/login?from=` |
  | authorize or session burst | 429 | "Too many attempts" | none |
  | forced store error | 500 | "Something went wrong" | "Retry" |

  A sweep over every `/oauth/authorize` and `/oauth/session` response in the suite asserts that no `Content-Type` is `text/plain`.
- **AC16b (R15, D4 CSP).** In `oauth_http.rs`, the consent page, the S4 page and each S5 error page carry:
  - `Content-Security-Policy` containing `default-src 'none'`, `style-src 'unsafe-inline'`, `frame-ancestors 'none'` and `base-uri 'none'`, and not containing `form-action`;
  - `X-Frame-Options: DENY`.

  After Allow, the S4 forward URL still targets the client's registered `redirect_uri`.
- **AC17 (R16, S-7).** `cargo test -p domain_auth --test oauth_http` passes. In `git diff` for unit 4, the assertions on CSRF, Origin, PKCE (`invalid_grant` on a wrong verifier), single-use codes, refresh rotation and role re-check (`refresh_denied_after_role_removed`, `consent_csrf_and_role_denial`) are unchanged. Only the post-Allow `Location` reads change to the S4 page helper. Token lifetimes (`ACCESS_TTL_SECS`, `REFRESH_TTL_SECS`, `CODE_TTL_SECS`) are unchanged in the diff.

**UX P2 (unit 5)**
- **AC18 (R17, S-8).** In `admin/mcp/page.test.tsx`, given mocked APIs, then:
  - three headings are shown: "Connect an app", "Connected apps" and "Fallback credentials";
  - the server URL has a Copy button;
  - an ordered list has 3 items;
  - the protocol text sits inside a closed `<details>` "Technical details";
  - the fallback-credentials `<details>` is closed by default and, when opened, each row shows a status badge (active, expired or revoked), a created date and an expiry date;
  - no "Upgrade note" alert exists, and its text is inside "Technical details".
- **AC19 (R18, S-9).** In the new `domain_auth/tests/oauth_grants.rs` (Postgres + wiremock), given user A with grants for clients X and `cms-admin` and user B with a grant for Y, then:
  - `GET /oauth/grants` as A returns exactly [X], never `cms-admin`;
  - as B, `DELETE /oauth/grants/X` returns 404 and A's X tokens are still valid;
  - as A, `DELETE /oauth/grants/cms-admin` returns 404.
- **AC20 (R18, S-10).** In `oauth_grants.rs`, given A's X access and refresh tokens, when A calls `DELETE /oauth/grants/X` (204), then the access token gets 401 on `/mcp` (domain_mcp app with the same DB) and the refresh token gets `400 {"error":"invalid_grant"}` at `/oauth/token`. Given an expired, unrotated grant, then it is listed with `status: "expired"`, and after DELETE it is no longer listed.
- **AC21 (R19, S-11).** In `oauth_grants.rs`, given a fresh access token, `last_used_at` is null. When one `/mcp` call is made, `last_used_at` is set and `GET /oauth/grants` shows it. When a second call is made within 60 s, `last_used_at` is unchanged. After a code exchange, `connected_at` equals `granted_at` and stays the same after a refresh rotation.

**UX P3 step 1 (unit 6)**
- **AC22 (R20, S-19).** In `oauth_http.rs`:
  - When `POST /oauth/register {"redirect_uris":[...], "client_name":"x", "first_party":true}` is sent, then the resulting client still gets the consent page on `GET /oauth/authorize`. Its DB row has `first_party = false`.
  - After `ensure_first_party_client`, `cms-admin` has `first_party = true` and the single redirect URI `{web_origin}/admin/auth/callback`.
  - `cms-admin` with any other `redirect_uri` gets the 400 "This link isn't valid" page.
- **AC23 (R20, R22, S-12, API half).** In `oauth_http.rs`, given a writer session, `GET /oauth/authorize?client_id=cms-admin&...` returns a 307 to `/admin/auth/callback?code&state`, and the body never contains the consent form. Given a user with no CMS role, it returns the S5 "You don't have access" page with 403.
- **AC24 (R21, S-13).** In the gateway or `oauth_http` test:
  - an MCP-audience token sent to a protected gateway route gets 401;
  - a `cms-admin` (API-audience) token sent to `/mcp` gets 401;
  - a third-party client asking `/oauth/authorize` for `resource=<CMS_API_RESOURCE_URL>` gets `error=invalid_target`.
- **AC25 (R22, S-14).** In the gateway tests, `oauth` mode, given a writer API token (wiremock roles = writer), a protected route gets 200, an administrator route gets 403 `{"error":"Insufficient permissions"}`, and a backup route gets 403.
- **AC26 (R22, S-15, API half).** Unit test of `RoleCache` with a 200 ms TTL plus a gateway test: given an admin token and wiremock roles = admin, the first request gets 200. When the wiremock answer is changed to no roles, a request within the TTL gets 200 (cached), and a request after the TTL gets 403. With the production constructor, the TTL is `Duration::from_secs(30)` (asserted).
- **AC27 (R26).** In `oauth_http.rs`:
  - With `OAUTH_LOGIN_URL=https://admin.example.com/admin/login` and issuer `https://cms.example.com`, a POST to `/oauth/token` and to `/oauth/revoke` with `Origin: https://admin.example.com` returns `Access-Control-Allow-Origin: https://admin.example.com`. An OPTIONS preflight is allowed for POST. `Origin: https://evil.example` gets no ACAO header.
  - With the default relative login URL, the responses carry no `Access-Control-*` header.
- **AC28 (R27, S-20 step 1).** Running the existing gateway auth tests (JWT-based, including ts03, ts07 and ts55) with `ADMIN_AUTH_MODE` unset and with `=both` passes unchanged. A new test asserts that in `both` a CMS API token is also accepted. `ADMIN_AUTH_MODE=bogus` makes `compose_routers_with_limits` return `InvalidConfig`.

**UX P3 step 2 (unit 7)**
- **AC29 (R23, S-12, web half).** In `auth/admin-oauth.test.ts` and `ProtectedRoute` tests (vitest, mocked `fetch` and `crypto`):
  - Given no tokens, rendering `/admin/posts` navigates to `/oauth/authorize` with `client_id=cms-admin`, `code_challenge_method=S256`, a 43-char challenge and a `state`, and `sessionStorage.cms_admin_pkce` holds a `returnTo` of `/admin/posts`.
  - When the callback receives a matching `state` and the token mock returns a pair, then `sessionStorage.cms_admin_refresh` is set, the access token is not in any storage, and the app navigates to `/admin/posts`.
  - No consent route is visited.
- **AC30 (R23, S-17).** In `admin/auth/callback/page.test.tsx`:
  - Given a stored `state` `s1`, when the callback receives `state=s2`, then "Sign-in link expired" and "Start again" are shown, `/oauth/token` is not called, and storage has no `cms_admin_refresh`.
  - When `/oauth/token` answers `400 invalid_grant` (reused code), the same screen is shown and nothing is stored.
  - When the network fails, "Can't reach the server" with Retry is shown.
- **AC31 (R23).** In `admin-oauth.test.ts`:
  - Given a token expiring in 120 s, a refresh is sent at about 60 s (fake timers) and the stored refresh token is replaced.
  - Given an API 401, `cmsFetch` refreshes once and retries once.
  - Concurrent 401s cause exactly one `/oauth/token` call.
- **AC32 (R24, S-16, Q1).** In `SessionModal` / `AuthContext` tests:
  - Given an editor page with typed text, when refresh returns 400, then the dialog "Your session expired" appears, the typed text is still in the input, and `window.location` did not change.
  - When "Sign in again" is clicked, `window.open` is called with the authorize URL and name `cms-reauth`. That URL's `state` starts with `r.` and equals `sessionStorage.cms_admin_reauth.state`.
  - When a `BroadcastChannel('cms-admin-auth')` message `{type: 'cms-admin-callback', code, state}` with the matching `state` arrives, then:
    - `/oauth/token` is called with the editor tab's own stored verifier;
    - `cms-admin-reauth-done` is posted;
    - `/oauth/me` is called with the new token and returns the same `sub` as before;
    - the dialog closes;
    - the typed text is unchanged and `window.location` never changed.
  - **Different account.** Given the same flow where `/oauth/me` returns a different `sub`, then:
    - `/oauth/revoke` is POSTed with the new refresh token;
    - `sessionStorage.cms_admin_refresh` and the in-memory token are not replaced with the new tokens;
    - the dialog shows "That's a different account" with "Sign in again" and "Sign out";
    - the typed text is unchanged and `window.location` did not change;
    - no API call is made with the new access token other than `/oauth/me`.
  - A message with a different `state` is ignored: no `/oauth/token` call and the dialog stays.
  - When `window.open` returns null, then:
    - "Pop-up was blocked" shows "Try again" and an `<a>` "Open sign-in in a new tab" with `target="_blank"`, `rel` containing `noopener`, and `href` equal to the pending authorize URL;
    - no button or link in the dialog targets the current tab;
    - after a matching channel message (simulating the new tab), the same success path runs.
  - Callback test (`admin/auth/callback/page.test.tsx`), given `?code=c&state=r.x`, `window.opener === null` and an empty `sessionStorage`:
    - it posts `{type: 'cms-admin-callback', code: 'c', state: 'r.x'}` on the channel;
    - `/oauth/token` is **not** called and no token is stored;
    - on a `cms-admin-reauth-done` for `r.x`, it shows "You're signed in again" (tab) or calls `window.close` (when `window.name === 'cms-reauth'`);
    - with no reply within 5 s (fake timers), it shows "We couldn't find the tab that asked to sign in" with "Open the admin here".
- **AC33 (R24, S-16, Q7, server half).** Each of these makes `/oauth/token grant_type=refresh_token` answer `invalid_grant`, so the next refresh (≤ 1 h access lifetime) fails and S8 follows per AC32:
  - (a) refresh token revoked via `/oauth/revoke`;
  - (b) wiremock user with `banned_until` in the future;
  - (c) wiremock user with `deleted_at` set;
  - (d) roles removed.

  In `oauth_http.rs` the cases are (a) the existing `revoking_refresh_revokes_linked_access`, (d) the existing `refresh_denied_after_role_removed`, and (b) and (c) as new tests. For (b), (c) and (d) the gateway also returns 403 after the cache TTL (AC26).
- **AC34 (R24, S-15, web half).** In `admin-oauth.test.ts`, when an API call returns `403 {"error":"Insufficient permissions"}`, then the dialog "Your access changed" with "Go to dashboard" and "Sign out" is shown.
- **AC35 (R25, S-18).**
  - In a web test, when Sign out is clicked, `/oauth/revoke` is POSTed with the stored refresh token, GoTrue `signOut` is called, storage is cleared, and the app lands on `/admin/login?signed_out=1` showing "Signed out". Given the GoTrue mock then has no session, opening an OAuth `from` shows the S1a form and no "Continue as".
  - In `oauth_http.rs`, after `/oauth/revoke` with a `cms-admin` refresh token, a refresh with it returns `invalid_grant`.
- **AC36 (R23).** `grep -rn "auth.getSession\|refreshSession\|app_metadata" apps/web/src --include=*.ts --include=*.tsx`, ignoring `*.test.*`, matches only `app/admin/login/page.tsx` and `app/admin/components/supabase-debug-menu.tsx`. `pnpm lint` and `pnpm test` exit 0.

**UX P3 step 3 (unit 8)**
- **AC37 (R27, S-20 step 3).**
  - In a gateway test, a valid GoTrue JWT with admin claims gets 401 on a protected route and on an administrator route.
  - All gateway tests, converted to CMS tokens, pass with `cargo test -p gateway`.
  - `grep -rn ADMIN_AUTH_MODE apps/ deployments/` prints nothing.
  - `grep -rn "SupabaseAuthLayer\|auth_layer_from_env" apps/api/gateway` prints nothing.
  - `grep -rn "auth_layer_from_env" apps/api` prints nothing.
  - The ts07 tests (`ts07_cookie_only_mutation_is_not_authorized`, `ts07_backup_routes_carry_no_cors_headers`) pass.
- **AC38 (R27, S-20 docs).** In `docs/architecture/software-architecture.md`:
  - the auth content describes `/oauth/authorize` with first-party `cms-admin`, the `CmsTokenLayer`, the live role lookup with a 30 s cache, and the two audiences;
  - `grep -n "Supabase JWT layer" docs/architecture/software-architecture.md` prints nothing.

  `docs/features/mcp.md` mentions Connected apps.
- **AC39 (R29).** These pass on every unit after it lands:
  - `tests/protocol.rs` `gotrue_jwt_is_rejected` (MCP rejects GoTrue JWTs);
  - `authorize_never_redirects_to_unregistered_uri` (R11a);
  - ts07 tests.

  `ACCESS_TTL_SECS == 3600` and `REFRESH_TTL_SECS == 8 * 3600` are unchanged. `grep -rn "Cookie" apps/api/domain_auth/src/api/cms_token_layer.rs` prints nothing.
- **AC40 (R28).** `git log --oneline main..` (or the merged PR list) shows 8 units in the D0 order. The STR P2 commit precedes the UX P3 step 1 commit.

Signal coverage:

| Signal | AC |
|---|---|
| S-1 | AC11 |
| S-2 | AC12 |
| S-3 | AC13 |
| S-4 | AC14 |
| S-5 | AC15 |
| S-6 | AC16, AC16b |
| S-7 | AC17 |
| S-8 | AC18 |
| S-9 | AC19 |
| S-10 | AC20 |
| S-11 | AC21 |
| S-12 | AC23, AC29 |
| S-13 | AC24 |
| S-14 | AC25 |
| S-15 | AC26, AC34 |
| S-16 | AC32, AC33 |
| S-17 | AC30 |
| S-18 | AC35 |
| S-19 | AC22 |
| S-20 | AC28, AC37, AC38 |
| S-21 | AC1, AC2 |
| S-22 | AC3 |
| S-23 | AC4 |
| S-24 | AC5 |
| S-25 | AC6, AC6b |
| S-26 | AC7 |
| S-27 | AC8 |
| S-28 | AC9 |
| S-29 | AC10 |
| CORS (review note 1) | AC27 |

## Risks

- **critical: authentication replacement (units 6, 8).** `CmsTokenLayer` becomes the only gate for every protected, administrator and backup route. A bug opens or locks the admin API.
  - Mitigations: `both` mode first (AC28), and tests in both modes.
  - The required-role lists are copied verbatim from `gateway/src/main.rs:389-397`.
  - The backup ingress keeps its layer order: timeout → header limit → auth.
  - A human security review is needed on units 6 and 8. This follows `docs/features/mcp-security-review.md`.
- **critical: security-critical code moves (unit 3).** The PKCE, single-use and rotation code moves files.
  - Mitigations: the R9 gate requires no change in `oauth_http.rs` expectations, and handler unit tests are added (AC10). The review must diff the logic, not only the paths.
- **critical: S4 puts the authorization code in an HTML body (unit 4).**
  - Mitigations: `no-store`, `no-referrer`, and only the registered, validated `redirect_uri`, HTML-escaped.
  - No JS and no external assets.
  - The code is issued exactly as today.
  - Residual: meta refresh to a custom app scheme may prompt or be ignored by some browsers. The "Return to app now" link covers that.
- **critical: grants API authorization (unit 5).**
  - The `sub` comes only from `AuthenticatedActor`, never from the request.
  - DELETE answers 404 alike for foreign, first-party and unknown clients (AC19).
- **critical: refresh token in `sessionStorage` (§6.6-6, accepted risk).** An XSS script can read it and use it for up to 8 h. This was accepted by the user. The HttpOnly BFF stays out of scope.
- **critical: first-party consent skip.**
  - The flag can only come from the startup upsert. DCR cannot set it (AC22).
  - The callback is a fixed redirect URI on our own origin.
  - The SPA verifies `state`, so a forced GET to `/oauth/authorize?client_id=cms-admin` leaks nothing.
  - **No CSRF cookie for `cms-admin` (explained, D6).** UX §6.3's "CSRF and Origin checks still run" applies to the browser POSTs that remain:
    - `/oauth/session` keeps its Origin check;
    - third-party consent keeps double-submit CSRF and Origin.

    `cms-admin` has no consent POST, so there is no form to protect. Its GET is protected by the fixed same-origin redirect URI, the SPA's `state` check and PKCE.
- **critical: clickjacking and CSP on server-rendered pages (unit 4).** Today the consent, error and redirect pages send no CSP and no `frame-ancestors`, so a hostile site could frame the consent page and trick an Allow click.
  - **Choice: fixed in UX P1** (D4, AC16b). The pages send `default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'` plus `X-Frame-Options: DENY`.
  - `form-action` is deliberately omitted, because `form-action 'self'` can block following the post-consent redirect to the client's `redirect_uri`.
  - This adds headers and changes no existing check, so it stays within R16.
  - Residual: a browser that ignores both headers can still frame the page. Double-submit CSRF and Origin still apply to the POST.
- **Re-auth handoff across tabs (S8).**
  - Only `{code, state}` crosses tabs, over a same-origin `BroadcastChannel`. The verifier and tokens never leave the editor tab, and only the tab whose pending `state` matches redeems. The callback never redeems an `r.`-prefixed code.
  - A same-origin script could read the channel, but a same-origin XSS already has the refresh token (accepted risk above), and the code is useless without the verifier.
  - The new-tab link uses `rel="noopener"`.
  - Residual: when the editor tab was closed, the code goes unused and expires after 10 min. The callback then offers a fresh sign-in in its own tab.
  - BroadcastChannel is supported by all current evergreen browsers. No fallback is designed for older ones.
  - **User switch during re-auth.** "Use another account" in the pop-up could otherwise hand the editor tab another user's tokens, and the old user's unsaved edits would continue under a different identity. D7 step 2a compares `sub` through `/oauth/me` before installing tokens. On a mismatch it revokes the new refresh token, stores nothing and shows "That's a different account" (AC32). Residual: the new user's GoTrue identity session now exists in the browser, so the next S1b offers "Continue as {new email}". The user must pick "Use another account" to return to the original account.
- **Pre-existing: the Deny redirect re-POSTs the consent form (out of scope, follow-up).**
  - `authorize_post` answers Deny, and protocol errors detected on the POST, with `redirect_error` → `redirect_with` → `Redirect::temporary`, which is a **307**.
  - After a POST, a 307 makes the browser repeat the POST with the same body to the client's `redirect_uri`. So the client receives the consent form fields, including the one-time `csrf` value, `code_challenge` and `state`, as a POST body as well as `error=access_denied&state` in the query.
  - Exposure is low: the CSRF value is single-use per consent page, bound to an HttpOnly cookie scoped to `/oauth`, and useless to the client. The other fields are the client's own request values. But it is unexpected protocol behavior.
  - Fixing it means answering 303 See Other (or an HTML hand-off page like S4) for POST-originated redirects. That changes the protocol response, which R16 freezes for UX P1-P2, so it is recorded as a **follow-up intent**, not done here.
  - UX P1's S4 page already removes the re-POST on the Allow path, because Allow no longer redirects with 307. The GET-path redirects and the `cms-admin` 307 to the callback are GETs and are unaffected.
- **Test-only store surface.**
  - `domain_auth::testing` (feature `test-support`) re-exports store functions for tests.
  - The workspace has no `resolver` key, so under resolver 1 the dev-dependency feature is also compiled into production builds. It exposes no route or runtime behavior.
  - Misuse from production code is caught by AC6b's grep.
- **Role-cache window.** A role removal or ban can take up to 30 s to apply on the admin API (decided §6.6-7). Denials are not cached.
- **Multi-tab ceiling.** Tokens live per tab (`sessionStorage`), so:
  - each new tab needs one "Continue as" click, because nothing auto-submits;
  - signing out in one tab ends the GoTrue session but not the other tabs' CMS token families. Those end at their next refresh only if revoked, otherwise after ≤ 8 h.

  This is noted for review and not a source requirement.
- **CORS misconfiguration (R26).** The allowed origin is derived from `OAUTH_LOGIN_URL`. It is never `*`, has no credentials, and is limited to two endpoints. Same-origin deployments get no header (AC27).
- **Data and migration.** M1 is additive and idempotent, with nullable columns and a defaulted boolean. Older rows show "—" for connected-on. Rows without `client_id` (pre-binding) are not listed. `down` reverts the change. No data is rewritten.
- **Compatibility.**
  - `CMS_API_RESOURCE_URL` is optional with a default.
  - `ADMIN_AUTH_MODE` defaults to `both`, so unit 6 changes nothing for existing JWT callers.
  - Unit 7 needs unit 6 deployed first, otherwise admin calls get 401.
  - Unit 8 needs unit 7 live. An old cached SPA still sending GoTrue JWTs gets 401 and must reload.
  - The STR units keep every externally used `domain_auth` path, per the D2 table and AC2. The one exception is `factory::auth_layer_from_env`, whose only caller is updated in the same PR.
  - `domain_posts` GraphQL tests keep using `SupabaseAuthLayer` (Q2 prune decision).
- **Display-name spoofing.** `client_name` is attacker-chosen and appears on the login URL. It is labelled "not verified", rendered as text and truncated (decided UX §4-1).
- **Regulated.** No item is regulated. No new personal-data category is stored. Email is already in the GoTrue JWT and the Admin API, and is displayed only to its owner.

Design calls made here, for the reviewer's attention (non-blocking):
1. The `verify_access_token` facade takes `key` and `scope` in addition to STR's 3 arguments.
2. Admin tokens use scope `cms:api`, and the server binds resource and scope for first-party clients, so the SPA sends neither.
3. `CMS_API_RESOURCE_URL` defaults to `OAUTH_ISSUER`.
4. `ADMIN_AUTH_MODE` takes `both` (default) or `oauth`, with no third mode.
5. The new `GET /oauth/me` gives the SPA identity and live roles.
6. Q2: `auth_layer_from_env` is deleted and the `SupabaseAuthLayer` type is kept.
7. When S8's pop-up is blocked, the fallback is a user-initiated "Open sign-in in a new tab" link. The new tab hands `{code, state}` back over a same-origin `BroadcastChannel`, and the editor tab redeems the code. The callback never redeems a re-auth (`r.`-prefixed) code. No same-tab sign-in path exists (§6.6-8).
8. `granted_at` is carried across refresh rotation, instead of adding a grants table.
9. A layer 403 maps to S8 "Your access changed".
10. A test-only `domain_auth::testing` module behind cargo feature `test-support` replaces direct `oauth::store` use in tests.
11. Server-rendered OAuth pages get a CSP with `frame-ancestors 'none'` and `X-Frame-Options: DENY` in UX P1.
12. The JWT-shape check `looks_like_jwt` lives in `domain_auth` and is called by `domain_mcp`.
13. A re-auth that returns a different `sub` is refused: the new tokens are revoked and the user is asked to sign in as the original account or sign out explicitly. Continuing silently was not allowed. Treating it as an automatic sign-out of the old session was rejected, because that would discard unsaved edits without the user choosing (§6.6-8).
14. `current_roles_if_writer` returns `Result<Vec<String>, RoleDenied>` instead of STR's `Option`, so the MCP 401/403 distinction is kept.

## Skills applied

- `ui-ux-design` (project skill, `.claude/skills/ui-ux-design`):
  - affected screens and states identified;
  - supplementary mockup `mockups/design-preview.html` created;
  - screens mapped below.
- `ponytail` (session mode): one migration and no new tables; a startup upsert instead of a seed migration; no traits; one `RoleCache` map with a documented ceiling; the existing `login_origin` reused as web origin; no new web libraries.
- No brand, security, compliance or architecture organization skills are available in this repo. Instead, `docs/architecture/software-architecture.md` (domain layout, ownership rule) and `.dtech-aidlc/lessons.md` (2026-12-04: same-origin and proxy assumptions, which inform R26's conditional CORS) were applied as constraints.

## Screen designs

**Mockups.**
- **Primary (illustrative):** [`../../../docs/plans/auth-mcp-ux-mockups.html`](../../../docs/plans/auth-mcp-ux-mockups.html), static wireframes S1a-S8 from the source plan.
- **Supplementary (illustrative):** [`mockups/design-preview.html`](mockups/design-preview.html). It is self-contained, uses sample data, calls no services, and has keyboard tabs and a focus-visible style. Its state buttons only toggle visibility. It covers what the primary mockup leaves open or what the 2026-12-15 decisions changed:
  - the admin login variant;
  - S7 states;
  - the S8 re-authorization states (Q1): pop-up, pop-up blocked with a new-tab link, and the new tab's "return to your tab" page;
  - S6 Connected-apps states with the Remove/confirm decision (Q6).
- Both mockups are wireframes, not final visuals. Production styling follows the admin's daisyUI classes in `apps/web` and hand-written CSS in `domain_auth` (UX §4-4).

| Screen | Interaction and states | Requirements | System paths | Mockup |
|---|---|---|---|---|
| S1a MCP sign-in | App card with name + "not verified" (text, ≤ 100 chars), stepper, "Sign in and continue" | R10 | `apps/web/src/app/admin/login/page.tsx`; `domain_auth/src/api/oauth/authorize.rs` (`login_redirect`) | primary S1a |
| S1b MCP sign-in | "Continue as {email}" primary, "Use another account" reveals form and signs GoTrue out, no auto-submit; `switch=1` from "Not you?" | R11 | same | primary S1b |
| S1a/S1b admin variant | Shown when `from` has `client_id=cms-admin`: "Sign in to My CMS", stepper "Sign in · Verify access · Open admin", no app card | R20, R23 | `login/page.tsx` | supplementary tab 1 (wording proposed; **no source evidence**, the source shows only the MCP variant) |
| S2 handoff | Spinner, form disabled, "Stuck here? Try again"; refusal → S5 | R12, R15 | `login/page.tsx`, `apps/web/src/auth/oauth-handoff.ts`, `domain_auth/src/api/oauth/session.rs` | primary S2; supplementary tab 1 |
| S3 consent | Name + badge, host, "Signed in as · Not you?", plain scopes, mutations row conditional, Allow/Deny, Technical details | R13 | `domain_auth/src/api/oauth/consent_page.rs`, `authorize.rs` | primary S3 |
| S4 access granted | 1 s meta refresh + "Return to app now"; third-party Allow only | R14 | `consent_page.rs` (`granted_html`), `api/oauth/authorize.rs` | primary S4 |
| S5 errors | Six template variants, one action, reference line, never a link to `redirect_uri` | R15 | `consent_page.rs` (`error_page`), `authorize.rs`, `session.rs` | primary S5 |
| S6 manage access | Connect (Copy, 3 steps, Technical details incl. former Upgrade note); Connected apps (Revoke/Remove with confirm dialog; loading/empty/error); Fallback credentials collapsed with badges | R17, R18, R19 | `apps/web/src/app/admin/mcp/page.tsx`, new `use-oauth-grants.ts`, `use-mcp-credentials.ts`; `domain_auth/src/api/oauth/grants.rs` | primary S6; supplementary tab 5 |
| S7 callback | "Signing you in…"; "Sign-in link expired" + Start again; "Can't reach the server" + Retry; re-auth hand-off mode for `r.` states (never redeems: broadcasts `{code,state}`, then "You're signed in again, return to your tab" or pop-up closes; 5 s timeout → "We couldn't find the tab…" + "Open the admin here") | R23, R24 | new `apps/web/src/app/admin/auth/callback/page.tsx`, new `apps/web/src/auth/admin-oauth.ts`, `App.tsx` | primary S7; supplementary tab 2 |
| S8 session expired | Modal over the page (focus trapped, no Esc); "Sign in again" → pop-up → "Finish signing in in the other window or tab" → closes with edits intact; "Pop-up was blocked" → "Try again" / "Open sign-in in a new tab" (link, `target=_blank rel=noopener`). The editor tab redeems the code from the `BroadcastChannel` and never navigates; there is no same-tab option (§6.6-8). A different account → "That's a different account" (Sign in again / Sign out), with the new tokens revoked | R24 | new `apps/web/src/auth/SessionModal.tsx`, `AuthContext.tsx`, `admin-oauth.ts` | supplementary tab 3 (supersedes the primary S8's "restarts the §6.2 flow" wording, per Q1) |
| S8 access changed / Signed out | 403 → "Your access changed" (Go to dashboard / Sign out); after sign-out → "Signed out" card on `/admin/login?signed_out=1` | R24, R25 | `SessionModal.tsx`, `login/page.tsx`, `admin-oauth.ts` | primary S8 mini; supplementary tab 4 |

**Evidence limits.**
- There is no evidence for the admin-variant wording, the pop-up-blocked and new-tab hand-off copy, or the S6 loading, empty and error copy. These are proposals marked as such in the mockup.
- The supplementary mockup was checked structurally only (all referenced IDs exist, no external URLs). It was not rendered in a browser at desktop and mobile widths in this stage, so the reviewer should open it at both widths. The layout collapses the side menu below 600 px and the notes column below 900 px.

**Conflicts.** None. The skill's `mockups/design-preview.html` is a new path under the intent directory, and no existing file was overwritten.
