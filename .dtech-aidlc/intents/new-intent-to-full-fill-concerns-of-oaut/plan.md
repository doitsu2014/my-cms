# Plan: new intent to full fill concerns of oauth, and then make it ready to production, and to be honest i want you take around to review and refactor / clean code

Baseline: branch `feat/mcp-authoring` at `f15a1e7`. Source of truth: `spec.md` in this directory (R1-R16, RF1-RF14, AC1.1-AC16.2). `CARGO` below means `cargo <cmd> --manifest-path apps/api/Cargo.toml`.

## Steps

### Confirmed decisions (human, this session)

| # | Decision | Effect on this plan |
| --- | --- | --- |
| D1 | **CONFIRMED**: `oauth_session` cookie carries the GoTrue access JWT (spec default). HttpOnly, `Secure` when the issuer is https, `SameSite=Lax`, `Path=/oauth`, `Max-Age = min(600, exp - now)`, cleared (`Max-Age=0`) after a code is issued. The opaque-session-id alternative is **not** built. | Step 8 builds no `oauth_sessions` table, migration or `OAuthSecretPurpose` variant. The stolen-cookie risk stays a listed threat item in the R13 evidence pack (step 17). |
| D2 | **CONFIRMED**: restore revokes OAuth tables only; `mcp_credentials` untouched (spec default). | Step 12 SQL has no `mcp_credentials` statement; AC8.2 asserts its absence; docs record the residual risk. |
| Q1 | **CONFIRMED**: finish line = PR open + CI green + release decision in `review.md`. No production deploy. docker-swarm is primary; k8s chart gets configuration parity only. | Build stops at commits on the current branch. No push, no PR, no Deploy work in this stage. |
| Q3 | **CONFIRMED**: OAuth server stays MCP-only; website use out of scope. | Ledger sentence in step 17 (AC1.2). No website code changes. |

### Assumed defaults (NOT confirmed by a human; follow spec defaults)

| # | Default followed | Plan rule |
| --- | --- | --- |
| Q2 | Human security review is mandatory; reviewer unnamed. | **ASSUMED DEFAULT.** Step 17 writes the evidence pack with an empty sign-off block. No agent writes "passed". "Security review (not passed)" heading stays in `docs/features/mcp.md`. |
| Q4 | No transition: `initialize` keeps requiring Bearer. | **ASSUMED DEFAULT.** Announced in CHANGELOG (step 17) and admin MCP page (step 15). |
| Q5 | Capture unchanged; restore invalidates all OAuth codes/tokens; `oauth_clients` restored. | **ASSUMED DEFAULT.** Step 12. |
| Q6 | Single gateway instance behind one trusted proxy; limits per instance. | **ASSUMED DEFAULT.** Step 5, documented in step 17. |
| Q7 | Refactor reach = files of the four commits plus the spec's "Files outside the four commits" list; `gateway/src/main.rs` not split; 60-line bar. | **ASSUMED DEFAULT.** "Files touched" below lists only those files plus the reviewer nits (Cargo dev-dependency, test locations). |
| Q8 | No `state.json` changes; parenting/closing `improve-oauth-solution` is a recommendation only. | **ASSUMED DEFAULT.** Builder does not touch any `state.json`. |
| Q9 | Mutations stay off; `mutation_policy` fail-closed even if the review passes. | **ASSUMED DEFAULT.** `mutations_allowed()` keeps returning `false`; R4 tests stay and get stricter. |

### Working rules for every step

- Commit on `feat/mcp-authoring` after each step whose named tests pass. Message: `<type>(<scope>): <what> (new-intent-to-full-fill-concerns-of-oaut step N)` plus the attribution trailer. No push, no PR.
- Risky behaviour (marked **test-first**) gets its failing test committed in the same commit as the fix, written before the fix.
- Behaviour-preserving refactors (RF items) are proven by the existing named tests passing with no assertion changed (AC14.2). Test set-up may be reordered (env set before the router is built, because config is snapshotted at router build), never an assertion.
- Do not touch `spec.md`, `intent.md`, `state.json`, `.dtech-aidlc/config.json`.

### Ordered steps

`[P]` = can run in parallel with the other `[P]` steps of the same wave in a separate worktree (`git worktree add ../my-cms-<step> feat/mcp-authoring`), then be cherry-picked back onto `feat/mcp-authoring` in step order. Default execution is sequential on the current branch; parallel is an option, not a requirement.

**Step 0. Baseline record (no commit).** Run `CARGO test --workspace`, `cargo clean -p domain_auth -p domain_mcp` + `CARGO build -p domain_auth -p domain_mcp --message-format short` (expect 3 warnings), `cd apps/web && pnpm lint && pnpm test` (expect 206 tests). Note results for the Test stage. Confirm the 19 named tests exist (list in Test approach).

**Wave A (sequential, domain_auth / domain_mcp foundations)**

**Step 1. Shared roles and redacting Debug (RF2, RF4, RF12; R14).**
- `domain_auth/src/current_roles.rs`: add `pub const WRITER_ROLE`, `pub const ADMIN_ROLE`, `pub fn has_writer_or_admin(&[String]) -> bool`, `CurrentRoleLookup::from_env() -> Option<Self>` (body moved from `authorize.rs` `lookup()` and `domain_mcp/src/auth.rs` `lookup_from_env()`), manual `Debug` redacting `service_key`.
- `domain_auth/src/oauth/authorize.rs`: delete local role consts, `has_role`, `lookup()`; call the shared ones.
- `domain_mcp/src/lib.rs`: `pub use domain_auth::current_roles::{WRITER_ROLE as WRITER, ADMIN_ROLE as ADMIN};`.
- `domain_mcp/src/auth.rs`: delete `lookup_from_env`, `has_writer_or_admin`; `domain_mcp/src/routes.rs` `issue_allowed` and `domain_mcp/src/protocol.rs` use the shared ones.
- `domain_mcp/src/credentials.rs`: manual `Debug` for `IssuedCredential` redacting `plaintext`.
- Tests: new unit tests `role_lookup_debug_redacts_key` (in `current_roles.rs`), `issued_credential_debug_redacts_plaintext` (in `credentials.rs`); existing `consent_csrf_and_role_denial`, `oauth_and_legacy_bearers_work_and_revoke_blocks`, `domain_mcp` `credentials` and `protocol` tests unchanged.
- Commit: `refactor(auth,mcp): single role lookup and role names, redacting Debug (... step 1)`.

**Step 2. `OAuthConfig` and `OAuthError`; config read once (R5, RF3 part, RF10 part, RF11; test-first for R5 validation).**
- New `domain_auth/src/oauth/config.rs`: `OAuthConfig` per spec (issuer, issuer_origin, resource_url, resource_metadata_url, login_url, secure_cookies, trust_forwarded_for, rate_limit_per_minute, `key: Arc<OAuthSecretKey>`, `gotrue: SupabaseAuthConfig`), `from_env()`, `OAuthConfigError`. `MCP_RESOURCE_URL` required; https required for issuer and resource when `HOST` is non-loopback; no `127.0.0.1:8989` fallback.
- New `domain_auth/src/oauth/error.rs`: `OAuthError` enum + `IntoResponse`; `ServerError` emits `tracing::error!` without secret values.
- `domain_auth/src/oauth/mod.rs`: delete `mcp_resource_url()`, `oauth_issuer()`; `registrations` builds `OAuthConfig` once and attaches `Extension(Arc<OAuthConfig>)`; on failure routes answer 503 `server_error` and log. Add `#![deny(clippy::too_many_lines)]` (lint enforced in step 13).
- `metadata.rs`, `authorize.rs`, `token.rs`, `register.rs`, `revoke.rs`: read config from the Extension; `token.rs`/`register.rs`/`revoke.rs` return `OAuthError` instead of status/JSON tuples; `revoke.rs` logs store failure instead of `let _ =`.
- `domain_auth/src/service.rs`: `required_env` adds `MCP_RESOURCE_URL`; `validate_config` calls `OAuthConfig::from_env()`.
- Tests: new `validate_config_requires_resource_url_and_https_when_proxied` (in `domain_auth/src/service.rs` tests or `oauth/config.rs` tests; filter matches either). Existing `as_and_rs_metadata_match_env`, `validate_config_fails_when_oauth_key_missing_or_short_or_reused`, `validate_config_fails_when_issuer_equals_gotrue_url`, and all `oauth_http` tests pass with set-up reordered only.
- Commit: `refactor(auth): OAuthConfig snapshot and OAuthError; MCP_RESOURCE_URL required (... step 2)`.

**Step 3. `McpConfig`; MCP reads config once (R5, RF3, RF10; test-first for R5).**
- New `domain_mcp/src/config.rs`: `McpConfig { oauth: Arc<OAuthConfig>, hmac_key: Vec<u8> }`.
- `domain_mcp/src/routes.rs`: build once, attach to public `/mcp` and protected `/mcp/credentials` routers; `issue_credential` uses `McpConfig` audience and key; remove unused `get` import, `_lookup_type_check`, `let _ = ctx;`; `#[derive(Debug)]` on `IssuedBody`, `ListedBody` (RF8, RF12).
- `domain_mcp/src/auth.rs`: delete `mcp_audience`; simplify `mutations_allowed()` to one expression still returning `false` (only remaining env read, R5 exception 2).
- `domain_mcp/src/protocol.rs`: delete `resource_metadata_url()`; use `McpConfig`.
- `domain_mcp/src/oauth_bearer.rs`: `verify_bearer(conn, cfg, token)`.
- `domain_mcp/src/service.rs`: `required_env` adds `MCP_RESOURCE_URL`; `validate_config` uses `OAuthConfig::from_env()`.
- Tests: new `validate_config_requires_resource_url` (`domain_mcp/src/service.rs` tests). Existing `initialize_requires_bearer_and_sends_www_authenticate`, `gotrue_jwt_is_rejected`, `oauth_and_legacy_bearers_work_and_revoke_blocks`, `http_revoke_then_mcp_is_unauthorized`, `mutation_gate_defaults_closed_and_rejects_unapproved_configuration`, `tools_catalog_omits_image_generation` unchanged.
- Commit: `refactor(mcp): McpConfig snapshot, drop loopback defaults (... step 3)`.

**Step 4. Test helpers extraction (RF7; behaviour-preserving).**
- New `domain_auth/tests/common/mod.rs`: `capture_logs()`, `authorize_and_consent()`, `exchange_code()`, `refresh()`, plus existing router/JWT/mock-role helpers moved from `oauth_http.rs`.
- `domain_auth/tests/oauth_http.rs`: `code_exchange_refresh_rotate_and_logs_omit_secrets` keeps its name and every assertion (moved assertions appear verbatim in helpers), body under 80 lines.
- Proof: `CARGO test -p domain_auth --test oauth_http -- --test-threads=1` same pass count as step 3; `git diff` assertion check per AC14.2.
- Commit: `test(auth): shared oauth_http helpers (... step 4)`.

**Wave B (domain_auth behaviour; sequential among themselves because they share `authorize.rs`/`store.rs`/`oauth_http.rs`)**

**Step 5. Rate limiter struct (R9; test-first).**
- `domain_auth/src/oauth/rate_limit.rs`: `RateLimiter { limit, window, max_keys: 10_000, buckets: Mutex<HashMap<String, VecDeque<Instant>>> }`, `check(route, client)`, empty-bucket removal, idle sweep at cap then fail closed; `client_key(cfg, headers, peer: Option<SocketAddr>)` (rightmost XFF only when `trust_forwarded_for`). Remove `static BUCKETS`.
- `oauth/mod.rs`: build `Arc<RateLimiter>` once, attach via `Extension`. Handlers take `Option<ConnectInfo<SocketAddr>>` so `oneshot` tests without connect info still work (key falls back to `"unknown"`).
- Tests: unit tests in `rate_limit.rs` (`idle_keys_are_removed_after_window`, `new_keys_refused_at_max_keys`, `forwarded_for_ignored_when_not_trusted`, `rightmost_forwarded_for_is_key_when_trusted`); existing `token_and_authorize_bursts_return_429`, `register_is_public_only_and_rate_limited` unchanged.
- Commit: `fix(auth): per-router rate limiter with trusted client key and eviction (... step 5)`.

**Step 6. Token store atomicity, client binding, role re-check, revoke cascade, purge (R10a-e, RF6, RF13; test-first, critical).**
- `domain_auth/src/oauth/migrations.rs`: new migration adding nullable `client_id TEXT` to `oauth_access_tokens` and `oauth_refresh_tokens`, `expires_at` indexes on the three token tables.
- `domain_auth/src/oauth/store.rs`: `consume_code` / `consume_refresh` as single `UPDATE ... WHERE ... IS NULL AND expires_at > NOW() RETURNING`; `insert_access` / `insert_refresh` take `client_id`; `revoke_presented` cascades refresh to linked `access_hash`; `purge_expired(conn, grace)`; `invalidate_all(conn)` (used by docs/tests; restore uses its own SQL const, step 12); `insert_code(conn, NewCode)`; revoked/expired checks moved into SQL `WHERE`.
- `domain_auth/src/oauth/token.rs`: `issue_pair` split into `mint_pair`, `persist_pair`, `token_response`; `issue_from_code` / `rotate_refresh` return `Result<Json<Value>, OAuthError>`; `rotate_refresh` requires stored `client_id == client_id` and re-checks roles via `CurrentRoleLookup::from_env()` + `has_writer_or_admin`.
- `domain_auth/src/oauth/revoke.rs`: cascade via store; 200 kept.
- `domain_auth/src/service.rs`: `startup_health` spawns hourly `purge_expired` (24 h grace), logs counts, never fails startup.
- Tests (written first): `oauth_http`: `concurrent_code_exchange_succeeds_once`, `concurrent_refresh_succeeds_once`, `refresh_requires_same_client_id`, `refresh_denied_after_role_removed`, `revoking_refresh_revokes_linked_access`; `oauth_store`: `purge_expired_deletes_only_old_rows`. Existing `code_exchange_refresh_rotate_and_logs_omit_secrets`, `token_rejects_wrong_resource`, `hashed_tokens_lookup_by_access_purpose_only` unchanged.
- Commit: `fix(auth): atomic single-use codes and refresh, client-bound refresh with role re-check, revoke cascade, purge (... step 6)`.

**Step 7. Authorization endpoint safety and preflight (R11a-f, R10f, RF1, RF8, RF9, RF11; test-first, critical).**
- `domain_auth/Cargo.toml`: add `url = "2"` (same version as `domain_backup`, already in `Cargo.lock`) for `form_urlencoded` and `Url::query_pairs_mut`.
- New `domain_auth/src/oauth/consent_page.rs`: `consent_html(req, client, csrf)`, `html_escape` (also escapes `'`), redirect host, "self-declared" client-name label.
- `domain_auth/src/oauth/authorize.rs`: `AuthorizationRequest`; shared `preflight` (client lookup, exact redirect match → 400 page, never a redirect; protocol validation → error redirect only after match; session → login redirect; role check with `tracing::warn!` reason codes); `authorize_get` / `authorize_post` each under 40 lines; POST adds `Origin` check (403 if present and not issuer origin), single constant-time CSRF compare; `redirect_with(uri, params)` preserves existing query; `pct` deleted; `login_redirect(cfg, query)` drops `headers`; unauthenticated POST rebuilds `/oauth/authorize?` query; `oauth_csrf` cookie gets `Secure` when `cfg.secure_cookies`.
- `domain_auth/src/oauth/register.rs`: `validate_redirect_uri` (absolute, no fragment, no `javascript:`/`data:`/`file:`/`vbscript:`, `http` only for loopback hosts) and caps (10 URIs, 2048 chars, `client_name` 100 chars).
- Tests (written first, `oauth_http`): `authorize_never_redirects_to_unregistered_uri`, `redirects_preserve_existing_query`, `register_rejects_unsafe_redirect_uris`, `consent_page_escapes_and_shows_redirect_host`, `consent_post_rejects_foreign_origin`, `consent_post_without_session_redirects_with_query`, `consent_cookies_secure_on_https_issuer`. Existing `authorize_unauthenticated_redirects_to_login`, `authorize_rejects_wrong_resource_and_missing_pkce_and_bad_redirect`, `consent_csrf_and_role_denial`, `register_is_public_only_and_rate_limited` unchanged.
- Commit: `fix(auth): no redirect before redirect_uri match, safe DCR, Origin check, consent page (... step 7)`.

**Step 8. Browser sign-in handoff, server side (R2, R10f; D1 confirmed; test-first, critical).**
- New `domain_auth/src/oauth/session.rs`: `cookie_value(headers, name)` (replaces both inline parsers), `session_sub(cfg, headers)` (Authorization header first, then `oauth_session` cookie; `sb-access-token` / `access_token` dropped; validates with `cfg.gotrue`), `create_session` handler for `POST /oauth/session` (rate-limit key `session`; `Origin` required and equal to login origin or issuer origin when `login_url` is relative; `return_to` must start with `/oauth/authorize?`; JWT validated; cookie per D1; 303 to `return_to`).
- `oauth/mod.rs`: route `POST /oauth/session`. `authorize.rs`: uses `session::session_sub`; clears `oauth_session` after issuing a code.
- Tests (written first, `oauth_http`): `session_handoff_sets_cookie_and_redirects`, `session_handoff_rejects_bad_origin_return_to_and_token`, `authorize_with_session_cookie_shows_consent`.
- Commit: `feat(auth): oauth_session handoff from web login to consent (... step 8)`.

**Wave C (independent areas; `[P]` with each other and with Wave B unless noted)**

**Step 9 [P after step 3]. MCP protocol split (RF5; behaviour-preserving).** `domain_mcp/src/protocol.rs`: `mcp_post` → `parse_rpc`, `authenticate`, `authorize_actor` (explicit `has_writer_or_admin` after lookup), `dispatch` with `initialize_result`, `tools_list_result`, `tools_call_result`; each under 40 lines; `mutations_allowed()` called once per `tools/call`. `#![deny(clippy::too_many_lines)]` in `domain_mcp/src/lib.rs`. Proof: `CARGO test -p domain_mcp` with all existing tests unchanged. Commit `refactor(mcp): split mcp_post (... step 9)`.

**Step 10 [P after step 2]. Host/TLS ingress guard on OAuth and MCP routes (R3; R9 connect info; test-first).**
- `domain_backup/src/domain/policy.rs`: `forwarded_https`, `allowlisted_host_allowed`, `loopback_host_allowed` become `pub` (no other change, AC3.3).
- New `gateway/src/oauth_ingress.rs`: `oauth_ingress_guard` middleware for `/oauth/*`, `/.well-known/oauth-authorization-server`, `/.well-known/oauth-protected-resource/mcp`, `/mcp`; allowed hosts = authorities of `OAUTH_ISSUER` and `MCP_RESOURCE_URL` (read once when composing); 403 `HOST_NOT_ALLOWED` / `TLS_REQUIRED`.
- `gateway/src/main.rs`: `mod oauth_ingress;`, apply guard in `compose_routers_with_limits`, `axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())`. Production growth under 15 lines.
- Tests: in `gateway/src/main.rs` `mod tests` (reusing the existing `compose_for_test` fixture), names prefixed `oauth_ingress_` so `CARGO test -p gateway oauth_ingress` selects them: `oauth_ingress_proxied_foreign_host_is_refused`, `oauth_ingress_proxied_requires_single_https_proto`, `oauth_ingress_proxied_allowed_host_https_passes`, `oauth_ingress_loopback_accepts_loopback_host_only`. Assertions on status 403 and the reason body (AC3.2).
- Commit: `feat(gateway): Host/TLS policy on OAuth and MCP routes (... step 10)`.

**Step 11 [P after step 2]. Strict mutation-gate and startup process tests (R4, AC5.4; test-first).** `gateway/tests/mcp_mutations_fail_closed.rs`: remove the `config validation failed` alternative; add `gateway_process_starts_without_mutations_flag` (same env minus `MCP_MUTATIONS_ENABLED`, free port, waits up to 60 s for `/healthz` 200, kills child); add `gateway_process_exits_nonzero_without_mcp_resource_url` (AC5.4 placed here, so no `startup_config.rs`). Extract the shared env into a helper in the same file. Commit `test(gateway): strict mutation gate, control run, MCP_RESOURCE_URL required (... step 11)`.

**Step 12 [P]. Restore invalidates OAuth codes and tokens (R8; D2 confirmed; test-first).**
- `domain_backup/src/infra/supabase/pg_restore.rs`: `const RESTORE_CREDENTIAL_INVALIDATION` (three `to_regclass`-guarded statements in the app schema; no `mcp_credentials`), appended to the single-transaction restore script after data load, run whether or not the package contained OAuth tables.
- `domain_backup/Cargo.toml`: `[dev-dependencies] domain_auth = { path = "../domain_auth" }` (no cycle: `domain_auth` does not depend on `domain_backup`), used only by the AC8.1 test to run OAuth migrations and call `store::verify_access_token` / `store::consume_code`.
- Tests: unit `restore_invalidation_sql_covers_oauth_tables_only` in `pg_restore.rs` `mod tests` (AC8.2); `restore_invalidates_oauth_codes_and_tokens` in `domain_backup/src/infra/tests/real_restore.rs` with the same gating as its neighbours (`#[ignore = "needs a local Supabase stack, see module docs"]`, run with `-- --ignored`) (AC8.1). If no stack is available it is recorded "not run", never "pass".
- Commit: `fix(backup): restore revokes OAuth codes and tokens (... step 12)`.

**Step 13 (after steps 1-12). Lint bar and zero warnings (R14, RF12; AC14.3, AC14.4).** New `apps/api/domain_auth/clippy.toml` and `apps/api/domain_mcp/clippy.toml` (`too-many-lines-threshold = 60`); `#![deny(clippy::too_many_lines)]` already in `oauth/mod.rs` and `domain_mcp/src/lib.rs`. Fix any remaining warnings and any function over 60 lines in `domain_auth/src/oauth/` and `domain_mcp/src/`. Run the AC5.2, AC5.3, AC9.2, AC14.5-AC14.7 `rg` checks and fix hits. Commit `chore(auth,mcp): clippy line bar, zero warnings (... step 13)`.

**Step 14 [P]. Web login handoff (R2 client side).**
- New `apps/web/src/auth/oauth-handoff.ts`: `isOAuthAuthorizeReturn(from)`, `submitOAuthHandoff(base, accessToken, from)`.
- `apps/web/src/config/runtime-config.ts`: `oauthIssuerUrl` from `PUBLIC_OAUTH_ISSUER_URL`.
- `apps/web/src/app/admin/login/page.tsx`: OAuth returns use the handoff instead of `navigate(from)`; "An MCP client asked to connect" notice; signed-in visitor sees "Continue to authorization" button (no auto-submit loop); live region while submitting.
- Tests: new `apps/web/src/auth/oauth-handoff.test.ts` (AC2.4); extend `apps/web/src/app/admin/login/page.test.tsx` (AC2.5).
- Commit `feat(web): hand off sign-in to the OAuth server (... step 14)`.

**Step 15 [P]. Web admin MCP page clean-up (R15, RF14).** New `apps/web/src/app/admin/mcp/use-mcp-credentials.ts` (load/issue/revoke with error state for non-OK and thrown fetches); `page.tsx` shows `getApiUrl('/mcp')` with a copy button (accessible name), the `initialize` upgrade note, revoke and list error alerts. Tests: new cases in `apps/web/src/app/admin/mcp/page.test.tsx` (AC15.1); existing `documents oauth discovery and forbids gotrue jwt paste` unchanged (AC15.2). Commit `refactor(web): MCP page data hook, server URL, error states (... step 15)`.

**Step 16 [P after step 2/3 env names are fixed]. Deployable configuration (R6).**
- Add `OAUTH_ISSUER`, `OAUTH_SECRET_KEY`, `MCP_CREDENTIAL_HMAC_KEY`, `MCP_RESOURCE_URL`, optional `OAUTH_LOGIN_URL`, `OAUTH_RATE_LIMIT_PER_MINUTE` to `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`, the `my-cms-api` `environment` in `deployments/docker-swarm/apps/docker-compose.yaml`, and the chart (`values.yaml`, `templates/configmap-env.yaml` for non-secrets, `templates/secret.yaml` for the two keys). Web: `PUBLIC_OAUTH_ISSUER_URL` in `apps/web/.env.example`, `deployments/docker-swarm/apps/.env.example` and the web service environment in `docker-compose.yaml`.
- Traefik: router `api-oauth` with rule ``Host(`${CMS_HOST}`) && (PathPrefix(`/oauth`) || PathPrefix(`/.well-known/oauth-`) || Path(`/mcp`))``, priority above `admin`; comment that the TLS entrypoint is required.
- Test: `required_env_is_declared_in_deployment_files` in `gateway/src/main.rs` `mod tests` next to `manifest_includes_all_seven_services` (reuses its manifest fixture; reads the four files with `include_str!`, like the existing README/config checks). AC6.2 via `helm template` if Helm is installed, else recorded "not run". AC6.3 checked by reading / a string assertion in the same test.
- Commit `chore(deploy): OAuth/MCP env and Traefik routes (... step 16)`.

**Step 17 (last code-adjacent step). Documentation and changelog (R1, R7, R8 docs, R9 docs, R12, R13).**
- `docs/features/mcp.md`: Concern ledger rows 1-12 (status + evidence links to tests from this plan; concern 1 and 2 `open` until a human signs / a live run exists), MCP-only sentence, rate-limit topology and trusted-proxy assumption, restore behaviour + `app_schemas` note + D2 residual risk, "Live verification runbook" (prerequisites, MCP Inspector, 10 steps, run-log template). Keep the "Security review (not passed)" heading.
- New `docs/features/mcp-security-review.md`: Scope, Threat items (all items AC13.1 lists, including the D1 JWT-in-cookie risk, login CSRF on `/oauth/session`, GoTrue issuer check gap, unbounded DCR rows, no refresh reuse detection), code paths + test names, empty Sign-off block.
- `docs/features/backup-restore.md`: restore invalidation, reconnect requirement, `mcp_` residual risk, `app_schemas` note.
- `CHANGELOG.md` `[Unreleased]`: `initialize` + `Bearer` entry with client instructions, plus one entry per "Behaviour changes" item 1-10 (11+ entries).
- Commit `docs(mcp): concern ledger, runbook, security evidence pack, changelog (... step 17)`.

**Step 18. Final verification (no commit unless a fix is needed).** Full command list in Test approach; every named test listed there must be seen passing (or recorded "not run" with reason for Docker/Supabase/Helm-gated ones). Build hands Test stage: `live-run.md` (AC2.6, AC6.4, AC12.2) and CI run (AC16.2) are not Build work.

### Parallelism summary

- Sequential spine: 0 → 1 → 2 → 3 → 4 → 5 → 6 → 7 → 8 → 13 → 17 → 18.
- Can run in parallel worktrees: step 9 (after 3), steps 10 and 11 (after 2), step 12 (any time), steps 14 and 15 (any time; web only), step 16 (after 3). Step 10 and step 16 both edit `gateway/src/main.rs` (different regions); cherry-pick in order 10 then 16.

## Files touched

API, domain_auth
- `apps/api/domain_auth/Cargo.toml` — add `url = "2"` (step 7).
- `apps/api/domain_auth/clippy.toml` (new) — 60-line threshold (step 13, AC14.4).
- `apps/api/domain_auth/src/current_roles.rs` — role consts, `has_writer_or_admin`, `CurrentRoleLookup::from_env`, redacting `Debug` (step 1; RF2, RF4, RF12).
- `apps/api/domain_auth/src/service.rs` — `required_env` + `validate_config` via `OAuthConfig` (step 2), hourly purge task (step 6).
- `apps/api/domain_auth/src/oauth/mod.rs` — config/limiter built once, Extensions, `POST /oauth/session`, helper deletions, deny lint (steps 2, 5, 8).
- `apps/api/domain_auth/src/oauth/config.rs` (new) — `OAuthConfig` (step 2; R5).
- `apps/api/domain_auth/src/oauth/error.rs` (new) — `OAuthError` (step 2; RF11).
- `apps/api/domain_auth/src/oauth/session.rs` (new) — cookie parser, `session_sub`, `create_session` (step 8; R2, D1).
- `apps/api/domain_auth/src/oauth/consent_page.rs` (new) — consent HTML, escaping (step 7; R11d, RF9).
- `apps/api/domain_auth/src/oauth/authorize.rs` — preflight, safety fixes, Origin/CSRF, query-preserving redirects (steps 1, 2, 7, 8; R11, RF1, RF8, RF9).
- `apps/api/domain_auth/src/oauth/token.rs` — split, `OAuthError`, client binding, role re-check (steps 2, 6; R10c/d, RF6).
- `apps/api/domain_auth/src/oauth/register.rs` — redirect URI validation and caps, `OAuthError` (steps 2, 7; R11c).
- `apps/api/domain_auth/src/oauth/revoke.rs` — config key, logged failure, cascade (steps 2, 6; R10e, RF11).
- `apps/api/domain_auth/src/oauth/metadata.rs` — reads `OAuthConfig` (step 2; R5).
- `apps/api/domain_auth/src/oauth/rate_limit.rs` — `RateLimiter` struct, `client_key`, unit tests (step 5; R9).
- `apps/api/domain_auth/src/oauth/store.rs` — atomic consume, `client_id`, cascade, `purge_expired`, `invalidate_all`, `NewCode` (step 6; R10, RF6, RF13).
- `apps/api/domain_auth/src/oauth/migrations.rs` — `client_id` columns, `expires_at` indexes (step 6).
- `apps/api/domain_auth/tests/common/mod.rs` (new) — shared test helpers (step 4; RF7).
- `apps/api/domain_auth/tests/oauth_http.rs` — helper extraction, set-up reorder, new AC tests (steps 2, 4, 6, 7, 8).
- `apps/api/domain_auth/tests/oauth_store.rs` — `purge_expired_deletes_only_old_rows` (step 6).

API, domain_mcp
- `apps/api/domain_mcp/clippy.toml` (new) — 60-line threshold (step 13).
- `apps/api/domain_mcp/src/lib.rs` — role re-exports, deny lint, `mod config` (steps 1, 3, 9).
- `apps/api/domain_mcp/src/config.rs` (new) — `McpConfig` (step 3).
- `apps/api/domain_mcp/src/auth.rs` — delete duplicated helpers, simplify `mutations_allowed` (steps 1, 3).
- `apps/api/domain_mcp/src/routes.rs` — `McpConfig`, shared role helpers, dead code removed, `Debug` derives (steps 1, 3).
- `apps/api/domain_mcp/src/protocol.rs` — `McpConfig`, split `mcp_post` (steps 1, 3, 9).
- `apps/api/domain_mcp/src/oauth_bearer.rs` — keys/audience from `McpConfig` (step 3).
- `apps/api/domain_mcp/src/credentials.rs` — redacting `Debug` + unit test (step 1).
- `apps/api/domain_mcp/src/service.rs` — `required_env`, `validate_config` + `validate_config_requires_resource_url` (step 3).
- `apps/api/domain_mcp/tests/protocol.rs`, `apps/api/domain_mcp/tests/credentials.rs` — set-up reorder only if config snapshot requires it; no assertion change (steps 3, 9).

API, gateway
- `apps/api/gateway/src/oauth_ingress.rs` (new) — guard middleware (step 10; R3).
- `apps/api/gateway/src/main.rs` — `mod oauth_ingress`, guard layer, `into_make_service_with_connect_info`; tests `oauth_ingress_*` (AC3.1) and `required_env_is_declared_in_deployment_files` (AC6.1) in its `mod tests` (steps 10, 16).
- `apps/api/gateway/tests/mcp_mutations_fail_closed.rs` — strict message, control run, missing `MCP_RESOURCE_URL` test (step 11; R4, AC5.4). No `gateway/tests/startup_config.rs` is created.

API, domain_backup
- `apps/api/domain_backup/Cargo.toml` — dev-dependency `domain_auth` for the AC8.1 test (step 12).
- `apps/api/domain_backup/src/domain/policy.rs` — three fns `pub`, no logic change (step 10; AC3.3).
- `apps/api/domain_backup/src/infra/supabase/pg_restore.rs` — `RESTORE_CREDENTIAL_INVALIDATION` + unit test (step 12; R8, AC8.2).
- `apps/api/domain_backup/src/infra/tests/real_restore.rs` — `restore_invalidates_oauth_codes_and_tokens`, same `#[ignore]` gating as neighbours (step 12; AC8.1).

Web
- `apps/web/src/auth/oauth-handoff.ts` (new), `apps/web/src/auth/oauth-handoff.test.ts` (new) — handoff helpers and tests (step 14; AC2.4).
- `apps/web/src/app/admin/login/page.tsx`, `apps/web/src/app/admin/login/page.test.tsx` — handoff after sign-in, tests (step 14; AC2.5).
- `apps/web/src/config/runtime-config.ts` — `oauthIssuerUrl` (step 14).
- `apps/web/src/app/admin/mcp/use-mcp-credentials.ts` (new), `apps/web/src/app/admin/mcp/page.tsx`, `apps/web/src/app/admin/mcp/page.test.tsx` — hook, URL/copy, errors, tests (step 15; AC15.1-15.2).
- `apps/web/.env.example` — `PUBLIC_OAUTH_ISSUER_URL` (step 16).

Deployment
- `apps/api/.env.example` — OAuth/MCP vars (step 16).
- `deployments/docker-swarm/apps/.env.example` — API and web vars (step 16).
- `deployments/docker-swarm/apps/docker-compose.yaml` — `my-cms-api` env, web env, Traefik `api-oauth` router (step 16; AC6.3).
- `deployments/k8s/charts/my-cms-api/values.yaml`, `templates/configmap-env.yaml`, `templates/secret.yaml` — config parity (step 16; AC6.2).

Docs
- `docs/features/mcp.md` — ledger, MCP-only, rate-limit topology, restore, runbook (step 17).
- `docs/features/mcp-security-review.md` (new) — evidence pack, empty sign-off (step 17).
- `docs/features/backup-restore.md` — restore invalidation, `app_schemas` note (step 17).
- `CHANGELOG.md` — `[Unreleased]` entries (step 17).
- `.dtech-aidlc/intents/new-intent-to-full-fill-concerns-of-oaut/plan.md` — updated only if implementation deviates from this plan.

## Test approach

### Commands

- Per crate during steps: `cargo test --manifest-path apps/api/Cargo.toml -p domain_auth --lib`, `... -p domain_auth --test oauth_http -- --test-threads=1`, `... -p domain_auth --test oauth_store`, `... -p domain_mcp`, `... -p gateway oauth_ingress`, `... -p gateway required_env_is_declared_in_deployment_files`, `... -p gateway --test mcp_mutations_fail_closed`, `... -p domain_backup restore_invalidation_sql`, `... -p domain_backup restore_invalidates_oauth_codes_and_tokens -- --ignored` (only with a local Supabase stack).
- Workspace: `cargo test --manifest-path apps/api/Cargo.toml --workspace`.
- Warnings: `cargo clean --manifest-path apps/api/Cargo.toml -p domain_auth -p domain_mcp && cargo build --manifest-path apps/api/Cargo.toml -p domain_auth -p domain_mcp --message-format short` (expect 0 domain_auth/domain_mcp warnings).
- Lint bar: `cargo clippy --manifest-path apps/api/Cargo.toml -p domain_auth -p domain_mcp` (no `too_many_lines`).
- Web (steps 14, 15, 18): `cd apps/web && pnpm lint && pnpm test && pnpm build` (test count >= 206).
- Helm (step 16, optional): `helm template deployments/k8s/charts/my-cms-api`.
- `rg` checks from AC3.3, AC5.2, AC5.3, AC9.2, AC13.2, AC14.5, AC14.6, AC14.7 run in step 13 and again in step 18.

Docker-gated tests (`setup_test_space`, testcontainers) and Supabase-stack tests are reported "not run" with the reason if the environment lacks Docker/the stack; never as pass.

### Per-AC test mapping

| AC | Step | Proof |
| --- | --- | --- |
| AC1.1, AC1.2 | 17 | Read `docs/features/mcp.md` (ledger rows 1-12; MCP-only sentence) |
| AC2.1 | 8 | `session_handoff_sets_cookie_and_redirects` (oauth_http) |
| AC2.2 | 8 | `session_handoff_rejects_bad_origin_return_to_and_token` |
| AC2.3 | 8 | `authorize_with_session_cookie_shows_consent` |
| AC2.4 | 14 | `apps/web/src/auth/oauth-handoff.test.ts` |
| AC2.5 | 14 | `apps/web/src/app/admin/login/page.test.tsx` new cases |
| AC2.6 | Test stage | `live-run.md` (not Build) |
| AC3.1, AC3.2 | 10 | `CARGO test -p gateway oauth_ingress` (tests in `gateway/src/main.rs` `mod tests`); assertions on 403 + reason body |
| AC3.3 | 10 | `git diff f15a1e7 -- apps/api/domain_backup/src/domain/policy.rs` |
| AC4.1 | 11 | `gateway_process_exits_nonzero_when_mcp_mutations_enabled` with strict message |
| AC4.2 | 11 | `gateway_process_starts_without_mutations_flag` |
| AC4.3 | 3, 9 | `mutation_gate_defaults_closed_and_rejects_unapproved_configuration` unchanged |
| AC5.1 | 2, 3 | `validate_config_requires_resource_url_and_https_when_proxied` (domain_auth), `validate_config_requires_resource_url` (domain_mcp) |
| AC5.2, AC5.3 | 13 | `rg` checks |
| AC5.4 | 11 | `gateway_process_exits_nonzero_without_mcp_resource_url` (in `mcp_mutations_fail_closed.rs`) |
| AC6.1 | 16 | `required_env_is_declared_in_deployment_files` (gateway `main.rs` tests) |
| AC6.2 | 16 | `helm template` or "not run" |
| AC6.3 | 16 | Read compose file / string assertion |
| AC6.4 | Test stage | live run |
| AC7.1 | 17 | Read `CHANGELOG.md` |
| AC8.1 | 12 | `restore_invalidates_oauth_codes_and_tokens` in `domain_backup/src/infra/tests/real_restore.rs` (`--ignored`, Supabase stack) |
| AC8.2 | 12 | `restore_invalidation_sql_covers_oauth_tables_only` (pg_restore.rs unit) |
| AC8.3 | 17 | Read docs |
| AC9.1 | 5 | `CARGO test -p domain_auth --lib rate_limit` unit tests |
| AC9.2 | 5, 13 | `rg "static BUCKETS"` |
| AC9.3 | 5 | `token_and_authorize_bursts_return_429`, `register_is_public_only_and_rate_limited` unchanged |
| AC9.4 | 17 | Read docs |
| AC10.1 | 6 | `concurrent_code_exchange_succeeds_once`, `concurrent_refresh_succeeds_once` |
| AC10.2 | 6 | `refresh_requires_same_client_id` |
| AC10.3 | 6 | `refresh_denied_after_role_removed` |
| AC10.4 | 6 | `revoking_refresh_revokes_linked_access` |
| AC10.5 | 6 | `purge_expired_deletes_only_old_rows` (oauth_store) |
| AC10.6 | 7 | `consent_cookies_secure_on_https_issuer` |
| AC11.1-AC11.6 | 7 | `authorize_never_redirects_to_unregistered_uri`, `redirects_preserve_existing_query`, `register_rejects_unsafe_redirect_uris`, `consent_page_escapes_and_shows_redirect_host`, `consent_post_rejects_foreign_origin` (+ `consent_csrf_and_role_denial` unchanged), `consent_post_without_session_redirects_with_query` |
| AC12.1 | 17 | Read runbook section |
| AC12.2 | Test stage | `live-run.md` |
| AC13.1, AC13.2 | 17 | Read evidence pack; `rg -n "review passed|Security review \(passed\)" docs/features` empty |
| AC14.1 | 18 | `CARGO test --workspace` + `rg "fn <name>"` for the 19 names below |
| AC14.2 | every step | `git diff f15a1e7 -- <test dirs> \| rg '^-\s*assert'` reviewed at step 4 and 18 |
| AC14.3 | 13 | warnings build command |
| AC14.4 | 13 | clippy command |
| AC14.5-AC14.7 | 13 | `rg` checks; read `error.rs` |
| AC14.8 | 1 | `issued_credential_debug_redacts_plaintext`, `role_lookup_debug_redacts_key` |
| AC14.9 | 4 | line counts of test body and file |
| AC15.1, AC15.2 | 15 | `apps/web/src/app/admin/mcp/page.test.tsx` |
| AC16.1 | 14, 15, 18 | `pnpm lint`, `pnpm test` |
| AC16.2 | Deploy stage | CI on PR (not Build) |

### Behaviour-preserving refactor proof (RF1-RF14)

| RF | Step | Tests that must pass unchanged |
| --- | --- | --- |
| RF1 preflight | 7 | `authorize_unauthenticated_redirects_to_login`, `authorize_rejects_wrong_resource_and_missing_pkce_and_bad_redirect`, `consent_csrf_and_role_denial` |
| RF2 single role lookup | 1 | `consent_csrf_and_role_denial`, `oauth_and_legacy_bearers_work_and_revoke_blocks`, domain_mcp credentials tests |
| RF3 single resource URL | 2, 3 | `as_and_rs_metadata_match_env`, `initialize_requires_bearer_and_sends_www_authenticate` |
| RF4 role names | 1 | same as RF2; AC14.5 `rg` |
| RF5 `mcp_post` split | 9 | all `domain_mcp` protocol tests, `gotrue_jwt_is_rejected`, `http_revoke_then_mcp_is_unauthorized`, `tools_catalog_omits_image_generation` |
| RF6 `issue_pair` / `NewCode` | 6 | `code_exchange_refresh_rotate_and_logs_omit_secrets`, `token_rejects_wrong_resource` |
| RF7 test helpers | 4 | `code_exchange_refresh_rotate_and_logs_omit_secrets` same name/assertions, AC14.9 |
| RF8 dead code | 3, 7 | AC14.6 `rg`; full crate tests |
| RF9 `pct` / `html_escape` | 7 | `authorize_unauthenticated_redirects_to_login`, `consent_page_escapes_and_shows_redirect_host` |
| RF10 env snapshot | 2, 3 | all oauth_http and domain_mcp tests (set-up reorder only); AC5.3 `rg` |
| RF11 logged errors | 2, 7 | `code_exchange_refresh_rotate_and_logs_omit_secrets` (log redaction), AC14.7 |
| RF12 warnings / Debug | 1, 13 | AC14.3, AC14.8 unit tests |
| RF13 checks in SQL | 6 | `hashed_tokens_lookup_by_access_purpose_only`, `oauth_and_legacy_bearers_work_and_revoke_blocks` |
| RF14 MCP page hook | 15 | `documents oauth discovery and forbids gotrue jwt paste` + fallback issue/revoke vitest cases |

### The 19 previously named tests (AC14.1; must exist under the same name and pass)

`as_and_rs_metadata_match_env`, `register_is_public_only_and_rate_limited`, `token_and_authorize_bursts_return_429`, `authorize_unauthenticated_redirects_to_login`, `authorize_rejects_wrong_resource_and_missing_pkce_and_bad_redirect`, `consent_csrf_and_role_denial`, `code_exchange_refresh_rotate_and_logs_omit_secrets`, `token_rejects_wrong_resource`, `hashed_tokens_lookup_by_access_purpose_only`, `validate_config_fails_when_oauth_key_missing_or_short_or_reused`, `validate_config_fails_when_issuer_equals_gotrue_url`, `initialize_requires_bearer_and_sends_www_authenticate`, `gotrue_jwt_is_rejected`, `oauth_and_legacy_bearers_work_and_revoke_blocks`, `http_revoke_then_mcp_is_unauthorized`, `mutation_gate_defaults_closed_and_rejects_unapproved_configuration`, `gateway_process_exits_nonzero_when_mcp_mutations_enabled`, `tools_catalog_omits_image_generation`, vitest `documents oauth discovery and forbids gotrue jwt paste`.

The only permitted assertion removal is the `config validation failed` alternative in `gateway_process_exits_nonzero_when_mcp_mutations_enabled` (AC4.1).

### Not done in Build

Live run (`live-run.md`, AC2.6, AC6.4, AC12.2), human security sign-off (R13, Q2), CI on a PR (AC16.2), push, PR, deploy.
