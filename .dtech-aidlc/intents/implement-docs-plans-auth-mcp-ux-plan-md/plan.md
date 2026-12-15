# Plan: implement @docs/plans/auth-mcp-ux-plan.md  and @docs/plans/auth-mcp-structure-report.md

## Steps
<!-- 1. Step — what changes. Mark steps that can run in parallel. -->

Approved spec revision: `fnv1a64:65fe828cfbdccc9f:100676`. Steps follow the spec's 8 PR units in D0 order (R28, AC40). Pushing, committing and opening PRs are Deploy work and are not part of this plan.

**Build evidence rule.** The loop's Build review hashes the repository diff from `HEAD` (staged and unstaged), untracked non-ignored files and this `plan.md`, excluding `.dtech-aidlc/` and `target/`. The implementation pass must therefore leave its work in that diff.

**Working-tree rules (every step)**
- **The implementation pass makes no commits and does not move `HEAD`.** No `git commit`, `--amend`, `stash`, `reset`, `checkout`/`switch` to another branch, `rebase` or `merge`. All changes stay in the working tree on `feat/auth-mcp-ux`.
- Prefer plain file moves (`mv`, `rm`). `git mv`/`git rm` are allowed, since a staged change is still part of the diff from `HEAD`. Never leave a path whose staged content differs from its working-tree content; when in doubt, keep everything unstaged.
- Never run `git add -A`, `git add .` or `git commit -a`.
- Never touch, stage or revert `.claude/agents/dtech-aidlc-loop-manager.md` or `.claude/commands/dtech-aidlc-loop.md`. They hold the user's unrelated edits.
- Never write under `.dtech-aidlc/` except this `plan.md`. Leave the git-ignored `apps/api/domain_auth/src/oauth/.dtech-aidlc/telemetry/` untouched; it stays where it is when `src/oauth/` is emptied in unit 3.
- **Per-step gate:** run the step's proof command, read the result, and record the outcome (command, pass/fail, any deviation) in the Build report. If a step deviates from this plan, update this `plan.md` to match.
- "Worktree" parallel markers below mean independent work that can be done in any order inside the same working tree. Separate git worktrees are not used, because their changes would not be in this tree's diff.
- Rust commands run from `apps/api`. Web commands run from `apps/web`. DB-backed Rust tests need Docker, because `test_helpers` uses testcontainers.
- The 8 units and their per-step granularity are kept as a **recorded commit plan for Deploy** (see "Files touched"), so the final working-tree diff can be cut into 8 PR units later.

---

### Unit 1: STR P1 (R1, R2, R3). Gate R9.

1.1 **Public-paths compile test first (AC2).** Add `apps/api/domain_auth/tests/public_paths.rs`. It has one `#[test]` that `use`s every path marked "kept" in the spec's D2 "Public paths" table and references each item (for example `let _ = SCOPE_MCP_READ;` and `let _: fn() -> _ = OAuthConfig::from_env;`), so a removed path fails to compile. It does not cover `factory::`. Proof: `cargo test -p domain_auth --test public_paths`.

1.2 **R1: delete dead code.**
- `git rm` these files: `src/main.rs`, `src/observability.rs`, `src/domain/env.rs` (its tests go with it) and `src/domain/mod.rs`.
- Remove the `[[bin]]` block from `domain_auth/Cargo.toml`.
- Remove `pub mod domain;` and `pub mod observability;` from `lib.rs`.
- Reword the `service.rs` module doc that mentions the "stub binary".
- Reword the doc comments at `domain_media/src/observability/mod.rs:1-6` and `domain_user/src/observability/mod.rs:1-6` so they name no deleted path.

Proof: the AC3 `ls` and `grep` commands, plus `cargo build -p domain_auth -p domain_media -p domain_user`.

1.3 **R2: move the JWT middleware into `jwt.rs`.**
- Create `domain_auth/src/jwt.rs` holding the body of `lib.rs` (Supabase types, layer, middleware, `validate_supabase_token`, `extract_app_roles` and the tests) plus all of `factory.rs` (`auth_layer_from_env` and its tracing-capture tests).
- `git rm src/factory.rs`.
- Reduce `lib.rs` to `mod`/`pub mod` lines and short `pub use jwt::...;` lines, each under 100 chars.
- Change `gateway/src/main.rs:40` to `use domain_auth::auth_layer_from_env;`.

Proof: `cargo test -p domain_auth --lib jwt`, `cargo build -p gateway -p domain_posts --all-targets`, and the AC4 grep after `cargo fmt -p domain_auth`.

1.4 **R3a: one JWT-shape check.**
- Add `pub fn looks_like_jwt` to `jwt.rs`, with exactly today's semantics, and re-export it as `domain_auth::looks_like_jwt`.
- Add a unit test: `a.b.c` gives true, `mcp_a.b.c` false, `a.b` false and `a.b.c.d` false.
- Delete `fn looks_like_jwt` in `domain_mcp/src/credentials.rs` and the inline check at `oauth_bearer.rs:14`. Both call sites call `domain_auth::looks_like_jwt`.
- Add the new path to `public_paths.rs`.

Proof: `cargo test -p domain_auth --lib jwt::`, `cargo test -p domain_mcp` (`gotrue_jwt_is_rejected` stays green) and the AC5 grep lines 1-2.

1.5 **R3b: rename and split in `domain_mcp`.**
- `git mv domain_mcp/src/auth.rs domain_mcp/src/domain/policy.rs`.
- Split `credentials.rs`. Token format, hashing, `parse_plaintext` and `VerifyError` go to `domain/credential.rs`. The SQL functions `issue`, `list_for_user`, `revoke` and `verify` go to `infra/credential_store.rs`.
- `hmac_key_from_env` moves unchanged into `domain_mcp/src/config.rs`. `service.rs:52` calls the new path.
- `lib.rs` declares `pub mod domain; pub mod infra;`.
- Only the import lines change in `tests/credentials.rs` (lines 2-3, 45-46 and `hmac_key_from_env`) and in `tests/protocol.rs` (lines 14 and 364), as listed in D1.

Proof: `cargo test -p domain_mcp` and AC5 lines 3-4.

1.6 **R3c: migrations folders.**
- `git mv domain_auth/src/oauth/migrations.rs domain_auth/src/migrations/mod.rs` and add `pub mod migrations;` to `lib.rs`. The spec's `pub use crate::migrations;` cannot re-export a private module, so the root module has to be `pub`.
- In `oauth/mod.rs`, replace `pub mod migrations;` with `pub use crate::migrations;`.
- `git mv domain_mcp/src/migrations.rs domain_mcp/src/migrations/mod.rs`. Its path is unchanged.
- Migration IDs and SQL stay byte-identical.

Proof: `cargo test -p domain_auth --test oauth_store`, `cargo test -p domain_mcp` and AC5 line 5.

1.7 **Unit 1 gate (AC1, AC2, AC3, AC4, AC5, AC39).**
- Run `cargo fmt --all -- --check`.
- Run `cargo test -p domain_auth -p domain_mcp -p gateway`, then `cargo test --workspace`.
- Run `cargo clippy -p domain_auth -p domain_mcp -p gateway --all-targets`.
- Run `cargo build -p domain_mcp -p domain_backup -p gateway -p domain_posts --all-targets`.
- In `apps/web`, run `pnpm lint`.
- `git diff main -- apps/api/domain_auth/tests/oauth_http.rs apps/api/domain_mcp/tests/protocol.rs` shows import lines only.
- The AC2 `domain_auth::` diff filter outside the crate shows only the two allowed line changes.

This step changes no file unless a fix is needed. It marks the end of PR unit 1 in the commit plan.

---

### Unit 2: STR P2 (R4, R5, R6, R7). Gate R9.

2.1 **R4: verification facade.**
- Add `domain_auth/src/oauth/verify.rs` with `pub struct AccessSubject { sub, client_id, scope }` and `pub async fn verify_access_token(conn, key, token, audience, scope) -> Option<AccessSubject>`. It calls the store, logs DB errors with `tracing::warn!` and returns `None` on them (fail-closed).
- Re-export both from `lib.rs`.
- Add a DB test to `tests/oauth_store.rs`: a valid token returns `Some` with the right `sub`, `client_id` and `scope`, and a wrong audience, wrong scope or revoked token returns `None`.
- Add both names to `public_paths.rs`.

Proof: `cargo test -p domain_auth --test oauth_store --test public_paths`.

2.2 **R4: `domain_mcp` uses only the facade.** `oauth_bearer.rs` calls `domain_auth::verify_access_token(conn, &cfg.oauth.key, token, audience, domain_auth::oauth::SCOPE_MCP_READ)` and drops `use domain_auth::oauth::store`. Proof: `cargo test -p domain_mcp --test protocol`.

2.3 **R4: test-only store surface, and the store becomes `pub(crate)`.**
- In `domain_auth/Cargo.toml`, add `[features] test-support = []` and the self dev-dependency `domain_auth = { path = ".", features = ["test-support"] }`.
- Add a `[dev-dependencies]` entry `domain_auth = { path = "../domain_auth", features = ["test-support"] }` to `domain_mcp`, `domain_backup` and `gateway`.
- Add `src/testing.rs` containing only `pub use crate::oauth::store::{...}` lines: the 14 items listed in D2, including the 4-argument store `verify_access_token`. Declare it in `lib.rs` as `#[cfg(any(test, feature = "test-support"))] #[doc(hidden)] pub mod testing;`.
- `oauth/mod.rs` declares `pub(crate) mod store;`.
- Each test file changes one import line: `tests/oauth_store.rs`, `tests/oauth_http.rs:421-426` (now `store::verify_access_token` with `use domain_auth::testing as store;`), `domain_mcp/tests/protocol.rs:8` and `domain_backup/src/infra/tests/real_restore.rs:307`.
- `service.rs` `spawn_purge` keeps `crate::oauth::store`, which is in-crate.

If cargo rejects the self dev-dependency, stop and report it. Do not invent another mechanism.

Proof:
- `cargo test -p domain_auth` and `cargo test -p domain_mcp --test protocol`;
- `cargo test -p domain_backup real_restore`;
- the AC6 and AC6b greps.

2.4 **R6: one writer-or-admin check.**
- In `current_roles.rs`, add `pub enum RoleDenied { Unconfigured, Denied }` and `pub async fn current_roles_if_writer(sub) -> Result<Vec<String>, RoleDenied>`. It runs `from_env`, then `roles`, then `has_writer_or_admin`, with the same log reason codes. Re-export it from `lib.rs` and add it to `public_paths.rs`.
- Add unit tests with wiremock: an unconfigured lookup gives `Unconfigured`, writer roles give `Ok`, no role or HTTP 404 gives `Denied`.
- Replace the bodies of `authorize.rs:179 role_allowed`, `token.rs:124 current_role_allows`, `protocol.rs:105 authorize_actor` and `routes.rs:155 issue_allowed` with one call each, and keep each call site's response mapping. MCP keeps its 401 "role lookup unavailable" versus 403.
- Reviewer note 3: reword the doc comment at `domain_auth/src/oauth/config.rs:4` so it no longer contains the literal `CurrentRoleLookup::from_env`, for example "the role lookup reads its own env per call (R5 exception 1)".

Proof:
- `cargo test -p domain_auth --lib current_roles`;
- `cargo test -p domain_auth --test oauth_http`, including `consent_csrf_and_role_denial` and `refresh_denied_after_role_removed`;
- `cargo test -p domain_mcp --test protocol`;
- the AC8 grep, which should match only inside `current_roles_if_writer`.

2.5 **R5: `domain_posts::commands`.** *[parallel: independent of 2.1-2.4 and 2.6-2.7. It can be done in any order within unit 2.]*
- Add `apps/api/domain_posts/src/commands.rs` (`pub mod commands;` in `domain_posts/src/lib.rs`). It re-exports the 7 operations, their traits, the 4 request types and `AppError`.
- `domain_mcp/src/tools.rs:1-17` imports only `domain_posts::commands::*`.
- Add the bullet to `docs/architecture/software-architecture.md` under "Data and integration boundaries".

Proof: `cargo test -p domain_mcp`, `cargo build -p domain_posts`, and the AC7 greps.

2.6 **R7 for `domain_mcp`: config reads env once.**
- In `config.rs`, add `McpConfig::from_lookup(lookup)`:
  - it reads `MCP_CREDENTIAL_HMAC_KEY` with the three rules and the exact messages from today's `hmac_key_from_env`, compared against `SUPABASE_JWT_SECRET`;
  - it adds `mutations_enabled: bool`, parsed once with `mutation_policy`;
  - an invalid flag is an error;
  - `from_env` wraps it with `std::env::var`;
  - `hmac_key_from_env()` stays as a thin `pub fn` over the same logic.
- Add `pub fn check_required_env(names) -> Result<(), &'static str>` in `config.rs`, which holds the presence loop from `service.rs:40`.
- `DomainMcpService::validate_config` becomes:
  - `check_required_env(self.required_env())`, with an `Err` mapped to `DomainConfigError::MissingEnv(var)`;
  - then `McpConfig::from_env().map(drop)`, with an error mapped to `InvalidConfig`.
- Reviewer note 4:
  - delete the separate `hmac_key_from_env()` call (`service.rs:52`), the `OAuthConfig::from_env` call (`service.rs:54`) and the inline `MCP_MUTATIONS_ENABLED` read;
  - `McpConfig::from_env` already covers them;
  - the existing `validate_config_requires_resource_url` test must still see `MissingEnv("MCP_RESOURCE_URL")`, and `InvalidConfig` containing `MCP_RESOURCE_URL` for proxied http, unchanged.
- `protocol.rs:165` passes `cfg.mutations_enabled`. Delete `mutations_allowed()` from `domain/policy.rs`.
- Add unit tests for `from_lookup`: hmac missing, blank and equal to the JWT secret, each with its message; flag unset, `false`, `true` and `bogus`.

Proof: `cargo test -p domain_mcp` (the mutation-flag tests in `protocol.rs` and the service test) and the `domain_mcp` half of the AC9 greps.

2.7 **R7 for `domain_auth`: env only in config.**
- Fold the body of `oauth_key_from_env` into `OAuthConfig::from_lookup`. A thin `pub fn oauth_key_from_env` wrapper lives in `oauth/config.rs`, and `oauth_secrets.rs` re-exports it so the path is kept.
- Move the presence loop at `domain_auth/src/service.rs:48` into `oauth/config.rs` as the same `check_required_env` shape, still mapped to `MissingEnv(var)`.
- `auth_layer_from_env` in `jwt.rs` reads env through one private helper.

Proof: `cargo test -p domain_auth` (service tests, `oauth_secrets` tests, `public_paths`) and the `domain_auth` half of the AC9 grep. The only allowed matches are `oauth/config.rs`, `CurrentRoleLookup::from_env` and the single `jwt.rs` helper.

2.8 **Unit 2 gate (AC1, AC2, AC6, AC6b, AC7, AC8, AC9, AC39).** Run the same commands as 1.7, plus `cargo test -p domain_backup real_restore`. The AC2 diff filter shows only the `verify_access_token` and `current_roles_if_writer` switches in `domain_mcp`. This is the end of PR unit 2.

---

### Unit 3: STR P3 (R8). Gate R9. A focused security review follows; Deploy handles it.

3.1 **`domain_auth` domain and infra split.** Use `git mv` wherever a file moves whole, so history is kept.
- `oauth/config.rs` becomes `domain/config.rs`, together with the `SCOPE_*`/`*_TTL_SECS` constants and `oauth_key_from_env`.
- `oauth_secrets.rs` body becomes `domain/secrets.rs`.
- The role constants, `has_writer_or_admin`, `RoleDenied` and `current_roles_if_writer` go to `domain/roles.rs`.
- `CurrentRoleLookup` goes to `infra/role_lookup.rs`.
- `OAuthError` goes to `domain/error.rs` without axum. Its `IntoResponse` impl goes to `api/oauth/error.rs`.
- `oauth/store.rs` becomes `infra/oauth_store.rs`, `pub(crate)`.
- The facade files contain `pub use` lines only:
  - `src/oauth.rs`: `OAuthConfig`, `OAuthConfigError`, the constants and `migrations`;
  - `src/current_roles.rs` and `src/oauth_secrets.rs`;
  - `src/testing.rs`, pointing at `crate::infra::oauth_store`.

Proof: `cargo test -p domain_auth --test public_paths --test oauth_store` and `cargo build -p domain_mcp -p domain_backup -p gateway --all-targets`.

3.2 **`domain_auth` handlers and api split.**
- `handlers/oauth/` holds the business rules with plain types and `Result<_, OAuthError>`, and no axum:
  - `authorize.rs`: `issue_code`, preflight rules;
  - `token.rs`: `exchange_code` (PKCE and single use), `rotate_refresh`;
  - `register.rs`: validation;
  - `revoke.rs`;
  - `verify.rs`: the facade from 2.1.
- `api/oauth/` holds the thin adapters (extract, rate-limit, call, map) for `authorize`, `token`, `register`, `revoke`, `session` and `metadata`, plus `consent_page.rs`, `rate_limit.rs`, `error.rs` and `mod.rs` (routes, `with_config`, `registrations`).
- `src/oauth/` ends up with no tracked files.

Proof: `cargo test -p domain_auth --test oauth_http` with expectations unchanged, and `grep -rln axum apps/api/domain_auth/src/handlers`, which must print nothing.

3.3 **Handler unit tests (AC10).** These go in the `#[cfg(test)]` module of `handlers/oauth/token.rs`. They use `test_helpers::setup_test_space`, run migrations and use no `Router` or `oneshot`:
- a wrong `code_verifier` gives `InvalidGrant`;
- a code reused gives `InvalidGrant`;
- a refresh reused gives `InvalidGrant`;
- a refresh with another `client_id` gives `InvalidGrant`.

Proof: `cargo test -p domain_auth handlers::oauth::token`, with 4 tests passing.

3.4 **`domain_mcp` split.** *[parallel with 3.1-3.3 (any order in the same tree): different crate, and it depends only on kept `domain_auth` paths.]*
- `protocol.rs` becomes `api/mcp.rs` (transport). `routes.rs` becomes `api/credentials.rs` (REST adapters and registrations).
- `handlers/` gets `bearer.rs` (from `oauth_bearer.rs`), `credentials.rs` (issue, list and revoke rules) and `tools.rs`.
- `config.rs` becomes `domain/config.rs`.
- Test import lines change as listed in D1: `domain_mcp::domain::config::*`, `api::mcp::mcp_post` and `handlers::tools::catalog`.

Proof: `cargo test -p domain_mcp` and `grep -rln axum apps/api/domain_mcp/src/handlers`, which must print nothing.

3.5 **Unit 3 gate (AC1, AC2, AC4, AC9 with post-P3 paths, AC10, AC39).**
- Run the commands from 1.7.
- The AC10 directory check covers `api/`, `handlers/`, `domain/`, `infra/` and `migrations/` in both crates.
- Produce `git diff -M main -- apps/api/domain_auth/src apps/api/domain_mcp/src --stat` and a rename-aware logic diff of the PKCE, single-use and rotation code for the security reviewer. The review itself is not run here.

This is the end of PR unit 3.

---

### Unit 4: UX P1 (R10-R16). Gate R16. A security review of S4 follows; Deploy handles it.

4.1 **Page shell, written test-first (`api/oauth/consent_page.rs`).**
- Add one `const CSS` and a `shell(status, title, body) -> Response` that always sets these headers:
  - `Content-Type: text/html; charset=utf-8`;
  - `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'`;
  - `X-Frame-Options: DENY`.
- `ErrorKind` holds the six variants with the UX table's exact copy, status, action and the "Reference: {code} · {status}" line. Add `error_page`, `granted_html` and `consent_html` (escaped).
- Write unit tests first in `consent_page.rs`:
  - the headers are present and there is no `form-action`;
  - `<script>` in a name is escaped;
  - each kind gets its status and title;
  - no action href is ever built from `redirect_uri`.

Proof: `cargo test -p domain_auth --lib consent_page`.

4.2 **One mutations-flag definition.**
- Move the `mutation_policy` parser into `domain_auth::domain::config`, re-exported through the `oauth` facade.
- `OAuthConfig` gains `mutations_enabled`, parsed in `from_lookup`.
- `domain_mcp`'s `domain/policy.rs` keeps `pub use` of it, so the `tests/protocol.rs` import still resolves, and `McpConfig` uses it.

Proof: the config unit tests and `cargo test -p domain_mcp --test protocol`, where the mutation tests stay green.

4.3 **Error routing (S5).**
- In `api/oauth/authorize.rs`, `page()`/`too_many()` become `error_page`:
  - an unknown client or a mismatched redirect gives `InvalidLink`;
  - a role denial gives `NoAccess`;
  - a foreign Origin or bad CSRF gives `PageExpired`;
  - a server error gives `ServerError`.
- In `api/oauth/session.rs`:
  - origin gives `PageExpired`;
  - a bad `return_to` gives `InvalidLink`;
  - a bad token gives `SignInExpired`;
  - a 429 gives `TooMany`.
- Status codes stay the same, and `redirect_error` stays a redirect.
- Add tests to `oauth_http.rs` for each AC16 row, plus the CSP/XFO assertions of AC16b on each error page. The forced store error for the 500 drops the `oauth_codes` table in that test's own DB before the Allow POST. Add a helper that sweeps every `/oauth/authorize` and `/oauth/session` response and asserts no `text/plain`.

Proof: `cargo test -p domain_auth --test oauth_http`.

4.4 **Consent page (S3).**
- `session_sub` returns `(sub, email)`, and `Preflight.email` is added.
- `consent_html` renders the name with "not verified", the redirect host, "Signed in as" with a "Not you?" link to `{login_url}?from=/oauth/authorize?{query}&switch=1`, the plain-language rows ("Create and edit drafts" only when `mutations_enabled`), and `<details>` "Technical details". Hidden fields, the CSRF cookie and the Origin check stay unchanged.
- Add the AC14 test with `MCP_MUTATIONS_ENABLED` unset and set to `true`, and the AC16b headers on the consent page.

Proof: `cargo test -p domain_auth --test oauth_http consent`.

4.5 **Client name on the login redirect (S1a, server half).**
- `login_redirect` appends `&client_name=<urlencoded, chars().take(100)>` outside `from`.
- The first-party exclusion is added in 6.3, when `first_party` exists. Until then every client is third-party.
- Add the AC11 server tests: a `<script>x</script>` name, and a 150-char name inserted into the DB directly.

Proof: `cargo test -p domain_auth --test oauth_http client_name`.

4.6 **Access-granted page (S4).**
- On `decision == "allow"`, `authorize_post` returns `granted_html(name, forward_url)` with status 200. The forward URL is what `redirect_with` builds today, HTML-escaped into the meta refresh and the "Return to app now" link.
- The response carries `Cache-Control: no-store` and `Referrer-Policy: no-referrer`, and still clears the `oauth_session` cookie.
- Deny stays a 307 with `access_denied`.
- In `oauth_http.rs`, add a helper `forward_url_from_granted(body)`. Switch only the post-Allow `Location` reads (for example `code_exchange_refresh_rotate_and_logs_omit_secrets` and `redirects_preserve_existing_query`) to that helper.
- Add the AC15 tests (allow page, single redeem, deny 307) and the AC16b check that the S4 forward URL targets the registered `redirect_uri`.

Proof: `cargo test -p domain_auth --test oauth_http` and `cargo test -p domain_mcp --test protocol`, if any of its flows read the Allow redirect.

4.7 **Login page S1a, S1b and S2 (web).** *[parallel with 4.1-4.6: web only. The server contract it needs is just `client_name` on the URL.]*
- In OAuth mode with a non-`cms-admin` `client_id`, `apps/web/src/app/admin/login/page.tsx` shows:
  - the title "Connect an app to My CMS";
  - the stepper Sign in / Review / Done;
  - the app card: `client_name` as React text, truncated to 100, with the "not verified" badge.
- S1b shows "Continue as {email}" with the form hidden. "Use another account", or `switch=1` on load, calls `auth.signOut()` and then shows S1a.
- The `handingOff` state renders S2: "Taking you to the permission review…", every control disabled, and "Stuck here? Try again".
- Nothing auto-submits.
- Add tests to `page.test.tsx` for the AC11 web half, AC12 and AC13.

Proof: `pnpm test src/app/admin/login`.

4.8 **Unit 4 gate (AC11-AC17, AC39).**
- Run `cargo test -p domain_auth -p domain_mcp -p gateway` and the `clippy` command from 1.7.
- In `apps/web`, run `pnpm lint` and `pnpm test`.
- AC17 diff review on `oauth_http.rs`: the CSRF, Origin, PKCE, single-use, rotation and role re-check assertions are unchanged, and only post-Allow `Location` reads changed. `git diff main..HEAD -- apps/api/domain_auth/src | grep -E 'ACCESS_TTL_SECS|REFRESH_TTL_SECS|CODE_TTL_SECS'` shows no value change.

This is the end of PR unit 4.

---

### Unit 5: UX P2 (R17-R19). Gate R16. A security review of the grants API follows; Deploy handles it.

5.1 **Migration M1.** Add `OauthGrantsMigration` in `domain_auth/src/migrations/`, appended to the OAuth `run` sequence. It runs the spec's SQL with `IF NOT EXISTS`, and its `down` drops the columns and indexes. Add a test to `tests/oauth_store.rs`: run migrations twice (idempotent), then check the columns exist through `information_schema`. Proof: `cargo test -p domain_auth --test oauth_store`.

5.2 **Store and facade.**
- `insert_refresh` writes `granted_at`: `NOW()` on a code exchange, and the consumed row's value on rotation. `consume_refresh` returns it.
- Add `list_grants`, `revoke_grant` (refusing `first_party`, returning the row count) and `touch_last_used` (at most one write per 60 s), with the spec's SQL.
- The facade `verify_access_token` calls `touch_last_used` after a hit, and a failure only logs.
- `testing.rs` adds `list_grants`, `revoke_grant` and `touch_last_used`.
- Add store tests to `tests/oauth_store.rs`: first-party is excluded, rotated rows don't duplicate, and an expired grant gives `active=false`.

Proof: `cargo test -p domain_auth --test oauth_store`.

5.3 **Grants API.**
- Add `handlers/oauth/grants.rs` (plain types) and `api/oauth/grants.rs`, as a second `RouteRegistration { mount: Mount::Protected, prefix: "/oauth", router: with_config(...) }`:
  - `GET /oauth/grants` returns 200 with the list for `actor.user_id`;
  - `DELETE /oauth/grants/{client_id}` returns 204, or 404 when no row changed.
- Add `apps/api/domain_auth/tests/oauth_grants.rs` with Postgres and wiremock, covering AC19, AC20 and AC21. The test app mounts the Protected router behind `SupabaseAuthLayer` with test-minted JWTs, the same way the gateway does until unit 8.
- For the `/mcp` halves (AC20 401 after revoke, AC21 `last_used_at` after an MCP call), add `domain_mcp` as a dev-dependency of `domain_auth`. Cargo allows dev-dependency cycles for integration tests. If that fails to build, stop and report it, because the fallback moves those asserts into `domain_mcp/tests/` and that deviates from the spec's file name.

Proof: `cargo test -p domain_auth --test oauth_grants`.

5.4 **MCP credentials `created_at`.** `domain_mcp`'s `ListedBody` adds `created_at`, which is additive. Assert the field in the existing credentials-list test in `domain_mcp/tests/protocol.rs`; this unit is outside R9's STR freeze. Proof: `cargo test -p domain_mcp --test protocol`.

5.5 **`/admin/mcp` page (web).** *[parallel with 5.1-5.4 once the JSON shape `[{client_id, name, connected_at, last_used_at, status}]` is fixed. That shape is in the spec.]*
- Add `apps/web/src/app/admin/mcp/use-oauth-grants.ts` (list and delete).
- `use-mcp-credentials.ts` reads `created_at`.
- `page.tsx` has three blocks:
  - Connect: Copy, `<ol>` with 3 items, closed `<details>` "Technical details" that contains the former Upgrade-note text;
  - Connected apps: Revoke/Remove opens an alert dialog with Cancel focused first; there are loading, empty and error states; "—" for a null connected value and "Never" for a null last-used value;
  - Fallback credentials: closed `<details>` with a badge, created date and expiry date.
- Add tests to `page.test.tsx`: AC18, a test that DELETE is called only after confirm and that Cancel has focus, and the empty and error states.

Proof: `pnpm test src/app/admin/mcp`.

5.6 **Unit 5 gate (AC18-AC21, R16, AC39).** Run the commands from 4.8, plus `cargo test -p domain_auth --test oauth_grants`. This is the end of PR unit 5.

---

### Unit 6: UX P3 step 1, backend (R20, R21, R22, R26, `ADMIN_AUTH_MODE`, `GET /oauth/me`). Gate R27 in both modes. A security review follows.

6.1 **Config.** In `domain/config.rs`:
- `api_resource_url` comes from `CMS_API_RESOURCE_URL`, defaults to `OAUTH_ISSUER`, needs https when proxied, and must differ from `MCP_RESOURCE_URL`. It is not added to `required_env`.
- `web_origin` is `login_origin` moved here from `session.rs`.
- Add `SCOPE_CMS_API = "cms:api"`, re-exported through the facade. It is not advertised in `/mcp` metadata.

Add unit tests for the default, equal-to-MCP rejected and http-when-proxied rejected cases, and for `web_origin` with relative and absolute login URLs. Proof: `cargo test -p domain_auth --lib domain::config`.

6.2 **First-party client.**
- Add `infra/oauth_store.rs` `ensure_first_party_client(conn, cfg)` with the spec's upsert. Call it from `DomainAuthService::startup_health` and from the test harness `tests/common/mod.rs`, and add it to `testing.rs`.
- `insert_client` never writes `first_party`.
- Add tests to `oauth_http.rs` for AC22: a DCR request with `"first_party":true` still gets consent and its row is false; the `cms-admin` row is correct; another `redirect_uri` gives the 400 "This link isn't valid".

Proof: `cargo test -p domain_auth --test oauth_http first_party`.

6.3 **Authorize and token rules.**
- `handlers/oauth/authorize.rs` `validate` becomes client-aware:
  - third-party clients keep today's rules exactly;
  - first-party accepts an empty or `api_resource_url` resource and an empty or `cms:api` scope, and stores the API resource and scope.
- `authorize_get`: a first-party client gets `issue_code` with a 307 and no consent or CSRF cookie. `authorize_post` for first-party redirects immediately.
- `login_redirect` skips `client_name` for first-party.
- In `handlers/oauth/token.rs`, `issue_from_code` checks resource membership and equality, and `issue_pair` defaults the scope by resource.
- Add tests to `oauth_http.rs`:
  - AC23;
  - AC15 bullet 3 (`cms-admin` never gets S4);
  - AC24 bullet 3 (third-party asks for the API resource and gets `invalid_target`);
  - AC33 (b) `banned_until` future and (c) `deleted_at` set, each giving `invalid_grant` on refresh;
  - AC35 server half (revoked `cms-admin` refresh gives `invalid_grant`).

Proof: `cargo test -p domain_auth --test oauth_http` and `cargo test -p domain_auth handlers::`.

6.4 **Role identity and cache.**
- `infra/role_lookup.rs` gets `CurrentRoleLookup::identity(sub) -> Option<CurrentIdentity { roles, email }>`, and `roles()` delegates to it.
- `RoleCache { ttl, map }` gets `new(Duration)`, `production()` (30 s) and `get_or_lookup`. It caches only positive results and carries the spec's `ponytail:` ceiling comment.
- Write the unit tests first with wiremock:
  - with a 200 ms TTL, a hit is served while the wiremock answer changes, and it re-checks after the TTL;
  - a denial is never cached;
  - `production().ttl == Duration::from_secs(30)`.

Proof: `cargo test -p domain_auth --lib infra::role_lookup`.

6.5 **`CmsTokenLayer` (`api/cms_token_layer.rs`), written test-first.**
- Re-export it from `lib.rs`. The constructor matches the spec.
- The steps follow D6 1-5:
  - only the Bearer header is read, never a cookie;
  - `crate::looks_like_jwt` sends the token to the legacy `SupabaseAuthMiddleware` logic only when `legacy_jwt` is `Some`, and otherwise answers 401;
  - other tokens go to `verify_access_token(.., api_resource_url, "cms:api")`;
  - then the cache lookup, which gives 503, 403 or the required-roles intersection;
  - finally the `AuthenticatedActor` is inserted.
- Add unit tests with a tiny inner `tower::service_fn` and Postgres:
  - a missing header gives 401 with the exact body;
  - a JWT with `legacy_jwt: None` gives 401;
  - a JWT with legacy and admin claims passes;
  - an unknown token gives 401 `invalid token`;
  - an MCP-audience token gives 401 (AC24 bullet 1, layer half);
  - an unconfigured lookup gives 503;
  - no role gives 403;
  - writer on an admin-only layer gives 403;
  - ok gives an actor with email and roles.

Proof: `cargo test -p domain_auth --lib api::cms_token_layer` and `grep -rn Cookie apps/api/domain_auth/src/api/cms_token_layer.rs`, which must print nothing (AC39).

6.6 **`GET /oauth/me`.**
- Add `api/oauth/me.rs` on the Protected registration from 5.3. It returns `{sub, email, roles}` from `AuthenticatedActor`.
- Add tests to `tests/oauth_grants.rs`: the shape for a writer, and 401 with no token.
- Add AC24 bullet 2 to `tests/oauth_grants.rs`, which already has a `domain_mcp` app: a `cms-admin` API token on `/mcp` gives 401.

Proof: `cargo test -p domain_auth --test oauth_grants`.

6.7 **Conditional CORS (R26).**
- Add `tower-http = { version = <same as gateway>, features = ["cors"] }` to `domain_auth/Cargo.toml`.
- In `api/oauth/mod.rs`, when `web_origin != issuer_origin`, put a `CorsLayer` (exact origin, POST, `Content-Type`, no credentials) on `/oauth/token` and `/oauth/revoke` only.
- Add the AC27 tests to `oauth_http.rs`: the cross-origin allowed origin, an OPTIONS preflight, an evil origin with no ACAO, and same-origin with no `Access-Control-*` header.

Proof: `cargo test -p domain_auth --test oauth_http cors`.

6.8 **Gateway mode switch.**
- In `compose_routers_with_limits`, read `ADMIN_AUTH_MODE` once: unset or `both` means both, `oauth` means oauth, and anything else gives `DomainConfigError::InvalidConfig`.
- Build one `Arc<RoleCache>` and two `CmsTokenLayer`s with the role lists copied verbatim from `main.rs:389-397`.
- `legacy_jwt` comes from the same env as `auth_layer_from_env` in `both` mode, and is `None` in `oauth` mode.
- The backup ingress order stays timeout, then header limit, then auth.
- Add `wiremock` to the gateway's dev-dependencies.
- Gateway tests:
  - every existing test passes unchanged, with `ADMIN_AUTH_MODE` unset;
  - a new test reruns the representative ts03, ts07 and ts55 auth paths under `ADMIN_AUTH_MODE=both`, using the existing `ENV_LOCK`;
  - `bogus` gives `InvalidConfig`;
  - in `both` mode a CMS API token is accepted (AC28);
  - in `oauth` mode, writer gets 200 on protected, 403 on admin and 403 on backup (AC25);
  - an MCP-audience token on protected gives 401 (AC24 bullet 1);
  - the cache test from AC26, gateway half.
- CMS tokens are minted through `domain_auth::testing`, with Postgres and wiremock.

Proof: `cargo test -p gateway`.

6.9 **Env examples.** Add commented optional `CMS_API_RESOURCE_URL=` and `ADMIN_AUTH_MODE=both` next to `MCP_RESOURCE_URL` in `apps/api/.env.example` and `deployments/docker-swarm/apps/.env.example`. Unit 8 removes `ADMIN_AUTH_MODE` again. Proof: the review in step 6.10.

6.10 **Unit 6 gate (AC15 bullet 3, AC22-AC28, AC33 server cases, AC35 server half, AC8, AC39).**
- Run `cargo test --workspace`, the `clippy` command from 1.7, and `pnpm lint` in `apps/web`.
- The AC8 grep now matches only `current_roles_if_writer` and the `RoleCache` lookup.

This is the end of PR unit 6.

---

### Unit 7: UX P3 step 2, web (R23, R24, R25). Gate: web tests plus S-12, S-17 and S-18.

*[7.1-7.4 are independent of unit 6's code: all of them mock `fetch` and depend only on the spec's API contract (token response, `/oauth/me` shape, 401/403 bodies). They are still done after unit 6 in this tree, so the D0 order holds.]*

7.1 **`apps/web/src/auth/admin-oauth.ts` core.**
- PKCE through `crypto.getRandomValues` and `crypto.subtle`.
- `beginSignIn(returnTo)`: `returnTo` must start with `/admin` and not `//`. It stores `cms_admin_pkce`, builds the authorize URL from `oauthHandoffBase()` and navigates.
- **`redeemCode(code, verifier)`** does no storing: it POSTs `/oauth/token` and returns the pair. `exchangeCode(code, state)` checks the `cms_admin_pkce` state, calls `redeemCode` and then `storeTokens` (reviewer note 1).
- Token store: access token in memory, refresh token in `sessionStorage['cms_admin_refresh']`.
- `getCmsAccessToken`, single-flight `refresh()`, and a silent timer at `expires_in − 60 s`.
- `cmsFetch`: on a 401 it refreshes once and retries once. A 403 with `Insufficient permissions` emits `access-changed`.
- `signOut()`: revoke, GoTrue `signOut`, clear, then navigate to `/admin/login?signed_out=1`.
- A small event emitter.
- Tests in `admin-oauth.test.ts`:
  - AC29 bullet 1 (URL, 43-char challenge, `returnTo`);
  - AC31 (timer at about 60 s with fake timers, 401 retry once, concurrent 401s give one `/oauth/token`);
  - AC34 (emit `access-changed`);
  - the sign-out sequence part of AC35.

Proof: `pnpm test src/auth/admin-oauth`.

7.2 **Re-authorization in `admin-oauth.ts` (D7 S8, reviewer notes 1 and 2).**
- `startReauth({ switchAccount })` stores `cms_admin_reauth = {verifier, state: 'r.'+b64url(16), sub: <last /oauth/me sub>}` and listens on `BroadcastChannel('cms-admin-auth')`.
- The pop-up URL:
  - normal: the authorize URL;
  - `switchAccount: true`, used by "Sign in again" in "That's a different account": `/admin/login?from=<encodeURIComponent('/oauth/authorize?...state=r.…')>&switch=1`, so the login page signs GoTrue out and shows S1a.
- `window.open(url, 'cms-reauth', 'popup,width=480,height=640')`. A `null` return emits `popup-blocked` with the same URL for the new-tab link.
- When a message matches `{type:'cms-admin-callback', state === pending.state}`:
  - **read `pending.verifier`/`pending.sub` first**, then clear `cms_admin_reauth`;
  - call `redeemCode`, which stores nothing, and post `cms-admin-reauth-done`;
  - `GET /oauth/me` with the new access token only.
- The outcome of that check:
  - the same `sub` gives `storeTokens` and the timer, and emits `reauth-done`;
  - a different `sub` POSTs `/oauth/revoke` with the new refresh token, stores nothing and emits `wrong-account {newEmail, oldEmail}`;
  - **401, 403 or a network error from `/oauth/me`** discards the pair and emits `expired`.
- A non-matching `state` is ignored.
- Tests in `admin-oauth.test.ts`, with fake `BroadcastChannel` and `window.open`:
  - the AC32 channel, same-sub, different-sub and ignored-state bullets;
  - "no API call with new token other than `/oauth/me`", and no timer scheduled for discarded tokens;
  - **a `switchAccount` test**: `window.open` gets a URL with path `/admin/login`, `switch=1`, and `from` decoding to `/oauth/authorize?...client_id=cms-admin...` whose `state` equals `cms_admin_reauth.state`;
  - **a `/oauth/me` 403 test** giving `expired` with nothing stored.

Proof: `pnpm test src/auth/admin-oauth`.

7.3 **`apps/web/src/auth/SessionModal.tsx`.**
- A dialog with `aria-modal`, a focus trap and no Esc.
- States:
  - Expired;
  - Waiting, with "Finish signing in in the other window or tab" and "Open the window again";
  - PopupBlocked: "Try again", plus an `<a href={pendingUrl} target="_blank" rel="noopener">` "Open sign-in in a new tab";
  - WrongAccount: "Sign in again" with `startReauth({switchAccount:true})`, and "Sign out" with a description saying unsaved changes are lost;
  - AccessChanged: "Go to dashboard" and "Sign out".
- Tests in `SessionModal.test.tsx`:
  - the AC32 pop-up-blocked bullets, where no control targets the current tab;
  - Esc does not close;
  - WrongAccount copy and its actions;
  - AccessChanged actions.

Proof: `pnpm test src/auth/SessionModal`.

7.4 **Callback page S7 (`apps/web/src/app/admin/auth/callback/page.tsx`).**
- Route it in `App.tsx` outside `ProtectedRoute`.
- For an `r.` state, the page:
  - broadcasts the code and state;
  - runs `history.replaceState`;
  - waits 5 s for `reauth-done`, then calls `window.close()` when `window.name === 'cms-reauth'` or shows "You're signed in again";
  - on timeout, shows "We couldn't find the tab…" with "Open the admin here".
- It never redeems.
- Otherwise it runs `exchangeCode`, then `navigate(returnTo)`.
- Errors:
  - a state mismatch, `invalid_grant` or `error=` shows "Sign-in link expired" with "Start again";
  - a network error or 5xx shows "Can't reach the server" with "Retry";
  - nothing is stored on any error.
- Tests in `page.test.tsx`: AC30, the AC32 callback bullets and the AC29 callback bullet (refresh stored, access token not in storage, navigate).

Proof: `pnpm test src/app/admin/auth/callback`.

7.5 **`AuthContext.tsx` and `ProtectedRoute.tsx`.**
- `AuthContext` is the only token source:
  - on load it uses the in-memory token, otherwise `refresh()`, otherwise unauthenticated;
  - `user`/`userInfo` come from `/oauth/me`, with the same field names;
  - it subscribes to `expired`, `access-changed`, `popup-blocked`, `wrong-account` and `reauth-done`, and renders `SessionModal` over the children.
- `ProtectedRoute` waits for the token, and calls `beginSignIn(pathname+search)` when unauthenticated.
- Add tests in `AuthContext.test.tsx` and `ProtectedRoute.test.tsx`:
  - AC29 bullets 1 and 3: render `/admin/posts` and navigate to authorize; no consent route;
  - AC32 bullet 1: an editor input with typed text survives a 400 refresh, the modal appears, and `window.location` is unchanged;
  - the full success path keeps the text.

Proof: `pnpm test src/auth`.

7.6 **Login page admin variant and sign-out card.**
- With no OAuth `from`, `/admin/login` calls `beginSignIn(from)`.
- `signed_out=1` shows the "Signed out" card.
- A `from` with `client_id=cms-admin` gives the admin variant: "Sign in to My CMS", the stepper Sign in · Verify access · Open admin, and no app card.
- Add tests to `login/page.test.tsx`: the AC35 web half (signed-out card, then an OAuth `from` with no GoTrue session gives S1a and no "Continue as") and the admin variant.

Proof: `pnpm test src/app/admin/login`.

7.7 **Token consumers and role reads.**
- `infrastructure/utilities.auth.ts`, `infrastructure/graphQL/graphql-client.ts` and `config/api.config.ts` (`authenticatedFetch`) use `getCmsAccessToken`/`cmsFetch`. `createAuthHeaders` is unchanged.
- `admin-only-route.tsx`, `left-menu.tsx` and `app/admin/mcp/page.tsx` read `userInfo.roles`.
- Update `admin-only-route.test.tsx`, `left-menu.test.tsx`, `mcp/page.test.tsx` and `App.test.tsx` mocks to match.

Proof: `pnpm test` and the AC36 grep.

7.8 **Unit 7 gate (AC29-AC32, AC34, AC35 web, AC36).**
- In `apps/web`, run `pnpm lint`, `pnpm test` and `pnpm build`.
- Run `grep -rn "auth.getSession\|refreshSession\|app_metadata" apps/web/src --include=*.ts --include=*.tsx | grep -v '\.test\.'`. It may match only `login/page.tsx` and `supabase-debug-menu.tsx`.
- Manual S-12, S-17 and S-18 checks against a deployed unit 6 belong to Test.

This is the end of PR unit 7.

---

### Unit 8: UX P3 step 3 (R27). Gate S-20.

8.1 **Convert the gateway tests to CMS tokens, before the flip.**
- In `gateway/src/main.rs` tests (around 1132) and `gateway/tests/mcp_mutations_fail_closed.rs`, replace `mint_token`/`admin_token`/`bearer` with CMS tokens from `domain_auth::testing::{insert_access, insert_refresh, TokenGrant}`, plus a test Postgres and a wiremock role lookup (pattern in `domain_mcp/tests/protocol.rs:119-132`).
- Add `gotrue_jwt_gets_401_on_protected_and_admin` (AC37 bullet 1). It is expected to fail until 8.2, so 8.1 and 8.2 are done back to back and proved together: run `cargo test -p gateway` after 8.2, not between them. No `#[ignore]` is used.

Proof: `cargo test -p gateway`.

8.2 **Flip.**
- Delete the `ADMIN_AUTH_MODE` parsing in the gateway and remove `use domain_auth::auth_layer_from_env`.
- Remove the `legacy_jwt` parameter and branch from `CmsTokenLayer` and its tests.
- Delete `auth_layer_from_env`, its env helper, its tracing-capture tests and its `pub use`.
- Keep `SupabaseAuthConfig`, `SupabaseClaims`, `validate_supabase_token`, `SupabaseAuthLayer` and `SupabaseAuthMiddleware`, with a doc comment saying "not mounted by the gateway".

Proof:
- `cargo test -p gateway -p domain_auth -p domain_posts`, which keeps the graphql tests that use `SupabaseAuthLayer`;
- the AC37 greps;
- AC9: no `jwt.rs` env reader remains.

8.3 **Docs and config.**
- Remove `ADMIN_AUTH_MODE` from `apps/api/.env.example` and `deployments/docker-swarm/apps/.env.example`.
- In `docs/architecture/software-architecture.md`:
  - change the flowchart label to "authorization server + CMS token layer";
  - update the backend-composition row and the route model (live role lookup, ≤ 30 s cache, two audiences);
  - add an "Admin sign-in" subsection that links §6.2.
- `docs/features/mcp.md`: add Connected apps and the S4 page.
- `docs/postman_collection/D Tech - My Cms.postman_collection.json`: add `GET /oauth/grants`, `DELETE /oauth/grants/{client_id}` and `GET /oauth/me`.

Proof:
- `grep -rn ADMIN_AUTH_MODE apps/ deployments/` prints nothing;
- `grep -n "Supabase JWT layer" docs/architecture/software-architecture.md` prints nothing;
- the collection parses with `node -e "JSON.parse(require('fs').readFileSync(process.argv[1]))" "docs/postman_collection/D Tech - My Cms.postman_collection.json"`.

8.4 **Unit 8 gate (AC37, AC38, AC39, AC40).**
- Run `cargo test --workspace` and `cargo clippy --workspace --all-targets`.
- In `apps/web`, run `pnpm lint` and `pnpm test`.
- Run the AC37 and AC38 greps.
- Check that `ts07_cookie_only_mutation_is_not_authorized` and `ts07_backup_routes_carry_no_cors_headers` pass.
- AC40 is checked at Deploy against the commit plan in "Files touched"; the implementation pass makes no commits.

This is the end of PR unit 8.

**Steps per unit:** U1 7, U2 8, U3 5, U4 8, U5 6, U6 10, U7 8, U8 4. Total 56, of which 8 are gate steps.

### Build deviations (recorded by the implementation pass)

1. **Docker hung during unit 2, so DB tests were deferred, then run.** The Docker VM ran out of space, filled by testcontainers left behind by `std::mem::forget(space)` in the test fixtures; that pattern was already there before this change. After an operator removed this build's leaked containers, every deferred Postgres-backed test was run. Each test binary ran on its own with `--test-threads` of 2-4, and this run's containers were removed afterwards. `domain_backup` `real_restore` is `#[ignore]`d at `HEAD` ("needs a local Supabase stack") and stays unrun. Known flaky tests, unchanged by this work, that passed on rerun: `test_helpers` connect panics (`lib.rs:67`) under 4 threads; `protocol.rs::oauth_and_legacy_bearers_work_and_revoke_blocks` (a race in the tracing capture); gateway `scheduler_step_ticks_and_recovers_after_outage` (`PortNotExposed`).
2. **Unit 8 was done after Docker recovered.**
   - `gotrue_jwt_gets_401_on_protected_and_admin` replaces the unit-6 `both`-mode tests (`bogus_admin_auth_mode_refuses_to_compose`, `ts03_ts07_ts55_jwt_paths_hold_in_both_mode`).
   - The new `missing_oauth_config_refuses_to_compose` covers fail-closed.
   - The gateway tests share one wiremock role stub. It runs on its own thread for the whole test binary, keyed by user id, because the role lookup reads `SUPABASE_INTERNAL_URL` on every request. That avoids env races between parallel tests. `DEMOTED_SUB` covers AC26.
   - ts03 adds GoTrue-JWT and MCP-audience cases. Its "expired" token is a CMS token whose `expires_at` is moved into the past.
   - `compose_for_test_with_env` and the three `compose_routers_*` tests now set the OAuth env, which composition requires since the flip.
   - `gateway/tests/mcp_mutations_fail_closed.rs` mints no tokens, so it was left unchanged.
   - `docs/features/mcp.md` also drops its stale "MCP-only" paragraph and its mention of the removed `mutations_allowed`.
3. **`cargo fmt --all -- --check` is not clean at `HEAD`.** Only files that are new or were rustfmt-clean at `HEAD` were formatted, one file at a time. Running `cargo fmt` on a whole crate would add unrelated churn.
4. Unit 6 had a gateway fallback in `both` mode, to `auth_layer_from_env` when the OAuth config was invalid. Unit 8.2 removed it as planned, and composition now fails closed.
5. Unit 6 added `domain_auth::supabase_config_from_env` for the `both`-mode legacy branch. Unit 8.2 removed it, along with `auth_layer_from_env`, `read_env` and the factory tests.
6. `infra::oauth_store::insert_refresh_granted` was added, so that rotation can carry `granted_at`. `insert_refresh` delegates to it. The dead variants `OauthClient.client_id`, `OAuthError::{InvalidClient, InvalidScope, UnsupportedResponseType, AccessDenied}` were removed once the store became `pub(crate)`.
7. `DomainAuthService::startup_health` logs a failed `cms-admin` upsert and does not fail. The purge task behaves the same way.
8. A first-party consent POST (`cms-admin`) answers 303 (`Handoff::RedirectAfterPost`) rather than 307, so the browser follows with a GET.
9. Step 5.4's `createdAt` assertion is a new test, `domain_mcp/tests/protocol.rs::credentials_list_carries_created_at`, because no HTTP test for the credentials list existed.
10. `domain_mcp/src/handlers/credentials.rs` has an `IssueError` enum that maps the role refusal and the store errors to HTTP in `api/credentials.rs`.
11. Web, unit 7: `useAuth().user` is `{id, email, roles}` from `/oauth/me`, and `userInfo` gains `roles`. `supabase-debug-menu.tsx` reads the refresh-token presence from `admin-oauth` instead of `session.expires_at`/`refresh_token`. `cmsFetch` keeps a plain-object `headers` as a plain object; existing tests read `init.headers.Authorization`.
13. The `/oauth/token` and `/oauth/revoke` CORS layer uses `AllowOrigin::list([web_origin])` rather than an exact origin. With an exact origin, tower-http echoes the allowed origin even to foreign origins, and `cors_only_for_a_separate_web_origin` failed on that.
12. The gateway type alias `AdminRouters` fixes clippy's `type_complexity` in `layer_admin_routers` and `mount_admin_auth`.

## Files touched
<!-- path — reason -->

All paths are relative to the repo root. The per-unit lists below are also the paths each PR unit owns in the commit plan.

**Commit plan for Deploy (recorded only; the implementation pass makes no commits)**

Message format: `<type>(<scope>): <summary> [implement-docs-plans-auth-mcp-ux-plan-md U<n>]`, ending with the `Co-Authored-By` trailer. One commit per unit by default; Deploy may split a unit per step using the step numbers.

| Unit | Intended commit message | Owns (see per-unit list below) |
|---|---|---|
| U1 | `refactor(auth,mcp): remove dead code, move JWT middleware to jwt.rs, split credentials, move migrations [… U1]` | Unit 1 list |
| U2 | `refactor(auth,mcp): verify_access_token facade, test-support surface, current_roles_if_writer, posts commands, env in config [… U2]` | Unit 2 list |
| U3 | `refactor(auth,mcp): api/handlers/domain/infra layout and handler unit tests [… U3]` | Unit 3 list |
| U4 | `feat(auth,web): branded OAuth pages with CSP, access-granted page, login S1a/S1b/S2 [… U4]` | Unit 4 list |
| U5 | `feat(auth,web): connected apps and grants API with last-used tracking [… U5]` | Unit 5 list |
| U6 | `feat(auth,gateway): cms-admin first-party client, CmsTokenLayer, /oauth/me, ADMIN_AUTH_MODE=both [… U6]` | Unit 6 list |
| U7 | `feat(web): admin site signs in through the authorization server with S7/S8 [… U7]` | Unit 7 list |
| U8 | `feat(gateway,docs): flip to oauth mode, remove legacy JWT layer and flag [… U8]` | Unit 8 list |

**Known ceiling: units share files, and the final tree holds only the net result.** All 8 units end up as one working-tree diff. Cutting it back into 8 ordered commits is not mechanical:
- **Files edited by several units** need hunk-level staging (`git add -p`) or sequential reconstruction:
  - `apps/api/domain_auth/src/lib.rs`: U1, U2, U3, U6, U8;
  - `apps/api/domain_auth/Cargo.toml`: U1, U2, U5, U6;
  - `apps/api/domain_auth/src/testing.rs`: U2, U3, U5, U6;
  - `apps/api/domain_auth/src/jwt.rs`: U1, U2, U8;
  - `apps/api/domain_auth/tests/public_paths.rs`: U1, U2;
  - `apps/api/domain_auth/tests/oauth_http.rs`: U2, U4, U6;
  - `apps/api/domain_auth/tests/oauth_grants.rs`: U5, U6;
  - `apps/api/domain_auth/src/infra/oauth_store.rs`, `src/domain/config.rs`, `src/api/oauth/{mod,authorize,session}.rs`, `src/handlers/oauth/{authorize,token,verify}.rs`: created in U3 and edited in U4, U5 and U6;
  - `apps/api/domain_auth/src/api/cms_token_layer.rs`: U6, U8;
  - `apps/api/domain_mcp/tests/protocol.rs`: U1, U2, U3, U5; `apps/api/domain_mcp/src/domain/policy.rs` and `src/domain/config.rs`: U1/U2 (pre-move paths), U3, U4;
  - `apps/api/gateway/src/main.rs`: U1, U6, U8; `apps/api/gateway/Cargo.toml`: U2, U6;
  - `apps/web/src/app/admin/login/page.tsx` and `page.test.tsx`: U4, U7; `apps/web/src/app/admin/mcp/page.tsx` and `page.test.tsx`: U5, U7;
  - `docs/architecture/software-architecture.md`: U2, U8.
- **Moves hide earlier states.** Unit 3 moves the files that units 1 and 2 edited (`src/oauth/*.rs`, `src/current_roles.rs`, `src/oauth_secrets.rs`, `domain_mcp/src/{config,protocol,routes,oauth_bearer,tools}.rs`). The final tree has no copy of their unit-1 or unit-2 state, so U1 and U2 commits can only be rebuilt by re-applying those steps in order.
- **Net-zero changes vanish.** `ADMIN_AUTH_MODE` is added to the two `.env.example` files in U6 and removed in U8, and `CmsTokenLayer`'s `legacy_jwt` branch and `auth_layer_from_env` exist only between U6 and U8. Rebuilding U6 means re-adding them.
- **Per-unit gates are checked only while building.** AC1/AC2/AC9 on units 1-3 and AC28 on unit 6 run at the gate step in the tree as it stands then. The AC2 `git diff main` filter is cumulative at each gate (unit 2's gate also shows unit 1's two allowed lines). Their results are recorded in the Build report, because the final tree cannot replay them per unit.

If Deploy must ship 8 separate PRs exactly, sequential reconstruction (re-running the steps unit by unit on a fresh branch, using this plan as the script) is the reliable route; hunk staging is the cheaper one when the shared hunks separate cleanly.

**Unit 1**
- `apps/api/domain_auth/tests/public_paths.rs`: new compile-only public-path test (AC2).
- `apps/api/domain_auth/src/main.rs`, `src/observability.rs`, `src/domain/env.rs`, `src/domain/mod.rs`: deleted (R1).
- `apps/api/domain_auth/Cargo.toml`: `[[bin]]` removed.
- `apps/api/domain_auth/src/lib.rs`: only `mod`/`pub use` lines (R2).
- `apps/api/domain_auth/src/jwt.rs`: new; Supabase middleware, `auth_layer_from_env`, `looks_like_jwt` (R2, R3).
- `apps/api/domain_auth/src/factory.rs`: deleted (R2).
- `apps/api/domain_auth/src/service.rs`: doc comment.
- `apps/api/domain_auth/src/oauth/mod.rs`: `pub use crate::migrations;`.
- `apps/api/domain_auth/src/oauth/migrations.rs` → `src/migrations/mod.rs`: move.
- `apps/api/domain_media/src/observability/mod.rs`, `apps/api/domain_user/src/observability/mod.rs`: doc comments (R1).
- `apps/api/gateway/src/main.rs`: `auth_layer_from_env` import path.
- `apps/api/domain_mcp/src/lib.rs`: new module declarations.
- `apps/api/domain_mcp/src/auth.rs` → `src/domain/policy.rs`: rename.
- `apps/api/domain_mcp/src/credentials.rs` → `src/domain/credential.rs` + `src/infra/credential_store.rs`: split.
- `apps/api/domain_mcp/src/config.rs`: receives `hmac_key_from_env`.
- `apps/api/domain_mcp/src/oauth_bearer.rs`: `domain_auth::looks_like_jwt`.
- `apps/api/domain_mcp/src/service.rs`: `hmac_key_from_env` path.
- `apps/api/domain_mcp/src/protocol.rs`, `src/routes.rs`, `src/tools.rs`: `use` paths.
- `apps/api/domain_mcp/src/migrations.rs` → `src/migrations/mod.rs`: move.
- `apps/api/domain_mcp/tests/credentials.rs`, `tests/protocol.rs`: import lines only.

**Unit 2**
- `apps/api/domain_auth/src/oauth/verify.rs`: new `verify_access_token` facade and `AccessSubject` (R4).
- `apps/api/domain_auth/src/testing.rs`: new test-only re-exports (R4).
- `apps/api/domain_auth/src/lib.rs`: re-exports.
- `apps/api/domain_auth/src/oauth/mod.rs`: store becomes `pub(crate)`.
- `apps/api/domain_auth/Cargo.toml`: `test-support` feature and self dev-dependency.
- `apps/api/domain_mcp/Cargo.toml`, `apps/api/domain_backup/Cargo.toml`, `apps/api/gateway/Cargo.toml`: dev-dependency with `test-support`.
- `apps/api/domain_auth/tests/oauth_store.rs`, `tests/oauth_http.rs` (lines 421-426 only), `apps/api/domain_mcp/tests/protocol.rs:8`, `apps/api/domain_backup/src/infra/tests/real_restore.rs:307`: one import line each.
- `apps/api/domain_auth/src/current_roles.rs`: `RoleDenied` and `current_roles_if_writer` (R6).
- `apps/api/domain_auth/src/oauth/authorize.rs`, `src/oauth/token.rs`, `apps/api/domain_mcp/src/protocol.rs`, `src/routes.rs`: one-call role checks (R6). `protocol.rs` also gets `cfg.mutations_enabled` (R7).
- `apps/api/domain_auth/src/oauth/config.rs`: line-4 comment reworded; `oauth_key_from_env` folded in; presence check (R7).
- `apps/api/domain_auth/src/oauth_secrets.rs`: wrapper re-export.
- `apps/api/domain_auth/src/service.rs`: presence loop moved out.
- `apps/api/domain_auth/src/jwt.rs`: single env helper.
- `apps/api/domain_posts/src/commands.rs`, `apps/api/domain_posts/src/lib.rs`: new commands surface (R5).
- `apps/api/domain_mcp/src/tools.rs`: imports `domain_posts::commands` only.
- `docs/architecture/software-architecture.md`: boundary bullet (R5).
- `apps/api/domain_mcp/src/config.rs`: `from_lookup`, `mutations_enabled`, HMAC validation, `check_required_env` (R7).
- `apps/api/domain_mcp/src/service.rs`: `validate_config` rewritten; lines 52 and 54 removed.
- `apps/api/domain_mcp/src/domain/policy.rs`: `mutations_allowed` deleted.
- `apps/api/domain_auth/tests/public_paths.rs`: new paths.

**Unit 3**
- `apps/api/domain_auth/src/{api/oauth/*, api/oauth/error.rs, handlers/oauth/{authorize,token,register,revoke,verify}.rs, domain/{config,roles,secrets,error}.rs, infra/{oauth_store,role_lookup}.rs}`: STR §4 layout (R8).
- `apps/api/domain_auth/src/oauth.rs`, `src/current_roles.rs`, `src/oauth_secrets.rs`, `src/testing.rs`: facades with `pub use` only.
- `apps/api/domain_auth/src/oauth/*.rs`: moved out.
- `apps/api/domain_auth/src/service.rs`, `src/lib.rs`: paths.
- `apps/api/domain_mcp/src/{api/{mcp,credentials}.rs, handlers/{bearer,credentials,tools}.rs, domain/config.rs}`: split.
- `apps/api/domain_mcp/src/{protocol,routes,oauth_bearer,config,tools}.rs`: moved.
- `apps/api/domain_mcp/src/lib.rs`, `src/service.rs`: paths.
- `apps/api/domain_mcp/tests/protocol.rs`, `tests/credentials.rs`: import lines.

**Unit 4**
- `apps/api/domain_auth/src/api/oauth/consent_page.rs`: shell, CSS, CSP/XFO, `ErrorKind`, granted and consent pages.
- `apps/api/domain_auth/src/api/oauth/authorize.rs`, `api/oauth/session.rs`, `handlers/oauth/authorize.rs`: error routing, S3, S4, `client_name`, `email`.
- `apps/api/domain_auth/src/domain/config.rs`, `src/oauth.rs`: `mutation_policy` and `mutations_enabled`.
- `apps/api/domain_mcp/src/domain/policy.rs`, `src/domain/config.rs`: reuse the parser.
- `apps/api/domain_auth/tests/oauth_http.rs`: new tests and the S4 forward-URL helper.
- `apps/web/src/app/admin/login/page.tsx`, `page.test.tsx`: S1a, S1b, S2.

**Unit 5**
- `apps/api/domain_auth/src/migrations/mod.rs` (+ new migration file if the module is split): M1.
- `apps/api/domain_auth/src/infra/oauth_store.rs`, `src/handlers/oauth/verify.rs`, `src/testing.rs`: `granted_at`, `list_grants`, `revoke_grant`, `touch_last_used`.
- `apps/api/domain_auth/src/handlers/oauth/grants.rs`, `src/api/oauth/grants.rs`, `src/api/oauth/mod.rs`: grants API and Protected registration.
- `apps/api/domain_auth/Cargo.toml`: `domain_mcp` dev-dependency.
- `apps/api/domain_auth/tests/oauth_grants.rs`: new (AC19-AC21).
- `apps/api/domain_auth/tests/oauth_store.rs`: store and migration tests.
- `apps/api/domain_mcp/src/api/credentials.rs` (`ListedBody`), `tests/protocol.rs`: `created_at`.
- `apps/web/src/app/admin/mcp/page.tsx`, `page.test.tsx`, `use-mcp-credentials.ts`, new `use-oauth-grants.ts`: S6.

**Unit 6**
- `apps/api/domain_auth/src/domain/config.rs`, `src/oauth.rs`: `api_resource_url`, `web_origin`, `SCOPE_CMS_API`.
- `apps/api/domain_auth/src/api/oauth/session.rs`: `login_origin` moved out.
- `apps/api/domain_auth/src/infra/oauth_store.rs`, `src/service.rs`, `src/testing.rs`, `tests/common/mod.rs`: `ensure_first_party_client`.
- `apps/api/domain_auth/src/handlers/oauth/{authorize,token}.rs`, `src/api/oauth/authorize.rs`: first-party rules.
- `apps/api/domain_auth/src/infra/role_lookup.rs`: `identity` and `RoleCache`.
- `apps/api/domain_auth/src/api/cms_token_layer.rs`, `src/lib.rs`: `CmsTokenLayer`.
- `apps/api/domain_auth/src/api/oauth/me.rs`: `/oauth/me`.
- `apps/api/domain_auth/src/api/oauth/mod.rs`, `Cargo.toml` (`tower-http`): CORS.
- `apps/api/domain_auth/tests/oauth_http.rs`, `tests/oauth_grants.rs`: tests.
- `apps/api/gateway/src/main.rs`, `apps/api/gateway/Cargo.toml` (`wiremock` dev-dependency): mode switch and tests.
- `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`: optional vars.

**Unit 7**
- New: `apps/web/src/auth/admin-oauth.ts`, `admin-oauth.test.ts`, `SessionModal.tsx`, `SessionModal.test.tsx`, `AuthContext.test.tsx`, `ProtectedRoute.test.tsx`, `apps/web/src/app/admin/auth/callback/page.tsx`, `page.test.tsx`.
- Modified: `apps/web/src/auth/AuthContext.tsx`, `ProtectedRoute.tsx`, `apps/web/src/App.tsx`, `App.test.tsx`, `apps/web/src/app/admin/login/page.tsx`, `page.test.tsx`, `apps/web/src/infrastructure/utilities.auth.ts`, `infrastructure/graphQL/graphql-client.ts`, `apps/web/src/config/api.config.ts`, `apps/web/src/app/admin/components/admin-only-route.tsx` (+ test), `left-menu.tsx` (+ test), `apps/web/src/app/admin/mcp/page.tsx` (+ test).

**Unit 8**
- `apps/api/gateway/src/main.rs`, `apps/api/gateway/tests/mcp_mutations_fail_closed.rs`: flip; CMS-token tests.
- `apps/api/domain_auth/src/api/cms_token_layer.rs`, `src/jwt.rs`, `src/lib.rs`: legacy branch and `auth_layer_from_env` removed.
- `apps/api/.env.example`, `deployments/docker-swarm/apps/.env.example`: `ADMIN_AUTH_MODE` removed.
- `docs/architecture/software-architecture.md`, `docs/features/mcp.md`, `docs/postman_collection/D Tech - My Cms.postman_collection.json`: docs.

**Never touched:** `.claude/agents/dtech-aidlc-loop-manager.md`, `.claude/commands/dtech-aidlc-loop.md`, and anything under `.dtech-aidlc/`, including `apps/api/domain_auth/src/oauth/.dtech-aidlc/`.

## Test approach
<!-- Which test proves each step. Test-first for risky behavior. -->

**Test-first, because the behavior is risky:**
- 1.1 public-paths compile test, before any move;
- 3.3 handler PKCE, single-use and rotation tests, written against the handler signatures as they are extracted and run before 3.5;
- 4.1 CSP, escaping and redirect-free actions;
- 6.4 `RoleCache`;
- 6.5 `CmsTokenLayer`;
- 7.2 re-auth identity check;
- 8.1 gateway CMS-token tests and the GoTrue-JWT 401 test, before the flip.

Everything else gets its test alongside the change.

**AC to step map (every AC has a proving step):**

| AC | Step(s) | Command |
|---|---|---|
| AC1 | 1.7, 2.8, 3.5 | `cargo test -p domain_auth -p domain_mcp -p gateway`; `cargo test --workspace`; `cargo clippy -p domain_auth -p domain_mcp -p gateway --all-targets`; `pnpm lint`; `git diff main -- …oauth_http.rs …protocol.rs` |
| AC2 | 1.1, 1.4, 2.1, 2.4, gates | `cargo test -p domain_auth --test public_paths`; `cargo build -p domain_mcp -p domain_backup -p gateway -p domain_posts --all-targets`; `domain_auth::` diff filter |
| AC3 | 1.2 | `ls` + `grep` from AC3 |
| AC4 | 1.3, 3.1 | `cargo fmt -p domain_auth` then the AC4 grep; `ls src/factory.rs` |
| AC5 | 1.4, 1.5, 1.6 | AC5 greps and `ls` |
| AC6, AC6b | 2.2, 2.3 | AC6/AC6b greps; `cargo test -p domain_mcp --test protocol`; `cargo test -p domain_auth`; `cargo test -p domain_backup real_restore` |
| AC7 | 2.5 | AC7 greps |
| AC8 | 2.4, 6.10 | AC8 grep (works because of the reworded `config.rs:4` comment) |
| AC9 | 2.6, 2.7, 3.5, 8.2 | AC9 greps; `protocol.rs` mutation-flag tests |
| AC10 | 3.2, 3.3, 3.5 | dir check; axum grep; `cargo test -p domain_auth handlers::oauth::token` |
| AC11 | 4.5, 4.7 | `cargo test -p domain_auth --test oauth_http client_name`; `pnpm test src/app/admin/login` |
| AC12, AC13 | 4.7 | `pnpm test src/app/admin/login` |
| AC14 | 4.4 | `cargo test -p domain_auth --test oauth_http consent` (flag unset and `true`) |
| AC15 | 4.6, 6.3 (bullet 3) | `cargo test -p domain_auth --test oauth_http` |
| AC16, AC16b | 4.1, 4.3, 4.4, 4.6 | `cargo test -p domain_auth --lib consent_page`; `--test oauth_http` (incl. `text/plain` sweep) |
| AC17 | 4.6, 4.8 | `cargo test -p domain_auth --test oauth_http`; diff review of assertions and TTL constants |
| AC18 | 5.5 | `pnpm test src/app/admin/mcp` |
| AC19-AC21 | 5.3 (with 5.1, 5.2) | `cargo test -p domain_auth --test oauth_grants` |
| AC22 | 6.2 | `cargo test -p domain_auth --test oauth_http first_party` |
| AC23 | 6.3 | `cargo test -p domain_auth --test oauth_http` |
| AC24 | 6.5 / 6.8 (b1), 6.6 (b2), 6.3 (b3) | `cargo test -p domain_auth --lib api::cms_token_layer`; `cargo test -p gateway`; `--test oauth_grants`; `--test oauth_http` |
| AC25 | 6.8 | `cargo test -p gateway` |
| AC26 | 6.4, 6.8 | `cargo test -p domain_auth --lib infra::role_lookup`; `cargo test -p gateway` |
| AC27 | 6.7 | `cargo test -p domain_auth --test oauth_http cors` |
| AC28 | 6.8 | `cargo test -p gateway` (unset, `both`, `bogus`, CMS token in `both`) |
| AC29 | 7.1, 7.4, 7.5 | `pnpm test src/auth src/app/admin/auth/callback` |
| AC30 | 7.4 | `pnpm test src/app/admin/auth/callback` |
| AC31 | 7.1 | `pnpm test src/auth/admin-oauth` |
| AC32 | 7.2, 7.3, 7.4, 7.5 | `pnpm test src/auth src/app/admin/auth/callback` (plus the `switch=1` URL test and the `/oauth/me` 403 test from reviewer note 2) |
| AC33 | 6.3 (b, c new; a, d existing `revoking_refresh_revokes_linked_access`, `refresh_denied_after_role_removed`), 6.8 (gateway 403 after TTL) | `cargo test -p domain_auth --test oauth_http`; `cargo test -p gateway` |
| AC34 | 7.1, 7.3 | `pnpm test src/auth` |
| AC35 | 6.3 (server), 7.1, 7.6 (web) | `cargo test -p domain_auth --test oauth_http`; `pnpm test src/auth src/app/admin/login` |
| AC36 | 7.7, 7.8 | AC36 grep; `pnpm lint`; `pnpm test` |
| AC37 | 8.1, 8.2, 8.4 | `cargo test -p gateway`; AC37 greps |
| AC38 | 8.3 | AC38 greps |
| AC39 | every gate | `cargo test -p domain_mcp --test protocol gotrue_jwt_is_rejected`; `cargo test -p domain_auth --test oauth_http authorize_never_redirects_to_unregistered_uri`; `cargo test -p gateway ts07`; TTL constants unchanged; `Cookie` grep on `cms_token_layer.rs` (from unit 6) |
| AC40 | Deploy | The commit plan in "Files touched" lists U1→U8 in D0 order. Deploy cuts the commits; the implementation pass makes none |

**Reviewer Build notes, and where each is covered:**
1. **Non-storing re-auth exchange.**
   - `redeemCode` is separate from `exchangeCode` (7.1).
   - The re-auth handler reads `cms_admin_reauth.{verifier,sub}` before clearing it, and stores tokens only after `/oauth/me` returns the same `sub` (7.2).
   - Tests: the different-sub case leaves `cms_admin_refresh` and the in-memory token unchanged, and makes no non-`/oauth/me` call with the new token.
2. **Concrete "Sign in again" from the wrong-account state.**
   - The pop-up opens `/admin/login?from=<encoded /oauth/authorize?…state=r.…>&switch=1` (7.2, 7.3).
   - A test asserts the path, `switch=1` and that the decoded `from` state equals `cms_admin_reauth.state`.
   - A 403 from `/oauth/me` is treated like a 401 (discard, then `expired`), with its own test.
3. **AC8 grep.** The `oauth/config.rs:4` doc comment is reworded in 2.4, so the grep matches only real calls.
4. **`domain_mcp` `service.rs`.**
   - The `:52` `hmac_key_from_env` and `:54` `OAuthConfig::from_env` calls are removed in 2.6 and folded into `McpConfig::from_env`.
   - The presence check still maps to `DomainConfigError::MissingEnv(var)`, so `validate_config_requires_resource_url` passes unchanged.

**Known risks for implementation (not spec blockers):**
- **Self dev-dependency (2.3) and the `domain_auth` → `domain_mcp` dev-dependency cycle (5.3).** Cargo normally allows both. If either fails to build, the step stops and reports instead of choosing another mechanism.
- **`pub mod migrations` at the crate root (1.6).** The spec's `pub use crate::migrations;` needs it. As a side effect, `domain_auth::migrations` also becomes reachable. It is the same module, but it is a path the D2 table does not list, so the reviewer should note it.
- **Forced 500 (4.3).** It drops `oauth_codes` in the test's own testcontainer DB, so no shared state is affected.
