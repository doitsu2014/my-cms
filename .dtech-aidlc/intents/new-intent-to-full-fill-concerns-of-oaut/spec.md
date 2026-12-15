# Spec: new intent to full fill concerns of oauth, and then make it ready to production, and to be honest i want you take around to review and refactor / clean code

Baseline: branch `feat/mcp-authoring` at `f15a1e7` (product commits `9ef2c5e`, `f6b6129`, `d6101b1`, `f15a1e7` from `improve-oauth-solution`). Concern numbers 1-12 and section C refer to `intent.md`. The previous spec's choices stay as they were: MCP Authorization 2025-06-18, AS in `domain_auth`, GoTrue identity, public DCR only, scope `mcp:read`, legacy `mcp_` fallback kept, mutations off.

## Requirements

Trace column: `P-n` = intent Problem concern n, `P-C` = Problem section C, `O` = Outcome bullet, `S-n` = Signal of success n.

| ID | Requirement | Trace |
| --- | --- | --- |
| R1 | **Concern ledger and residual risk.** `docs/features/mcp.md` gets a "Concern ledger" table listing concerns 1-12 with status (`resolved` + evidence link, `open`, or `accepted by <name> on <date>`) and the residual risk for each open or accepted row. The doc states the OAuth server is MCP-only (website and admin app do not use it). | P-1, P-7, O-1, S-1 |
| R2 | **Browser sign-in handoff.** A user who starts logged out at `GET /oauth/authorize` reaches the consent page after signing in on `/admin/login`, with no manual headers or cookies. Mechanism: new `POST /oauth/session` on the AS sets a short-lived HttpOnly cookie `oauth_session` scoped to `Path=/oauth`; the web login page submits to it when `from` is an `/oauth/authorize?` path. The cookie content (GoTrue access JWT vs opaque server-side session id) is decision D1 below, **ASSUMED DEFAULT — pending human / security-review confirmation before Build**. | P-8, O-2, S-3 |
| R3 | **Host/TLS ingress policy on OAuth and MCP routes.** `/oauth/*`, `/.well-known/oauth-authorization-server`, `/.well-known/oauth-protected-resource/mcp` and `/mcp` apply the same Host and `X-Forwarded-Proto` rules as the backup routes: loopback bind accepts only loopback Host names on the configured port; proxied (non-loopback) bind accepts only the issuer / resource authorities and requires exactly one `X-Forwarded-Proto: https`. Covered by an automated test. | P-3, S-5, lessons 2026-12-04 |
| R4 | **Mutations gate proven strictly.** The gateway process test asserts the exact gate message and no longer accepts the generic `config validation failed` alone. A control run with the same environment minus `MCP_MUTATIONS_ENABLED` reaches the listening state, proving the environment is otherwise complete. `MCP_MUTATIONS_ENABLED=true` keeps failing startup. | P-4, P-1, S-4, S-7 |
| R5 | **No silent loopback defaults; config read once.** `MCP_RESOURCE_URL` becomes required by `domain_auth` and `domain_mcp`. The `http://127.0.0.1:8989` fallbacks are removed. When the bind is non-loopback, `OAUTH_ISSUER` and `MCP_RESOURCE_URL` must be `https`. OAuth / MCP configuration (issuer, resource URL, login URL, cookie and proxy flags, rate limit, OAuth key, legacy HMAC key, and the GoTrue JWT validation settings `SUPABASE_URL`, `SUPABASE_JWT_SECRET`, `AUTHORIZATION_AUDIENCE`) is parsed once per router build into a config struct. Request-path code reads no environment variable, with exactly two named exceptions kept on purpose: (1) `CurrentRoleLookup::from_env()` in `domain_auth/src/current_roles.rs`, which reads `SUPABASE_INTERNAL_URL` / `SUPABASE_URL` / `SUPABASE_SERVICE_ROLE_KEY` per call (one definition, used by authorize, refresh and MCP); (2) `mutations_allowed()` in `domain_mcp/src/auth.rs`, which reads `MCP_MUTATIONS_ENABLED` and always yields `false`. | P-11, P-C (scattered config), S-9 |
| R6 | **Deployable configuration.** Every variable in `required_env()` of `DomainAuthService` and `DomainMcpService` appears in `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`, the `my-cms-api` service environment in `deployments/docker-swarm/apps/docker-compose.yaml`, and the Helm chart `deployments/k8s/charts/my-cms-api` (configmap or secret). An automated test enforces this. Traefik routes `/oauth`, `/.well-known/oauth-*` and `/mcp` to the API and `/admin` to the web app explicitly. | P-9, O-4, S-8 |
| R7 | **Breaking change announced.** `CHANGELOG.md` `[Unreleased]` has entries for: MCP `initialize` requires a Bearer token (what clients must do), the new required env vars, the new `oauth_session` handoff, the restore behaviour from R8, and the other behaviour changes listed in Design "Behaviour changes". | P-5, O-4, S-10 |
| R8 | **Restore invalidates OAuth tokens.** After a successful restore, every OAuth authorization code, access token and refresh token in the restored database is marked used or revoked, in the same restore transaction. Legacy `mcp_credentials` rows are not touched (decision D2 below). Documented in `docs/features/backup-restore.md` and `docs/features/mcp.md`, including that OAuth tables are captured only when the instance's `app_schemas` contains the schema where `domain_auth` migrations created them (`public` by default). A test proves that a token revoked after the backup point is still refused after restore. | P-6, O-4, S-11 |
| R9 | **Rate limiter hardening.** The limiter is a struct owned by the router (no process-global static), keys on the trusted client address (rightmost `X-Forwarded-For` entry only when the bind is proxied; otherwise the TCP peer address), evicts idle keys and caps the key count. Topology limits (per instance) are documented. | P-10 |
| R10 | **Token store hygiene and binding.** (a) Expired and used/revoked rows older than a grace period are purged periodically. (b) Authorization code and refresh token consumption is atomic (single SQL `UPDATE ... RETURNING`), so a concurrent replay cannot succeed twice. (c) Access and refresh tokens store `client_id`; the refresh grant requires the same `client_id`. (d) The refresh grant re-checks current writer/administrator role. (e) Revoking a refresh token also revokes its linked access token. (f) The consent CSRF cookie and `oauth_session` cookie carry `Secure` when the issuer is `https`. | P-12, P-1 (review items: replay, revocation, role lookup) |
| R11 | **Authorization endpoint safety (found in this review).** (a) No redirect to a `redirect_uri` until `client_id` exists and the URI exactly matches a registered one; otherwise HTTP 400 page. (b) Error and code redirects are built with a URL API that preserves an existing query string and percent-encodes values. (c) DCR rejects redirect URIs that are not absolute, carry a fragment, use `javascript:`/`data:`/`file:`/`vbscript:`, or use `http` with a non-loopback host; caps count (10), length (2048) and `client_name` (100 chars). (d) Consent page shows the redirect host and labels the client name as self-declared. (e) `POST /oauth/authorize` with an `Origin` header different from the issuer origin is refused 403. (f) An unauthenticated consent POST redirects to login with the reconstructed authorize query, not an empty one. | P-1 (review: CSRF, redirect), O-1 |
| R12 | **Live verification runbook and run log.** `docs/features/mcp.md` gets a runbook for a live run against a long-running gateway with real GoTrue behind a TLS proxy, and a run-log template. The Test stage records the run at `.dtech-aidlc/intents/new-intent-to-full-fill-concerns-of-oaut/live-run.md`: environment, MCP client, discovery, registration, browser login from logged out, consent, token exchange, MCP read 200, refresh, revoke then 401, and refusal for a non-writer user. | P-2, P-3, O-2, S-2, S-3 |
| R13 | **Security review evidence pack, no pass claimed.** New `docs/features/mcp-security-review.md` lists scope, threat items, the code locations and tests for each, and a sign-off block (reviewer, date, findings, decision). The "Security review (not passed)" heading stays until a named human fills the sign-off. No agent writes a pass. If unsigned at Deploy, the release decision is recorded as blocked. | P-1, O-3, S-6 |
| R14 | **Behaviour-preserving refactor of the OAuth / MCP code** (items RF1-RF14 in Design). All 19 previously named intent tests exist under the same names and pass with no assertion weakened. 0 build warnings from `domain_auth` and `domain_mcp`. No non-test function over 60 lines in `domain_auth/src/oauth/` and `domain_mcp/src/`. Role lookup helper, MCP resource URL helper and writer/administrator role names defined once across the two crates. | P-C, O-5, S-12, S-13 |
| R15 | **Web admin MCP page clean-up.** `apps/web/src/app/admin/mcp/page.tsx` shows the concrete MCP server URL with a copy control, reports revoke and list failures (today the revoke result is ignored and network errors are unhandled), and shows the `initialize` upgrade note. Data logic moves into a hook. | P-C, O-5, P-5 |
| R16 | **Lint and CI not waived.** `pnpm lint` and `pnpm test` in `apps/web`, the Rust workspace tests, and `.github/workflows/ci-my-cms.yml` pass; any failure is recorded separately in the test report, never waived. | S-14, lessons 2026-12-04 |

### Assumptions and open decisions

The nine open questions in `intent.md` have no human answer. Each has a conservative default below. **Every row is ASSUMED DEFAULT — pending human confirmation.** The design gate reviewer should confirm or override each row; an override may change requirements.

| # | Open question | Default used by this spec | Status |
| --- | --- | --- | --- |
| Q1 | Meaning of "ready to production" | Finish line for this intent = PR open, CI green, release decision recorded in `review.md`. No production deploy, image release or sign-off is performed by this work. Primary target = docker-swarm (single API replica, as today). The k8s chart gets configuration parity only and is not verified live. | **ASSUMED DEFAULT — pending human confirmation** |
| Q2 | Who signs the security review; mandatory? | Human review is mandatory before release. Reviewer is not named, so R13 only prepares the evidence pack. The review is **not** claimed as passed. Without a signature the release decision is "blocked". | **ASSUMED DEFAULT — pending human confirmation** (cannot be completed by agents; see Risks) |
| Q3 | Website use of this OAuth server | Out of scope. The OAuth server stays MCP-only (resource fixed to `MCP_RESOURCE_URL`, scope `mcp:read`). Documented in R1. | **ASSUMED DEFAULT — pending human confirmation** |
| Q4 | Transition for `initialize` break; which clients | No transition period: `initialize` keeps requiring Bearer (safer). Announced via CHANGELOG (R7) and the admin MCP page (R15). Client proven in the live run: MCP Inspector (official reference client); a second client (for example Claude Code) is optional. | **ASSUMED DEFAULT — pending human confirmation** |
| Q5 | Backup / restore of OAuth tables | Capture is unchanged: OAuth tables are in the backup when the instance's `app_schemas` includes their schema (`public` by default; otherwise they are simply absent). Restore invalidates all OAuth codes and tokens (R8), forcing MCP clients to re-authorize. Registered clients (`oauth_clients`) are restored. Legacy `mcp_credentials` are out of this default (see D2). | **ASSUMED DEFAULT — pending human confirmation** |
| Q6 | Rate-limit topology | Single gateway instance behind one trusted proxy (Traefik). Limits are per instance; not shared across replicas. The k8s chart's HPA makes limits per pod; documented as residual risk, no distributed limiter built. | **ASSUMED DEFAULT — pending human confirmation** |
| Q7 | Refactor reach and size bar | Pure clean-up (RF items) stays inside files the four commits touched (`git diff --stat 7947cda f15a1e7`), plus the files outside them listed in Design "Files outside the four commits", each of which is changed only because a named concern or requirement needs it. `gateway/src/main.rs` is not split. The 60-line bar from S-13 is accepted. | **ASSUMED DEFAULT — pending human confirmation** |
| Q8 | Parent to `improve-oauth-solution`; close it? | This spec does not change any `state.json`. Recommendation only: parent to `improve-oauth-solution` and close that intent once this one reaches Deploy, because this intent ships the same commits. | **ASSUMED DEFAULT — pending human confirmation** |
| Q9 | Condition for ever enabling mutations | Separate future intent. This intent keeps `mutation_policy` fail-closed even if the security review passes; R4 test stays. | **ASSUMED DEFAULT — pending human confirmation** |

Two design decisions this review surfaced are not among the nine questions but also need a human:

| # | Decision | Default used by this spec | Alternative | Status |
| --- | --- | --- | --- | --- |
| D1 | What the `oauth_session` cookie (R2) carries | The GoTrue access JWT the user just obtained, HttpOnly, `Secure` on https, `SameSite=Lax`, `Path=/oauth`, `Max-Age` at most 10 minutes and never past the JWT `exp`, cleared after a code is issued. Smallest change: `session_sub` already validates GoTrue JWTs. | AS-minted opaque session id: `POST /oauth/session` validates the JWT, stores `(HMAC(id), sub, expires_at)` in a new `oauth_sessions` table (new `OAuthSecretPurpose` variant), and the cookie carries only the id. A stolen cookie then grants only `/oauth/authorize` for 10 minutes, not full CMS API access. Cost: one table, one migration, purge coverage, about 80 more lines. | **ASSUMED DEFAULT — pending human / security-review confirmation before Build.** If the reviewer picks the alternative, R2 Design rows, AC2.1 and AC2.3 change accordingly. |
| D2 | Whether restore also revokes legacy `mcp_credentials` | No. R8 covers OAuth tables only, as concern 6 asks. Fallback `mcp_` credentials revoked after the backup point can come back on restore; recorded as residual risk. | Extend `RESTORE_CREDENTIAL_INVALIDATION` with `UPDATE mcp_credentials SET revoked_at = NOW() WHERE revoked_at IS NULL`, forcing all fallback users to re-issue. | **ASSUMED DEFAULT — pending human confirmation** |

## Design

### Overview of changes by module

| Area | File(s) | Change | Req |
| --- | --- | --- | --- |
| AS config | `apps/api/domain_auth/src/oauth/config.rs` (new) | `OAuthConfig { issuer, issuer_origin, resource_url, resource_metadata_url, login_url, secure_cookies, trust_forwarded_for, rate_limit_per_minute, key: Arc<OAuthSecretKey>, gotrue: SupabaseAuthConfig }` with `OAuthConfig::from_env() -> Result<Self, OAuthConfigError>`. `gotrue` is the existing `crate::SupabaseAuthConfig` built from `SUPABASE_URL`, `SUPABASE_JWT_SECRET`, `AUTHORIZATION_AUDIENCE` (default `authenticated`, as today), `required_roles: vec![]`; it replaces the per-request reads at `authorize.rs:92-94`. This is the only file in the OAuth module that reads env. `login_url` = `OAUTH_LOGIN_URL` or `/admin/login`. `trust_forwarded_for` = bind host (`HOST`, default `127.0.0.1`) is not loopback. `secure_cookies` = issuer scheme is `https`. Validates the https rule from R5. Role lookup is deliberately not in this struct (R5 exception 1). | R5, R9, R10f |
| AS errors | `apps/api/domain_auth/src/oauth/error.rs` (new) | `OAuthError` enum (`InvalidRequest`, `InvalidClient`, `InvalidGrant`, `InvalidTarget`, `InvalidScope`, `UnsupportedGrantType`, `UnsupportedResponseType`, `AccessDenied`, `TooManyRequests`, `ServerError(&'static str)`) implementing `IntoResponse` as `{"error": code}` with the current status codes. `ServerError` logs `tracing::error!(context, ...)` without secrets. Replaces the repeated `(StatusCode, Json(json!({"error":..})))` tuples in `token.rs`, `register.rs`, `revoke.rs`. | R14 |
| Session handoff | `apps/api/domain_auth/src/oauth/session.rs` (new) | `cookie_value(headers, name)` (one cookie parser, replaces the two inline parsers in `authorize.rs:84-90` and `232-236`); `session_sub(cfg, headers)` validates with `cfg.gotrue` (no env read): Authorization header first (kept for non-browser use and existing tests), then the `oauth_session` cookie; `sb-access-token` / `access_token` names dropped. `POST /oauth/session` handler `create_session` (form: `access_token`, `return_to`). Rules: rate-limited key `session`; `Origin` header required and equal to the origin of `login_url` (or issuer origin when `login_url` is relative); `return_to` must start with `/oauth/authorize?`; token validated with `validate_supabase_token(token, &cfg.gotrue)`; per D1 default, cookie `oauth_session=<jwt>; Path=/oauth; HttpOnly; SameSite=Lax; Max-Age=min(600, jwt exp - now)` plus `Secure` when `secure_cookies`; 303 to `return_to`. Cookie cleared (`Max-Age=0`) after an authorization code is issued. If D1 resolves to the opaque-session alternative, this file also owns the `oauth_sessions` store calls. | R2, R10f |
| Consent page | `apps/api/domain_auth/src/oauth/consent_page.rs` (new) | `consent_html(req, client, csrf)` and `html_escape` (moved from `authorize.rs:138-175`, now also escaping `'`). Shows redirect host and "self-declared" label (R11d). | R11d, R14 |
| Authorize | `apps/api/domain_auth/src/oauth/authorize.rs` | `AuthorizationRequest` (validated struct built from `AuthorizeQuery` or `ConsentForm`). Shared `async fn preflight(ctx, cfg, headers, req) -> Result<Preflight { client, sub }, Response>` runs: client lookup, exact redirect match (400 page on failure, never a redirect), protocol validation (errors redirected only after redirect match), session (login redirect), role check. `authorize_get` and `authorize_post` call it; `authorize_post` adds Origin check (R11e), CSRF check (single constant-time compare of cookie vs form; the redundant double-hash compare at `authorize.rs:240-246` is removed) and code issue. `pct` replaced by `url::form_urlencoded`; `redirect_with(uri, params)` uses `reqwest::Url` `query_pairs_mut`. `login_redirect(cfg, query)` drops the unused `headers` parameter. Lookup failures log `tracing::warn!` with a reason code. | R2, R11, R14 |
| Token | `apps/api/domain_auth/src/oauth/token.rs` | `issue_pair` (61 lines) split into `mint_pair()` (two secrets), `persist_pair()` (store calls) and `token_response()`. `issue_from_code` and `rotate_refresh` return `Result<Json<Value>, OAuthError>`. `rotate_refresh` requires `client_id` equal to stored value and re-checks role via `CurrentRoleLookup::from_env()`. | R10c, R10d, R14 |
| Register | `apps/api/domain_auth/src/oauth/register.rs` | `validate_redirect_uri(&str) -> Result<(), OAuthError>` and metadata caps per R11c. | R11c |
| Revoke | `apps/api/domain_auth/src/oauth/revoke.rs` | Uses `OAuthConfig.key`; store failure logged (today discarded with `let _`). Response stays 200 per RFC 7009. | R10e, R14 |
| Metadata | `apps/api/domain_auth/src/oauth/metadata.rs` | Read from `OAuthConfig` (Extension) instead of env. | R5 |
| Rate limit | `apps/api/domain_auth/src/oauth/rate_limit.rs` | `RateLimiter { limit, window, max_keys, buckets: Mutex<HashMap<String, VecDeque<Instant>>> }`; `check(route, client)`; removes empty buckets; when `max_keys` (10 000) is reached, sweeps idle keys, then refuses (fail closed). `client_key(cfg, headers, peer)`: rightmost XFF entry when `trust_forwarded_for`, else `ConnectInfo<SocketAddr>` peer, else `"unknown"`. Owned via `Arc` in the router Extension; the `static BUCKETS` is removed. | R9 |
| Store | `apps/api/domain_auth/src/oauth/store.rs` | `consume_code` / `consume_refresh` become one `UPDATE ... SET used_at/revoked_at = NOW() WHERE hash = $1 AND used_at/revoked_at IS NULL AND expires_at > NOW() RETURNING ...`. `insert_access` / `insert_refresh` take `client_id`. `revoke_presented` also revokes the access row linked by `access_hash` when a refresh token is revoked. New `purge_expired(conn, grace)` deletes codes, access and refresh rows whose `expires_at < NOW() - grace` (grace 24 h). New `invalidate_all(conn)` used by R8. `insert_code` takes a `NewCode` struct instead of 9 parameters. | R8, R10, R14 |
| Migrations | `apps/api/domain_auth/src/oauth/migrations.rs` | New migration: `ALTER TABLE oauth_access_tokens ADD COLUMN IF NOT EXISTS client_id TEXT`, same on `oauth_refresh_tokens`; index on `expires_at` for the three token tables. Rows without `client_id` fail refresh (forces re-auth; acceptable because the feature is unreleased). | R10 |
| Purge task | `apps/api/domain_auth/src/service.rs` | `startup_health` spawns an hourly `tokio` interval calling `store::purge_expired` (logs counts, never fails startup). `required_env` adds `MCP_RESOURCE_URL`; `validate_config` calls `OAuthConfig::from_env()`. | R5, R10a |
| Routes | `apps/api/domain_auth/src/oauth/mod.rs` | `registrations` builds `OAuthConfig` and `RateLimiter` once and attaches them with `Extension`. If config fails here (cannot happen after gateway `validate_config`), routes answer 503 `server_error` and an error is logged. Adds `POST /oauth/session`. `mcp_resource_url()` and `oauth_issuer()` are deleted. Module carries `#![deny(clippy::too_many_lines)]`. | R2, R5, R14 |
| Roles | `apps/api/domain_auth/src/current_roles.rs` | `pub const WRITER_ROLE`, `pub const ADMIN_ROLE`, `pub fn has_writer_or_admin(&[String]) -> bool`, `CurrentRoleLookup::from_env() -> Option<Self>` (moved from `authorize.rs:107` `lookup()` and `domain_mcp/src/auth.rs:19` `lookup_from_env()`). Manual `Debug` that redacts `service_key` (fixes missing-Debug warning at line 15). | R14 |
| MCP config | `apps/api/domain_mcp/src/config.rs` (new) | `McpConfig { oauth: Arc<OAuthConfig>, hmac_key: Vec<u8> }` built once in `routes::registrations`, attached with `Extension`. `resource_metadata_url` comes from `OAuthConfig`; `protocol.rs:22` `resource_metadata_url()` and `auth.rs:27` `mcp_audience()` are deleted. | R5, R14 |
| MCP auth | `apps/api/domain_mcp/src/auth.rs` | Keeps `actor_from_lookup`, `mutation_policy`, and `mutations_allowed` (simplified to one expression, still always `false`; its single `MCP_MUTATIONS_ENABLED` read is R5 exception 2). `has_writer_or_admin`, `lookup_from_env`, `mcp_audience` are removed; callers use `domain_auth::current_roles::{has_writer_or_admin, CurrentRoleLookup::from_env}` and `McpConfig`. | R5, R14 |
| MCP lib | `apps/api/domain_mcp/src/lib.rs` | `WRITER` / `ADMIN` become `pub use domain_auth::current_roles::{WRITER_ROLE as WRITER, ADMIN_ROLE as ADMIN};` so the crate's public names stay. `#![deny(clippy::too_many_lines)]`. | R14 |
| MCP protocol | `apps/api/domain_mcp/src/protocol.rs` | `mcp_post` (102 lines) split into `parse_rpc(body) -> Result<RpcRequest, Response>`, `authenticate(cfg, ctx, headers, id) -> Result<String, Response>`, `authorize_actor(subject, id) -> Result<AuthenticatedActor, Response>`, and `dispatch(...)` with `initialize_result`, `tools_list_result`, `tools_call_result`. `authorize_actor` uses `CurrentRoleLookup::from_env()` (R5 exception 1) and an explicit `has_writer_or_admin` check after lookup (defence in depth; `CurrentRoleLookup` already filters). `mutations_allowed()` (R5 exception 2) is called once per `tools/call`. Behaviour, status codes and messages unchanged. | R14 |
| MCP bearer | `apps/api/domain_mcp/src/oauth_bearer.rs` | `verify_bearer(conn, cfg, token)` takes keys and audience from `McpConfig` instead of env. | R5, R14 |
| MCP routes | `apps/api/domain_mcp/src/routes.rs` | `registrations` builds `McpConfig` once and attaches it with `Extension` to both the public `/mcp` router and the protected `/mcp/credentials` router. `issue_credential` (today `mcp_audience()` at line 75) takes the audience from `McpConfig.oauth.resource_url` and the HMAC key from `McpConfig.hmac_key` (no `hmac_key_from_env()` per request). `issue_allowed` (lines 132-141) uses `domain_auth::current_roles::{CurrentRoleLookup::from_env, has_writer_or_admin}` instead of the deleted `lookup_from_env` / local `has_writer_or_admin` (import at line 14). Remove unused `get` import (line 5), the dead `_lookup_type_check` (lines 143-146) and `let _ = ctx;`. `#[derive(Debug)]` on `IssuedBody`, `ListedBody`. Status codes and bodies unchanged. | R5, R14 |
| MCP credentials | `apps/api/domain_mcp/src/credentials.rs` | Manual `Debug` for `IssuedCredential` that redacts `plaintext` (fixes warning at line 13). | R14 |
| MCP service | `apps/api/domain_mcp/src/service.rs` | `required_env` adds `MCP_RESOURCE_URL`; `validate_config` uses `OAuthConfig::from_env()`. | R5 |
| Ingress policy | `apps/api/domain_backup/src/domain/policy.rs` | Visibility only: `forwarded_https`, `allowlisted_host_allowed`, `loopback_host_allowed` become `pub`. No logic change. | R3 |
| Gateway | `apps/api/gateway/src/oauth_ingress.rs` (new) + `apps/api/gateway/src/main.rs` | `oauth_ingress_guard` middleware applied in `compose_routers_with_limits` to paths `/oauth/*`, `/.well-known/oauth-authorization-server`, `/.well-known/oauth-protected-resource/mcp`, `/mcp`. Uses the `effective_bind_host` transport decision and the three `domain_backup` policy functions; allowed hosts = authorities of `OAUTH_ISSUER` and `MCP_RESOURCE_URL`. Denials: 403 `{"error":"HOST_NOT_ALLOWED"}` or `{"error":"TLS_REQUIRED"}`. `axum::serve` uses `into_make_service_with_connect_info::<SocketAddr>()` for R9. `main.rs` grows by under 15 lines. | R3, R9 |
| Restore | `apps/api/domain_backup/src/infra/supabase/pg_restore.rs` | In the restore transaction after data load, run an invalidation SQL block (guarded by `to_regclass(...) IS NOT NULL` per table, in the app schema): `UPDATE oauth_authorization_codes SET used_at = NOW() WHERE used_at IS NULL`; `UPDATE oauth_access_tokens / oauth_refresh_tokens SET revoked_at = NOW() WHERE revoked_at IS NULL`. `mcp_credentials` is not touched (D2). The SQL text lives in one `const RESTORE_CREDENTIAL_INVALIDATION` in that file. The block runs whether or not the package contained OAuth tables (they may be absent when `app_schemas` excludes their schema); `to_regclass` makes it a no-op when a table does not exist. | R8 |
| Web login | `apps/web/src/app/admin/login/page.tsx`, `apps/web/src/auth/oauth-handoff.ts` (new), `apps/web/src/config/runtime-config.ts` | `isOAuthAuthorizeReturn(from)` (true only for a relative path starting `/oauth/authorize?`); `submitOAuthHandoff(base, accessToken, from)` creates and submits a hidden POST form to `${base}/oauth/session`. `base` = `PUBLIC_OAUTH_ISSUER_URL` or `restApiUrl` or same origin. After successful sign-in, OAuth returns use the handoff instead of `navigate(from)`; a signed-in visitor sees a "Continue to authorization" button (no auto-submit loop). | R2 |
| Web MCP page | `apps/web/src/app/admin/mcp/page.tsx`, `apps/web/src/app/admin/mcp/use-mcp-credentials.ts` (new) | Hook owns `load`, `issue`, `revoke` with error state for non-OK and thrown fetches. Page shows MCP server URL `getApiUrl('/mcp')` with copy button and the `initialize` upgrade note. | R15 |
| Tests | see Acceptance criteria | `domain_auth/tests/oauth_http.rs`: shared helpers moved to `domain_auth/tests/common/mod.rs` (`capture_logs()`, `authorize_and_consent()`, `exchange_code()`, `refresh()`); `code_exchange_refresh_rotate_and_logs_omit_secrets` keeps its name and every assertion, body under 80 lines. New tests listed in AC. | R14 |
| Deploy files | `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`, `deployments/docker-swarm/apps/docker-compose.yaml`, `deployments/k8s/charts/my-cms-api/values.yaml`, `templates/configmap-env.yaml`, `templates/secret.yaml` | Add `OAUTH_ISSUER`, `OAUTH_SECRET_KEY` (secret), `MCP_CREDENTIAL_HMAC_KEY` (secret), `MCP_RESOURCE_URL`, optional `OAUTH_LOGIN_URL`, `OAUTH_RATE_LIMIT_PER_MINUTE`; web `PUBLIC_OAUTH_ISSUER_URL`. Traefik: router `api-oauth` with rule ``Host(`${CMS_HOST}`) && (PathPrefix(`/oauth`) || PathPrefix(`/.well-known/oauth-`) || Path(`/mcp`))`` and higher priority than `admin`; TLS entrypoint documented as required (R3 will otherwise answer `TLS_REQUIRED`). | R6 |
| Docs | `docs/features/mcp.md`, `docs/features/mcp-security-review.md` (new), `docs/features/backup-restore.md`, `CHANGELOG.md` | R1, R7, R8, R12, R13 content. | R1, R7, R8, R12, R13 |

### Refactor items (behaviour-preserving unless listed under "Behaviour changes")

| ID | Item (current location) | Target |
| --- | --- | --- |
| RF1 | `authorize_get` / `authorize_post` repeat client, redirect, session, role checks (`authorize.rs:177-222`, `224-314`) | Shared `preflight`; each handler under 40 lines |
| RF2 | `lookup()` (`authorize.rs:107`) duplicates `lookup_from_env()` (`domain_mcp/src/auth.rs:19`) | `CurrentRoleLookup::from_env()` only |
| RF3 | Resource URL helper twice (`oauth/mod.rs:23`, `domain_mcp/src/auth.rs:27`) plus metadata URL builder (`protocol.rs:22`) | `OAuthConfig.resource_url` / `resource_metadata_url` only |
| RF4 | Role names re-declared (`authorize.rs:16-17`, `domain_mcp/src/lib.rs:22-23`, `current_roles.rs:9-10`); `has_role` and `has_writer_or_admin` duplicate | `current_roles::{WRITER_ROLE, ADMIN_ROLE, has_writer_or_admin}` only; `domain_mcp` re-exports |
| RF5 | `mcp_post` 102 lines | Split per Design; each under 40 lines |
| RF6 | `issue_pair` 61 lines; `insert_code` 9 parameters | Split; `NewCode` struct |
| RF7 | Test `code_exchange_refresh_rotate_and_logs_omit_secrets` 189 lines | Helpers in `tests/common/mod.rs`; same name and assertions |
| RF8 | `login_redirect` ignores `headers` (`authorize.rs:57-63`); unused `get` import (`routes.rs:5`); dead `_lookup_type_check` (`routes.rs:143-146`) | Removed |
| RF9 | Hand-written `pct` (`authorize.rs:44-55`) | `url::form_urlencoded` / `reqwest::Url`; `html_escape` moved to `consent_page.rs` |
| RF10 | Env reads per request (6 in `authorize.rs`, 5 in `domain_mcp/src/auth.rs`, more in `protocol.rs`, `routes.rs`, `rate_limit.rs`, `metadata.rs`, `oauth_bearer.rs`) | `OAuthConfig` (including `gotrue: SupabaseAuthConfig`) / `McpConfig` snapshot. Remaining request-path env reads are exactly the two R5 exceptions: `CurrentRoleLookup::from_env` (`current_roles.rs`) and `mutations_allowed` (`domain_mcp/src/auth.rs`) |
| RF11 | Silent 403/500 with no log (`authorize.rs:202-213`), `let _ =` on revoke store error (`revoke.rs:31`) | `OAuthError` + `tracing::warn!/error!` with reason code, no secret values |
| RF12 | Build warnings (missing `Debug` at `current_roles.rs:15`, `credentials.rs:13`, others) | 0 warnings, redacting `Debug` for secret-holding types |
| RF13 | Duplicated `revoked/expired` row checks in `store.rs` `lookup_access` / `consume_refresh` / `consume_code` | Expressed in SQL `WHERE` clauses |
| RF14 | Admin MCP page mixes data and view; revoke ignores status | `use-mcp-credentials.ts` hook (R15) |

### Files outside the four commits

`git diff --stat 7947cda f15a1e7` touched 26 files. Every file this design changes or adds outside that set is listed here with the concern or requirement that needs it. New files inside `apps/api/domain_auth/src/oauth/` (`config.rs`, `error.rs`, `session.rs`, `consent_page.rs`) belong to the module those commits added and are not repeated.

| File | Change | Required by |
| --- | --- | --- |
| `apps/api/domain_auth/src/current_roles.rs` | Role consts, `has_writer_or_admin`, `CurrentRoleLookup::from_env`, redacting `Debug` | P-C duplication (role names, role-lookup helper), P-C build warnings; R14 (RF2, RF4, RF12), S-13 |
| `apps/api/domain_mcp/src/auth.rs` | Delete `lookup_from_env`, `mcp_audience`, `has_writer_or_admin` | P-C duplication (`lookup_from_env`, resource URL helper), P-11 loopback default at line 28; R5, R14 (RF2-RF4) |
| `apps/api/domain_mcp/src/routes.rs` | Move to `McpConfig` and `domain_auth::current_roles`; remove dead code | P-C dead code (unused `get`), callers of deleted helpers; R5, R14 (RF8) |
| `apps/api/domain_mcp/src/credentials.rs` | Redacting `Debug` for `IssuedCredential` | P-C build warnings at line 13; R14 (RF12), S-13 |
| `apps/api/domain_mcp/src/config.rs` (new) | `McpConfig` | P-C scattered config, P-11; R5 |
| `apps/api/domain_mcp/clippy.toml`, `apps/api/domain_auth/clippy.toml` (new) | `too-many-lines-threshold = 60` | S-13; AC14.4 |
| `apps/api/domain_auth/tests/common/mod.rs` (new) | Shared test helpers | P-C oversized test; R14 (RF7) |
| `apps/api/domain_backup/src/domain/policy.rs` | Three functions made `pub` (no logic change) | P-3, S-5 Host/TLS test, lessons 2026-12-04; R3 |
| `apps/api/domain_backup/src/infra/supabase/pg_restore.rs` | `RESTORE_CREDENTIAL_INVALIDATION` block | P-6, S-11; R8 |
| `apps/api/gateway/src/main.rs` | Apply ingress guard in `compose_routers_with_limits`; `into_make_service_with_connect_info` | P-3, P-10; R3, R9 |
| `apps/api/gateway/src/oauth_ingress.rs` (new) | Guard middleware | P-3, S-5; R3 |
| `apps/api/gateway/tests/startup_config.rs` (new, if AC5.4 is not placed in the existing test file) | Missing `MCP_RESOURCE_URL` startup test | P-11, S-9; R5 |
| `apps/web/src/app/admin/login/page.tsx` | OAuth handoff after sign-in | P-8, S-3; R2 |
| `apps/web/src/app/admin/login/page.test.tsx` (new or extended) | Handoff tests | P-8; R2 (AC2.5) |
| `apps/web/src/auth/oauth-handoff.ts`, `oauth-handoff.test.ts` (new) | `isOAuthAuthorizeReturn`, `submitOAuthHandoff` | P-8; R2 |
| `apps/web/src/config/runtime-config.ts` | `oauthIssuerUrl` from `PUBLIC_OAUTH_ISSUER_URL` | P-8 (handoff target when AS origin differs from web origin); R2 |
| `apps/web/src/app/admin/mcp/use-mcp-credentials.ts` (new) | Data hook | P-C, P-5 (upgrade note on the page); R15 |
| `apps/api/.env.example` | New env vars | P-9, S-8; R6 |
| `deployments/docker-swarm/apps/.env.example`, `deployments/docker-swarm/apps/docker-compose.yaml` | Env vars; Traefik API router for `/oauth`, `/.well-known/oauth-`, `/mcp` | P-9, S-8; R6 |
| `deployments/k8s/charts/my-cms-api/values.yaml`, `templates/configmap-env.yaml`, `templates/secret.yaml` | Env vars | P-9, S-8; R6 |
| `CHANGELOG.md` | Unreleased entries | P-5, S-10; R7 |
| `docs/features/backup-restore.md` | Restore behaviour and `app_schemas` note | P-6, S-11; R8 |
| `docs/features/mcp-security-review.md` (new) | Evidence pack | P-1, S-6; R13 |

### Behaviour changes (each required by a concern; all go into CHANGELOG)

1. `MCP_RESOURCE_URL` required; https required for issuer and resource when bind is non-loopback (R5).
2. Host/TLS policy on OAuth and MCP routes (R3).
3. `oauth_session` cookie and `POST /oauth/session`; `sb-access-token` / `access_token` cookie names no longer read (R2).
4. Authorization errors never redirect to an unverified `redirect_uri` (R11a); error/code redirects keep existing query (R11b).
5. DCR redirect URI validation and caps (R11c); consent page content (R11d); Origin check on consent POST (R11e).
6. An unauthenticated consent POST redirects to login with the rebuilt `/oauth/authorize?` query instead of an empty one (R11f).
7. Refresh grant requires matching `client_id` and current role; tokens issued before the migration cannot be refreshed (R10c, R10d).
8. Atomic single-use code and refresh consumption (R10b); refresh revoke cascades to its access token (R10e); `Secure` cookies on https (R10f).
9. Rate-limit client key and per-router limiter (R9).
10. Restore revokes all OAuth codes and tokens; MCP clients must reconnect (R8). Fallback `mcp_` credentials are unchanged (D2).

## Diagrams

Use cases:

```mermaid
flowchart LR
  writer([Writer or administrator])
  client([MCP client])
  operator([Operator])
  reviewer([Security reviewer])
  uc1((Connect MCP client via browser sign-in R2))
  uc2((Read CMS content over /mcp))
  uc3((Revoke access R10 R15))
  uc4((Deploy gateway from repo files R6))
  uc5((Restore backup and force re-auth R8))
  uc6((Review evidence pack and sign off R13))
  uc7((Run live verification R12))
  writer --> uc1
  client --> uc1
  client --> uc2
  writer --> uc3
  operator --> uc4
  operator --> uc5
  operator --> uc7
  reviewer --> uc6
```

Browser sign-in handoff and consent (new / changed flow, R2, R3, R11):

```mermaid
sequenceDiagram
  participant C as MCP client
  participant G as gateway oauth_ingress_guard
  participant AS as domain_auth authorize.rs
  participant S as domain_auth session.rs
  participant W as web admin login page.tsx
  participant GT as GoTrue
  participant RL as CurrentRoleLookup

  C->>G: GET /oauth/authorize?client_id&redirect_uri&PKCE&resource&scope
  G->>G: Host allowed? X-Forwarded-Proto https when proxied
  G->>AS: forward
  AS->>AS: preflight: client exists, redirect_uri exact match else 400 page
  AS->>AS: validate request else redirect error to verified redirect_uri
  AS->>S: session_sub(headers) none
  AS-->>C: 307 login_url?from=/oauth/authorize?...
  C->>W: browser opens /admin/login?from=...
  W->>GT: signInWithPassword
  GT-->>W: session access_token
  W->>W: isOAuthAuthorizeReturn(from)
  W->>S: form POST /oauth/session access_token return_to
  S->>S: Origin check, return_to check, validate_supabase_token
  S-->>W: 303 return_to, Set-Cookie oauth_session HttpOnly Secure Path=/oauth
  W->>AS: GET /oauth/authorize (cookie oauth_session)
  AS->>RL: roles(sub)
  RL-->>AS: writer
  AS-->>W: consent_page.rs HTML, Set-Cookie oauth_csrf Secure
  W->>AS: POST /oauth/authorize decision=allow csrf (Origin = issuer)
  AS->>AS: Origin, CSRF, preflight again, store::insert_code(NewCode)
  AS-->>C: 307 redirect_uri?code&state, clear oauth_session
```

Token exchange, refresh with client binding and role re-check, revoke (changed, R10):

```mermaid
sequenceDiagram
  participant C as MCP client
  participant T as domain_auth token.rs
  participant ST as store.rs
  participant RL as CurrentRoleLookup
  participant M as domain_mcp protocol.rs

  C->>T: POST /oauth/token grant=authorization_code code verifier client_id
  T->>ST: consume_code UPDATE..RETURNING (atomic)
  ST-->>T: code row or none
  T->>T: client_id, redirect_uri, resource, S256 checks
  T->>ST: persist_pair(client_id)
  T-->>C: access_token refresh_token
  C->>M: POST /mcp Bearer access
  M->>ST: verify_access_token(resource)
  M->>RL: roles(sub), has_writer_or_admin
  M-->>C: 200 result
  C->>T: POST /oauth/token grant=refresh_token client_id
  T->>ST: consume_refresh UPDATE..RETURNING
  T->>T: stored client_id == client_id
  T->>RL: roles(sub)
  alt role removed
    T-->>C: 400 invalid_grant
  else role present
    T->>ST: persist_pair
    T-->>C: new pair
  end
  C->>T: POST /oauth/revoke token=refresh
  T->>ST: revoke refresh and linked access_hash
  C->>M: POST /mcp Bearer old access
  M-->>C: 401 WWW-Authenticate
```

Restore invalidation (changed, R8):

```mermaid
sequenceDiagram
  participant O as Operator
  participant B as domain_backup pg_restore.rs
  participant DB as App database
  O->>B: restore package
  B->>DB: BEGIN, TRUNCATE listed tables, load data
  B->>DB: RESTORE_CREDENTIAL_INVALIDATION (OAuth codes used, OAuth tokens revoked, guarded by to_regclass)
  B->>DB: COMMIT
  Note over DB: Every OAuth code and token is refused, MCP clients must re-authorize. mcp_credentials untouched (D2)
```

Module structure after refactor (class view, R5, R14):

```mermaid
classDiagram
  class OAuthConfig {
    issuer
    issuer_origin
    resource_url
    resource_metadata_url
    login_url
    secure_cookies
    trust_forwarded_for
    rate_limit_per_minute
    key
    from_env()
  }
  class RateLimiter {
    check(route, client)
  }
  class CurrentRoleLookup {
    from_env()
    roles(sub)
  }
  class McpConfig {
    oauth
    hmac_key
  }
  class OAuthError
  OAuthConfig <.. authorize_rs
  OAuthConfig <.. token_rs
  OAuthConfig <.. session_rs
  OAuthConfig <.. metadata_rs
  RateLimiter <.. authorize_rs
  RateLimiter <.. token_rs
  RateLimiter <.. register_rs
  RateLimiter <.. session_rs
  CurrentRoleLookup <.. authorize_rs
  CurrentRoleLookup <.. token_rs
  CurrentRoleLookup <.. protocol_rs
  McpConfig o-- OAuthConfig
  McpConfig <.. protocol_rs
  McpConfig <.. oauth_bearer_rs
  OAuthError <.. token_rs
  OAuthError <.. register_rs
  OAuthError <.. revoke_rs
```

Data change (ER, R10):

```mermaid
erDiagram
  oauth_clients ||--o{ oauth_authorization_codes : client_id
  oauth_clients ||--o{ oauth_access_tokens : "client_id (new column)"
  oauth_clients ||--o{ oauth_refresh_tokens : "client_id (new column)"
  oauth_access_tokens ||--o| oauth_refresh_tokens : access_hash
  oauth_access_tokens {
    bytea token_hash PK
    text client_id "new, nullable"
    text sub
    text resource
    text scope
    timestamptz expires_at "indexed (new)"
    timestamptz revoked_at
  }
  oauth_refresh_tokens {
    bytea token_hash PK
    bytea access_hash
    text client_id "new, nullable"
    text sub
    timestamptz expires_at "indexed (new)"
    timestamptz revoked_at
  }
```

## Acceptance criteria

Commands run from the repo root unless stated. `CARGO` = `cargo ... --manifest-path apps/api/Cargo.toml`. Test names are the ones the builder must create; renaming them requires updating this spec.

**R1**
- AC1.1 (R1): Given `docs/features/mcp.md`, when read, then it has a "Concern ledger" table with exactly rows 1-12, each with a non-blank status of `resolved` (with a link to a test or run log), `open`, or `accepted by <name> on <date>`, and a residual-risk cell for every row not `resolved`.
- AC1.2 (R1): `docs/features/mcp.md` contains a sentence stating the OAuth server is MCP-only and is not used by the website or admin app.

**R2**
- AC2.1 (R2): `CARGO test -p domain_auth --test oauth_http session_handoff_sets_cookie_and_redirects -- --test-threads=1` passes: POST `/oauth/session` with `Origin` = login origin, a valid GoTrue JWT and `return_to=/oauth/authorize?...` returns 303 to that `return_to`, and `Set-Cookie` contains `oauth_session=`, `HttpOnly`, `Path=/oauth`, `SameSite=Lax`, and `Secure` when `OAUTH_ISSUER` is https.
- AC2.2 (R2): Same test file, `session_handoff_rejects_bad_origin_return_to_and_token` passes: missing or foreign `Origin` → 403; `return_to` of `https://evil.example/` or `/admin` → 400; invalid JWT → 401; no cookie set in each case.
- AC2.3 (R2): `authorize_with_session_cookie_shows_consent` passes: GET `/oauth/authorize` with only `Cookie: oauth_session=<jwt>` (no Authorization header) for a writer returns 200 HTML containing the consent form.
- AC2.4 (R2): `cd apps/web && pnpm test` includes `src/auth/oauth-handoff.test.ts` asserting `isOAuthAuthorizeReturn('/oauth/authorize?x=1')` is true and false for `//evil.example/oauth/authorize?`, `https://evil.example/oauth/authorize?`, `/admin`, and that `submitOAuthHandoff` creates a POST form to `<base>/oauth/session` with `access_token` and `return_to` fields.
- AC2.5 (R2): `apps/web/src/app/admin/login/page.test.tsx` (new or extended) asserts that after a successful mocked sign-in with `from=/oauth/authorize?...` the handoff is submitted and `navigate` is not called, and that a non-OAuth `from` still calls `navigate(from)`.
- AC2.6 (R2, S-3): In the live run log (R12), the step "browser login from logged out reaches consent without manual headers or cookies" is recorded as passed.

**R3**
- AC3.1 (R3): `CARGO test -p gateway oauth_ingress` passes tests that, through `compose_routers_with_limits`, assert: proxied bind + Host `evil.example` on `/oauth/token`, `/.well-known/oauth-authorization-server`, `/.well-known/oauth-protected-resource/mcp` and `/mcp` → 403 `HOST_NOT_ALLOWED`; proxied bind + allowed Host + `X-Forwarded-Proto: http` (or two values) → 403 `TLS_REQUIRED`; proxied bind + allowed Host + single `https` → not 403; loopback bind + Host `127.0.0.1:<port>` → not 403; loopback bind + Host `cms.example` → 403.
- AC3.2 (R3): Each assertion in AC3.1 fails when the guard layer is removed from `compose_routers_with_limits` (checked by reading: assertions are on status 403 and the reason body, not on handler output).
- AC3.3 (R3): `git diff f15a1e7 -- apps/api/domain_backup/src/domain/policy.rs` shows only `fn` to `pub fn` visibility changes.

**R4**
- AC4.1 (R4, S-4): `CARGO test -p gateway --test mcp_mutations_fail_closed` passes, and `apps/api/gateway/tests/mcp_mutations_fail_closed.rs` contains no `config validation failed` alternative: the assertion requires `MCP mutations cannot be enabled before security review` in the output.
- AC4.2 (R4): Same file has `gateway_process_starts_without_mutations_flag`: same env without `MCP_MUTATIONS_ENABLED`, free `PORT`, waits up to 60 s for `GET /healthz` 200 (or the `gateway listening` line), then kills the process; passes.
- AC4.3 (R4, S-7): `CARGO test -p domain_mcp mutation_gate_defaults_closed_and_rejects_unapproved_configuration` passes unchanged.

**R5**
- AC5.1 (R5, S-9): `CARGO test -p domain_auth validate_config_requires_resource_url_and_https_when_proxied` passes: missing `MCP_RESOURCE_URL` → `MissingEnv("MCP_RESOURCE_URL")`; `HOST=0.0.0.0` with `OAUTH_ISSUER=http://cms.example` → `InvalidConfig` naming `OAUTH_ISSUER`; same for `MCP_RESOURCE_URL`. Equivalent test `validate_config_requires_resource_url` in `domain_mcp`.
- AC5.2 (R5): `rg -n "127\.0\.0\.1:8989" apps/api/domain_auth/src apps/api/domain_mcp/src` matches only inside `#[cfg(test)]` modules.
- AC5.3 (R5, RF10): `rg -n "env::var" apps/api/domain_auth/src/oauth/{authorize,token,register,revoke,metadata,session,rate_limit,consent_page,store}.rs apps/api/domain_mcp/src/{protocol,routes,oauth_bearer}.rs` returns no match outside `#[cfg(test)]`. The two allowed exceptions are checked separately: `rg -n "env::var" apps/api/domain_mcp/src/auth.rs` outside tests returns exactly 1 match, inside `fn mutations_allowed`; `rg -n "env::var" apps/api/domain_auth/src/current_roles.rs` outside tests returns matches only inside `fn from_env`. `rg -n "SUPABASE_JWT_SECRET|AUTHORIZATION_AUDIENCE" apps/api/domain_auth/src/oauth` returns matches only in `config.rs`.
- AC5.4 (R5): Gateway started without `MCP_RESOURCE_URL` exits non-zero with output containing `MCP_RESOURCE_URL` (covered by a third process test in `mcp_mutations_fail_closed.rs` or a new `gateway/tests/startup_config.rs`).

**R6**
- AC6.1 (R6, S-8): `CARGO test -p gateway required_env_is_declared_in_deployment_files` passes: for every name in `required_env()` of every service in `manifest`, the name appears as a key in `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`, the `my-cms-api` `environment` map of `deployments/docker-swarm/apps/docker-compose.yaml`, and in `deployments/k8s/charts/my-cms-api/templates/configmap-env.yaml` or `secret.yaml`.
- AC6.2 (R6): `helm template deployments/k8s/charts/my-cms-api` (if Helm is available; otherwise recorded "not run") renders `OAUTH_ISSUER`, `MCP_RESOURCE_URL` in the configmap and `OAUTH_SECRET_KEY`, `MCP_CREDENTIAL_HMAC_KEY` in the secret.
- AC6.3 (R6): `deployments/docker-swarm/apps/docker-compose.yaml` has a Traefik router for the API whose rule includes `PathPrefix(\`/oauth\`)`, `PathPrefix(\`/.well-known/oauth-\`)` and `Path(\`/mcp\`)` with a `priority` higher than the `admin` router.
- AC6.4 (R6, S-8): In the live run (R12) the gateway is started from the docker-swarm files with secrets filled and reaches ready (`/healthz` 200); recorded in the run log.

**R7**
- AC7.1 (R7, S-10): `CHANGELOG.md` `## [Unreleased]` contains an entry with the words `initialize` and `Bearer` that tells clients to complete the OAuth flow (or use a fallback `mcp_` credential), plus one entry for each of the 10 items in "Behaviour changes" (at least 11 OAuth/MCP entries in total).

**R8**
- AC8.1 (R8, S-11): A test in `domain_backup` (Docker-gated like existing restore tests; `#[ignore]` allowed only with the same gating as neighbours), with `app_schemas` containing `public`, issues OAuth access token A, creates a backup, then revokes A after the backup point, restores, and asserts A and a token B issued before the backup and never revoked are both refused by `store::verify_access_token`, and an unused code from before the backup is refused by `store::consume_code`. If Docker is unavailable to the tester, the result is recorded as "not run" (not pass).
- AC8.2 (R8): A unit test asserts `RESTORE_CREDENTIAL_INVALIDATION` contains statements for `oauth_authorization_codes`, `oauth_access_tokens`, `oauth_refresh_tokens`, each guarded by `to_regclass`, and does not mention `mcp_credentials`.
- AC8.3 (R8): `docs/features/backup-restore.md` and `docs/features/mcp.md` state that restore revokes all OAuth codes and tokens, that MCP clients must reconnect, that fallback `mcp_` credentials are not revoked (residual risk, D2), and that OAuth tables are captured only when `app_schemas` includes their schema.

**R9**
- AC9.1 (R9): `CARGO test -p domain_auth --lib rate_limit` passes unit tests: idle keys are removed after the window; at `max_keys` new keys are refused; with `trust_forwarded_for=false` two requests with different `X-Forwarded-For` share one bucket; with `true` the rightmost entry is the key (`1.1.1.1, 2.2.2.2` keys on `2.2.2.2`).
- AC9.2 (R9): `rg -n "static BUCKETS" apps/api/domain_auth/src` returns nothing.
- AC9.3 (R9): `token_and_authorize_bursts_return_429` and `register_is_public_only_and_rate_limited` pass with assertions unchanged.
- AC9.4 (R9): `docs/features/mcp.md` states the limits are per gateway instance and names the trusted-proxy assumption.

**R10**
- AC10.1 (R10b): `concurrent_code_exchange_succeeds_once` in `oauth_http` sends two parallel token requests with the same code; exactly one is 200 and the other 400 `invalid_grant`. Same for refresh in `concurrent_refresh_succeeds_once`.
- AC10.2 (R10c): `refresh_requires_same_client_id` → refresh with another registered `client_id` → 400 `invalid_grant`.
- AC10.3 (R10d): `refresh_denied_after_role_removed` → mock role lookup returns no writer/admin → refresh 400 `invalid_grant`.
- AC10.4 (R10e): `revoking_refresh_revokes_linked_access` → after revoking the refresh token, MCP-style `verify_access_token` for its access token returns none.
- AC10.5 (R10a): `purge_expired_deletes_only_old_rows` in `oauth_store` → rows expired more than the grace are deleted, fresh and recently expired rows remain.
- AC10.6 (R10f): `consent_cookies_secure_on_https_issuer` → with `OAUTH_ISSUER=https://...` the `oauth_csrf` `Set-Cookie` contains `Secure`; with loopback http it does not.

**R11**
- AC11.1 (R11a): `authorize_never_redirects_to_unregistered_uri` → GET with valid client, unregistered `redirect_uri=https://evil.example/cb` and a wrong `resource` → 400, no `Location` header. Unknown `client_id` with any `redirect_uri` → 400, no `Location`.
- AC11.2 (R11b): `redirects_preserve_existing_query` → registered `redirect_uri=http://127.0.0.1/cb?x=1`; code redirect `Location` parses with query pairs `x=1`, `code`, `state`; state with `&` and space round-trips.
- AC11.3 (R11c): `register_rejects_unsafe_redirect_uris` → `javascript:alert(1)`, `http://evil.example/cb`, `https://a.example/cb#frag`, relative `/cb`, 11 URIs, a 2049-char URI → 400 `invalid_redirect_uri` (or `invalid_client_metadata`); `http://127.0.0.1:5000/cb`, `http://localhost/cb`, `https://client.example/cb`, `com.example.app:/cb` → 201.
- AC11.4 (R11d): `consent_page_escapes_and_shows_redirect_host` → client name `<script>x</script>'` appears escaped (`&lt;script&gt;`, `&#39;`) and the redirect host `127.0.0.1` appears in the HTML.
- AC11.5 (R11e): `consent_post_rejects_foreign_origin` → POST with `Origin: https://evil.example` and otherwise valid form → 403; without `Origin` behaves as before (existing `consent_csrf_and_role_denial` unchanged).
- AC11.6 (R11f): `consent_post_without_session_redirects_with_query` → `Location` starts with login URL and its `from` decodes to `/oauth/authorize?` with `client_id`, `redirect_uri`, `code_challenge`.

**R12**
- AC12.1 (R12): `docs/features/mcp.md` has a "Live verification runbook" section naming the environment prerequisites (TLS proxy, real GoTrue, docker-swarm files), the client (MCP Inspector), the 10 steps listed in R12, and a run-log template.
- AC12.2 (R12, S-2): The Test stage writes `live-run.md` in this intent directory with environment, client, date, and a pass/fail per step. If no live environment is available, the file states that, concern 2 and AC2.6 stay `open` in the ledger, and the test report records them as not checked. An agent must not mark them passed without a run.

**R13**
- AC13.1 (R13): `docs/features/mcp-security-review.md` exists with sections Scope, Threat items (at least: issuance, hashing, audience/resource binding, revocation, role lookup and service key, Host/TLS/proxy, CSRF and session handoff cookie, DCR redirect validation, logging redaction, rate limits, replay, restore, GoTrue JWT issuer check gap), each with code path and test names, and an empty Sign-off block (reviewer, date, findings, decision).
- AC13.2 (R13, S-6): `docs/features/mcp.md` still contains "Security review (not passed)" unless the sign-off block is filled by a named human; `rg -n "review passed|Security review \(passed\)" docs/features` returns nothing written by this intent.

**R14**
- AC14.1 (R14, S-12): `CARGO test --workspace` exits 0, and each of the 19 test names listed in `improve-oauth-solution/test-report.md` "Results" (18 Rust names plus the vitest case) still exists (`rg -n "fn <name>"` finds one definition each; vitest name found by `rg`).
- AC14.2 (R14, S-12): `git diff f15a1e7 -- apps/api/domain_auth/tests apps/api/domain_mcp/tests apps/api/gateway/tests apps/web/src/app/admin/mcp/page.test.tsx | rg '^-\s*assert'` lists only (a) assertions moved verbatim into helpers (the same text appears on a `+` line) and (b) the removed `config validation failed` alternative from AC4.1. The tester lists each removed line in the report.
- AC14.3 (R14, S-13): `cargo clean --manifest-path apps/api/Cargo.toml -p domain_auth -p domain_mcp && CARGO build -p domain_auth -p domain_mcp --message-format short 2>&1 | rg "^(apps/api/)?domain_(auth|mcp)/.*warning"` prints nothing (baseline 3).
- AC14.4 (R14, S-13): `CARGO clippy -p domain_auth -p domain_mcp 2>&1 | rg "too_many_lines"` prints nothing, with `clippy.toml` (`too-many-lines-threshold = 60`) in `apps/api/domain_auth/` and `apps/api/domain_mcp/`, and `#![deny(clippy::too_many_lines)]` in `domain_auth/src/oauth/mod.rs` and `domain_mcp/src/lib.rs`.
- AC14.5 (R14, RF2-RF4): `rg -n "fn lookup\(\)|fn lookup_from_env|fn mcp_audience|fn mcp_resource_url|fn resource_metadata_url|fn has_role" apps/api/domain_auth/src apps/api/domain_mcp/src` returns nothing; `rg -n "fn from_env" apps/api/domain_auth/src/current_roles.rs` returns 1; `rg -n "\"MCP_RESOURCE_URL\"" apps/api/domain_auth/src apps/api/domain_mcp/src` outside tests and `required_env` lists returns exactly 1 (in `oauth/config.rs`); `rg -n "\"my-headless-cms-(writer|administrator)\"" apps/api/domain_auth/src/oauth apps/api/domain_auth/src/current_roles.rs apps/api/domain_mcp/src` returns exactly 2 (the two consts in `current_roles.rs`).
- AC14.6 (R14, RF8): `rg -n "let _ = headers|_lookup_type_check|routing::\{get, post\}" apps/api/domain_auth/src/oauth apps/api/domain_mcp/src/routes.rs` returns nothing; `rg -n "fn pct" apps/api/domain_auth/src` returns nothing.
- AC14.7 (R14, RF11): `rg -n "StatusCode::FORBIDDEN, \"access_denied\"\)|let _ = store::" apps/api/domain_auth/src/oauth` returns nothing; every `OAuthError::ServerError` construction site is preceded by or produces a `tracing` event (checked by reading `error.rs`).
- AC14.8 (R14, RF12): `IssuedCredential` and `CurrentRoleLookup` `Debug` output does not contain the plaintext or service key (unit tests `issued_credential_debug_redacts_plaintext`, `role_lookup_debug_redacts_key`).
- AC14.9 (R14, RF7): `code_exchange_refresh_rotate_and_logs_omit_secrets` body is under 80 lines and `oauth_http.rs` is under 618 lines + new tests; helpers live in `apps/api/domain_auth/tests/common/mod.rs`.

**R15**
- AC15.1 (R15): `apps/web/src/app/admin/mcp/page.test.tsx` new cases pass: revoke returning 500 shows an error alert and keeps the row; list fetch rejecting shows "Could not list credentials"; the page shows the MCP server URL from `getApiUrl('/mcp')` and a copy button with an accessible name; the `initialize` upgrade note is visible.
- AC15.2 (R15): Existing case `documents oauth discovery and forbids gotrue jwt paste` passes unchanged.

**R16**
- AC16.1 (R16, S-14): `cd apps/web && pnpm lint` exits 0 and `pnpm test` exits 0 (baseline 206 tests, count may only grow). Failures are listed separately in the test report and not waived.
- AC16.2 (R16, S-14): `.github/workflows/ci-my-cms.yml` run on the PR is green; recorded in Deploy `review.md` (Deploy stage, not this design).

## Risks

**Security**
- **critical** D1 (ASSUMED DEFAULT, pending human / security-review confirmation before Build): the `oauth_session` cookie carries the GoTrue access JWT (HttpOnly, `Path=/oauth`, at most 10 min). If any `/oauth/*` response ever reflects cookies or the AS is compromised, the JWT grants full CMS API access for its remaining lifetime. The opaque server-side session alternative (D1 table) limits a stolen cookie to `/oauth/authorize`. Build should not start on R2 until D1 is confirmed. Listed in R13.
- **critical** Login CSRF on `POST /oauth/session`: an attacker could bind a victim browser to the attacker's CMS account so the victim's MCP client reads attacker content. Mitigation: mandatory `Origin` match and `return_to` restricted to `/oauth/authorize?`. Reviewer must confirm.
- **critical** Open redirect present in the baseline: `authorize_get` / `authorize_post` call `oauth_error(q.redirect_uri, ...)` before the client and redirect URI are verified (`authorize.rs:186-188`, `260-262`). R11a fixes it; until merged, the branch must not be deployed.
- **critical** Code and refresh replay race in the baseline: `consume_code` / `consume_refresh` select then update without checking `rows_affected` (`store.rs:109-148`, `248-284`). R10b fixes it.
- **critical** Refresh tokens are not bound to a client and do not re-check roles in the baseline (`token.rs:103-118`). R10c/R10d fix it; tokens issued before the migration cannot be refreshed.
- **regulated** No human security review exists. R13 prepares evidence only. Release must be recorded as blocked until a named reviewer signs.
- `validate_supabase_token` does not check the JWT issuer (`docs/features/mcp.md` already notes it). Not changed here (older code, outside refactor reach Q7); listed for the reviewer.
- Unauthenticated DCR still allows unlimited client rows (only rate-limited per IP). Residual; listed for the reviewer.
- Refresh token reuse detection (revoke the whole family on reuse, RFC 9700) is not implemented. Residual; listed for the reviewer.
- Host/TLS guard will answer `TLS_REQUIRED` on the current docker-swarm Traefik `web` (HTTP) entrypoint. This is intended (lessons 2026-12-04): the operator must terminate TLS; do not weaken the guard.

**Data**
- **critical** R8 revokes every OAuth code and token on any restore, including restores done for unrelated reasons. All OAuth MCP clients must reconnect. Default from Q5; human must confirm.
- **critical** D2 residual: legacy `mcp_credentials` are restored as captured, so a fallback credential revoked after the backup point becomes valid again until it expires (at most 8 h, `CREDENTIAL_TTL_HOURS`). Operators must re-revoke after restore; documented in AC8.3. Broader option (revoke all on restore) is open decision D2.
- OAuth tables are only in a backup when the instance's `app_schemas` includes their schema. If not, restore neither brings them back nor needs to; the invalidation block is a no-op on absent tables.
- New migration adds nullable columns and indexes; additive and safe on existing data. Rows without `client_id` become non-refreshable.
- Purge task deletes rows; a bug in its `WHERE` could delete live tokens (users re-authorize, no data loss). AC10.5 covers it.
- Touching `pg_restore.rs` (backup code not added by the previous intent) risks restore regressions; the change is one SQL block inside the existing transaction and is Docker-tested (AC8.1). If Docker is unavailable, AC8.1 is "not run" and R8 stays open.

**Compatibility**
- **critical** `MCP_RESOURCE_URL` becomes required: deployments without it stop starting. Announced in CHANGELOG (R7) and deployment files (R6).
- `initialize` still requires Bearer (Q4 default, no transition). Existing clients break until reconnected.
- Cookie names `sb-access-token` / `access_token` no longer read; nothing in the repo sets them.
- Routers now snapshot `OAuthConfig` / `McpConfig` (including GoTrue JWT settings) at build time. Tests that set those variables after building a router must reorder setup; assertions may not change (AC14.2). Role lookup is not snapshotted (R5 exception 1), so tests that point the role mock at a new URL after building the router (for example `consent_csrf_and_role_denial` calls `mock_roles` after `router`) keep working unchanged.
- k8s HPA makes rate limits per pod (Q6).

**Delivery**
- Concern 2 (live run), AC2.6, AC6.4, AC12.2 need a TLS-fronted environment with real GoTrue and a human with a browser. Agents may not have it. Those rows stay `open` rather than be marked passed.
- Concern 1 / R13 sign-off cannot be done by an agent.

## Skills applied

- `ui-ux-design` (project skill, `.claude/skills/ui-ux-design`): login handoff states, AS consent page, admin MCP page; illustrative mockup produced.
- Project agent extension `.dtech-aidlc/agents/dtech-aidlc-designer.md` (supplemental guidance; applied for the mockup).
- No brand, security, compliance or architecture skill is installed in this repo; security constraints come from `intent.md`, `lessons.md` and the previous spec.

## Screen designs

Supplementary mockup (illustrative only, sample data, no network calls, not production UI): [mockups/design-preview.html](mockups/design-preview.html). It opens locally in a browser; tabs switch screens (arrow keys work), state buttons switch states. Allow, Deny, Copy and Issue buttons are intentionally nonfunctional.

| Screen | System path | Requirements | States shown | Notes |
| --- | --- | --- | --- | --- |
| 1. Login with OAuth return | `apps/web/src/app/admin/login/page.tsx`, `apps/web/src/auth/oauth-handoff.ts` (new) | R2 | Signed out with "An MCP client asked to connect" notice; submitting handoff (live region); already signed in with "Continue to authorization" button; sign-in error alert | Existing daisyUI card layout kept. Notice and continue button are new. The hidden POST form is not visible. |
| 2. AS consent page | Server-rendered HTML from `apps/api/domain_auth/src/oauth/consent_page.rs` (new), served at `GET /oauth/authorize` | R11a, R11d, R2 | Consent (client name labelled self-declared, redirect host, scope, resource, signed-in user, Allow/Deny); role missing; invalid redirect URI (400, no redirect) | Production page stays minimal HTML without external assets; mockup styling is illustrative. "Signed in as" email requires the JWT email claim; if unavailable, the builder shows the user id. No evidence yet that GoTrue JWTs in this deployment include `email`. |
| 3. Admin MCP connect | `apps/web/src/app/admin/mcp/page.tsx`, `apps/web/src/app/admin/mcp/use-mcp-credentials.ts` (new) | R15, R7 | Listed; empty; revoke failed alert; list failed alert | Adds MCP server URL with copy, upgrade note. Responsive: table collapses to stacked rows under 600 px. |

Checks: the mockup was written as self-contained HTML (inline CSS/JS, semantic tabs with `aria-selected`, visible focus outline, 600 px breakpoint). It was not opened in a browser in this session, so rendering at desktop and mobile widths is unchecked; the reviewer should open it before approving. Real-system evidence: no screenshots of the current screens were taken; layouts are inferred from the source files named above. No conflict prevented creating the mockup.
