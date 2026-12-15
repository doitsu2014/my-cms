# Test report: new intent to full fill concerns of oauth, and then make it ready to production, and to be honest i want you take around to review and refactor / clean code

Date: 2026-12-15. Tester: dtech-aidlc tester. Host: Windows 11, rustc 1.100.1 msvc (no Windows SDK `stddef.h` / incomplete Kits). Docker rust:latest (1.100.0 linux) used for API crates. Mutations remain OFF. Human security review was not claimed passed.

## Commands run
<!-- command — exit code -->

- `cargo test --manifest-path apps/api/Cargo.toml --workspace` (host, no `cl.exe` then with vcvars64) — 101 (`ring` / missing `stddef.h`)
- `docker run rust:1.85-bookworm cargo test --workspace` — 101 (rustc too old for crates)
- `docker run rust:latest cargo test --manifest-path apps/api/Cargo.toml --workspace` (`CARGO_TARGET_DIR=/tmp/cms-api-target`, no docker.sock) — 101 (`oauth_http` 0 passed / 23 failed: `SocketNotFoundError("/var/run/docker.sock")`)
- `docker run rust:latest cargo test --workspace` with `//var/run/docker.sock` — 137 (killed after `oauth_http` hung/FAILED; `authorize_with_session_cookie_shows_consent` FAILED; several tests “running for over 60 seconds”)
- `docker run rust:latest cargo test -p domain_auth --lib` — 0 (`51 passed; 0 failed`)
- `docker run rust:latest cargo test -p gateway oauth_ingress -- --test-threads=1` — 0 (`4 passed; 0 failed; 39 filtered out`)
- `docker run rust:latest cargo test -p gateway required_env_is_declared_in_deployment_files` — 0 (`1 passed`)
- `docker run rust:latest cargo test -p domain_mcp --lib` — 0 (`5 passed`)
- `docker run rust:latest cargo test -p domain_mcp mutation_gate_defaults_closed_and_rejects_unapproved_configuration` — 0 (`1 passed`)
- `docker run rust:latest cargo test -p domain_backup restore_invalidation_sql_covers_oauth_tables_only` — 0 (`1 passed`)
- `docker run rust:latest cargo clippy --manifest-path apps/api/Cargo.toml -p domain_auth -p domain_mcp` (after `rustup component add clippy`) — 0; `too_many_lines` matches: none
- `docker run rust:latest sh -c 'cargo clean -p domain_auth -p domain_mcp && cargo build -p domain_auth -p domain_mcp --message-format short'` — 0; `rg '^(apps/api/)?domain_(auth|mcp)/.*warning'` on that log: no matches (warnings were `domain_posts`)
- `cd apps/web && pnpm lint` — 0
- `cd apps/web && pnpm test` — 0 (`Test Files 35 passed; Tests 216 passed`)
- `cd apps/web && pnpm build` — 0
- `helm template deployments/k8s/charts/my-cms-api` — not run (`helm: command not found`)
- `git diff f15a1e7 -- apps/api/domain_backup/src/domain/policy.rs` — 0
- `git diff f15a1e7 -- apps/api/domain_auth/tests apps/api/domain_mcp/tests apps/api/gateway/tests apps/web/src/app/admin/mcp/page.test.tsx | rg '^\-\s*assert'` — 0 (four `- assert` lines; same text present on `+` lines)
- `rg` checks for AC5.2, AC5.3, AC9.2, AC13.2, AC14.1 names, AC14.5–AC14.6 — 0
- Live gateway / MCP Inspector / docker-swarm `/healthz` — not run (no live environment in this session)

`CARGO` below means `cargo --manifest-path apps/api/Cargo.toml` inside Docker unless noted.

## Results
<!-- Suite totals, failures, build status. -->

- **Web:** lint 0, vitest 216/216 pass (baseline 206; count grew), rsbuild 0.
- **API host workspace:** compile fail (Windows SDK).
- **API Docker workspace:** fail (exit 101 then 137). `domain_auth --lib` 51 ok. `oauth_http` 23 tests did not pass (testcontainers: missing socket, then nested-docker hang/FAIL). Integration tests that spawn Postgres/gateway binary were not completed green.
- **Clippy** `domain_auth` + `domain_mcp`: exit 0, no `too_many_lines`.
- **Warning rebuild** of `domain_auth`/`domain_mcp`: exit 0, no `domain_auth`/`domain_mcp` warning lines.
- **Helm:** not available.
- **Live run:** not executed. Concern 2 / AC2.6 remain open. No human security sign-off.

## Acceptance criteria check
<!-- AC1 — pass | fail | not checked — evidence -->

- **AC1.1** — pass — Read `docs/features/mcp.md` Concern ledger: rows 1–12 with status `resolved` / `open` / `accepted by the requester (decision Q3) on 2026-12-14`; residual-risk cells present on non-resolved rows.
- **AC1.2** — pass — Same file: “The CMS OAuth authorization server is **MCP-only** … not used by the website or the admin app”.
- **AC2.1** — not checked — Specified `CARGO test -p domain_auth --test oauth_http session_handoff_sets_cookie_and_redirects -- --test-threads=1` did not complete pass. Host cannot compile; Docker `oauth_http` failed/hung on testcontainers (`/var/run/docker.sock` then nested Postgres).
- **AC2.2** — not checked — Same `oauth_http` / testcontainers environment (test exists at `session_handoff_rejects_bad_origin_return_to_and_token`).
- **AC2.3** — not checked — `authorize_with_session_cookie_shows_consent` reported FAILED in the sock-mounted Docker run; no passing output.
- **AC2.4** — pass — `pnpm test` 216 passed; `apps/web/src/auth/oauth-handoff.test.ts` asserts `isOAuthAuthorizeReturn('/oauth/authorize?x=1')` true and false for `//evil.example/...`, `https://evil.example/...`, `/admin`; `submitOAuthHandoff` covered in that file.
- **AC2.5** — pass — `pnpm test` includes `login/page.test.tsx`: “hands off to the OAuth server after sign-in instead of navigating” and “still navigates to a non-OAuth from without a handoff”.
- **AC2.6** — not checked — No live Inspector/browser run. Ledger row 2 stays `open`.
- **AC3.1** — pass — `CARGO test -p gateway oauth_ingress -- --test-threads=1`: `oauth_ingress_proxied_foreign_host_is_refused`, `oauth_ingress_proxied_requires_single_https_proto`, `oauth_ingress_proxied_allowed_host_https_passes`, `oauth_ingress_loopback_accepts_loopback_host_only` all ok. Assertions in `gateway/src/main.rs` use 403 + `HOST_NOT_ALLOWED` / `TLS_REQUIRED`.
- **AC3.2** — pass — Read those tests: status 403 and reason body, not handler output.
- **AC3.3** — pass — `git diff f15a1e7 -- apps/api/domain_backup/src/domain/policy.rs` is only `fn` → `pub fn` on `forwarded_https`, `allowlisted_host_allowed`, `loopback_host_allowed`.
- **AC4.1** — not checked — `CARGO test -p gateway --test mcp_mutations_fail_closed` not completed (needs testcontainers + gateway binary). File has no `config validation failed` alternative; assertion requires `MCP mutations cannot be enabled before security review`.
- **AC4.2** — not checked — `gateway_process_starts_without_mutations_flag` not executed to pass.
- **AC4.3** — pass — `CARGO test -p domain_mcp mutation_gate_defaults_closed_and_rejects_unapproved_configuration`: ok.
- **AC5.1** — pass — `domain_auth --lib`: `validate_config_requires_resource_url_and_https_when_proxied` ok; `domain_mcp --lib`: `validate_config_requires_resource_url` ok.
- **AC5.2** — pass — `rg 127.0.0.1:8989` under `domain_auth/src` and `domain_mcp/src` only inside `#[cfg(test)]` (`oauth/config.rs`, `service.rs` both crates).
- **AC5.3** — pass — `env::var` absent in listed oauth route files and `protocol.rs`/`routes.rs`/`oauth_bearer.rs`. `domain_mcp/src/auth.rs` has one `env::var` in `mutations_allowed`. `current_roles.rs` `from_env` uses `env::var`. `SUPABASE_JWT_SECRET` / `AUTHORIZATION_AUDIENCE` under `oauth/` only in `config.rs`.
- **AC5.4** — not checked — `gateway_process_exits_nonzero_without_mcp_resource_url` not run to pass.
- **AC6.1** — pass — `required_env_is_declared_in_deployment_files` ok.
- **AC6.2** — not checked — `helm` not on PATH. Templates do contain `OAUTH_ISSUER` / `MCP_RESOURCE_URL` (configmap) and `OAUTH_SECRET_KEY` / `MCP_CREDENTIAL_HMAC_KEY` (secret) — reading is not a `helm template` render.
- **AC6.3** — pass — `docker-compose.yaml` `api-oauth` rule includes `PathPrefix(\`/oauth\`)`, `PathPrefix(\`/.well-known/oauth-\`)`, `Path(\`/mcp\`)` with priority 100 vs admin 50.
- **AC6.4** — not checked — No docker-swarm live start / `/healthz`.
- **AC7.1** — pass — `CHANGELOG.md` `## [Unreleased]` first entry uses `initialize` and `Bearer` and fallback `mcp_` credential; following bullets cover the listed behaviour changes (≥11 OAuth/MCP entries).
- **AC8.1** — not checked — `restore_invalidates_oauth_codes_and_tokens` is `#[ignore]` and needs a local Supabase stack; not run.
- **AC8.2** — pass — `restore_invalidation_sql_covers_oauth_tables_only` ok. SQL uses `to_regclass` for `oauth_authorization_codes`, `oauth_access_tokens`, `oauth_refresh_tokens`; no `mcp_credentials`.
- **AC8.3** — pass — `docs/features/mcp.md` operator notes and `docs/features/backup-restore.md` state restore revokes OAuth codes/tokens, MCP clients must reconnect, `mcp_` credentials are not revoked (D2), tables only if `app_schemas` includes their schema.
- **AC9.1** — pass — `domain_auth --lib` rate_limit tests: `idle_keys_are_removed_after_window`, `new_keys_refused_at_max_keys`, `forwarded_for_ignored_when_not_trusted`, `rightmost_forwarded_for_is_key_when_trusted` ok.
- **AC9.2** — pass — `rg "static BUCKETS" apps/api/domain_auth/src`: no matches.
- **AC9.3** — not checked — `token_and_authorize_bursts_return_429` and `register_is_public_only_and_rate_limited` live in `oauth_http` (not passed this run).
- **AC9.4** — pass — `mcp.md`: limits per gateway instance; trusted-proxy / rightmost `X-Forwarded-For`.
- **AC10.1** — not checked — `concurrent_code_exchange_succeeds_once` / `concurrent_refresh_succeeds_once` (`oauth_http`).
- **AC10.2** — not checked — `refresh_requires_same_client_id`.
- **AC10.3** — not checked — `refresh_denied_after_role_removed`.
- **AC10.4** — not checked — `revoking_refresh_revokes_linked_access`.
- **AC10.5** — not checked — `purge_expired_deletes_only_old_rows` (`oauth_store`, testcontainers).
- **AC10.6** — not checked — `consent_cookies_secure_on_https_issuer`.
- **AC11.1** — not checked — `authorize_never_redirects_to_unregistered_uri`.
- **AC11.2** — not checked — `redirects_preserve_existing_query`.
- **AC11.3** — not checked — `register_rejects_unsafe_redirect_uris`.
- **AC11.4** — not checked — `consent_page_escapes_and_shows_redirect_host`.
- **AC11.5** — not checked — `consent_post_rejects_foreign_origin`.
- **AC11.6** — not checked — `consent_post_without_session_redirects_with_query`.
- **AC12.1** — pass — `mcp.md` “Live verification runbook”: TLS proxy, real GoTrue, docker-swarm files, MCP Inspector, 10 numbered steps, run-log template.
- **AC12.2** — not checked — No live environment. This run was instructed to write only `test-report.md` (not `live-run.md`). Concern 2 stays `open`.
- **AC13.1** — pass — `docs/features/mcp-security-review.md` has Scope, Threat items (issuance, hashing, audience/resource, revocation, role lookup, Host/TLS/proxy, CSRF, session cookie, DCR, logging, rate limits, replay, restore, GoTrue JWT issuer gap, plus related rows), empty Sign-off (Reviewer/Date blank).
- **AC13.2** — pass — `mcp.md` still “Security review (not passed)”. `rg -n "review passed|Security review \(passed\)" docs/features`: no matches. Sign-off not filled by this tester.
- **AC14.1** — fail — `CARGO test --workspace` did not exit 0 (101 / 137). The 18 Rust `fn` names and vitest `documents oauth discovery and forbids gotrue jwt paste` still exist (`rg`); they were not all executed to pass.
- **AC14.2** — pass — Removed `assert` lines vs `f15a1e7`: `assert_eq!(res.status(), StatusCode::OK);`, `assert!(html.contains("Allow"));`, `assert_eq!(res.status(), StatusCode::TEMPORARY_REDIRECT);`, `assert!(!code.contains('.'));`. Each appears on a `+` line (moved into helpers). No removed `config validation failed` assert in that diff (already absent in `mcp_mutations_fail_closed.rs`).
- **AC14.3** — pass — Clean+build log: no `domain_auth`/`domain_mcp` `warning` lines matching the spec `rg`.
- **AC14.4** — pass — Clippy exit 0, `rg too_many_lines` empty. `clippy.toml` threshold 60 in both crates; `#![deny(clippy::too_many_lines)]` in `oauth/mod.rs` and `domain_mcp/src/lib.rs`.
- **AC14.5** — pass — No `fn lookup()` / `lookup_from_env` / `mcp_audience` / `mcp_resource_url` / `resource_metadata_url` / `has_role` in those src trees. `fn from_env` in `current_roles.rs`: 1. Role string literals in `oauth/` + `current_roles.rs` + `domain_mcp/src`: exactly the two consts in `current_roles.rs`. Production `"MCP_RESOURCE_URL"` outside tests/`required_env` lists: `oauth/config.rs` `required("MCP_RESOURCE_URL")`.
- **AC14.6** — pass — `rg` of `let _ = headers|_lookup_type_check|routing::\{get, post\}` in oauth src + `routes.rs`: none. `fn pct` in `domain_auth/src`: none.
- **AC14.7** — pass — `rg` `StatusCode::FORBIDDEN, "access_denied")` and `let _ = store::` in oauth: none. `OAuthError::ServerError` is logged in `IntoResponse` (`tracing::error!(context, "oauth server error")`).
- **AC14.8** — pass — `issued_credential_debug_redacts_plaintext` (domain_mcp --lib) ok; `role_lookup_debug_redacts_key` (domain_auth --lib) ok.
- **AC14.9** — pass — `code_exchange_refresh_rotate_and_logs_omit_secrets` body ~48 lines (`oauth_http.rs` 221–268). File 821 lines with added tests; helpers in `apps/api/domain_auth/tests/common/mod.rs` (334 lines).
- **AC15.1** — pass — `pnpm test`: revoke 500 keeps row + alert; list reject “Could not list credentials”; MCP URL + copy button name; initialize upgrade note.
- **AC15.2** — pass — `documents oauth discovery and forbids gotrue jwt paste` still present; included in 216 passing tests.
- **AC16.1** — pass — `pnpm lint` 0; `pnpm test` 0; 216 ≥ 206.
- **AC16.2** — not checked — CI on PR / Deploy `review.md` is Deploy stage, not this run.

## Gaps
<!-- Unchecked criteria, flaky tests, missing coverage, or "none". -->

- Host cannot compile the API (`cl.exe` without Windows SDK headers).
- Full `cargo test --workspace` did not pass. Docker-gated crates (`oauth_http`, `oauth_store`, `mcp_mutations_fail_closed`, `domain_mcp` protocol tests, ignored restore) did not complete green: first run missing docker.sock inside the container; second run nested testcontainers hung/FAILED. Spec allows “not run” for Docker/Supabase-gated tests — recorded as **not checked**, not pass.
- Live run (AC2.6, AC6.4, AC12.2) not executed; concern 2 remains open. No MCP Inspector.
- Helm not installed (AC6.2).
- AC16.2 belongs to Deploy.
- Human security review sign-off empty; this report does not claim it passed.
- `live-run.md` was not rewritten (output constrained to this file).
- Workspace `oauth_http` is flaky/unusable in Docker-in-Docker on this agent host; `--test-threads=1` was not obtained as a green isolated run.
