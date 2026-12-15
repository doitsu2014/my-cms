# Test report: improve-oauth-solution

Date: 2026-12-14. Rewritten after review REJECT. Product code not changed. Tests added: tracing capture and token/authorize 429 in `oauth_http`; MCP log capture and HTTP revoke-then-MCP in `protocol`; gateway process start with `MCP_MUTATIONS_ENABLED=true`.

## Commands run

| Command | Exit code | Notes |
| --- | --- | --- |
| `cargo test --manifest-path apps/api/Cargo.toml -p domain_auth --test oauth_http -- --test-threads=1` | 0 | 8 passed / 11.78s including `token_and_authorize_bursts_return_429` and log capture in `code_exchange_refresh_rotate_and_logs_omit_secrets`. |
| `cargo test --manifest-path apps/api/Cargo.toml -p domain_mcp --test protocol -- --test-threads=1` | 0 | 6 passed / 5.91s including `http_revoke_then_mcp_is_unauthorized` and log capture in `oauth_and_legacy_bearers_work_and_revoke_blocks`. |
| `cargo test --manifest-path apps/api/Cargo.toml -p gateway --test mcp_mutations_fail_closed -- --nocapture` | 0 | `gateway_process_exits_nonzero_when_mcp_mutations_enabled` ok. Spawns `CARGO_BIN_EXE_my-cms-api` with `MCP_MUTATIONS_ENABLED=true`; process non-zero. |
| `cargo test --manifest-path apps/api/Cargo.toml --workspace` | 0 | All crate `test result: ok`. `oauth_http` 8; `oauth_store` 1; `oauth_storage` 3; `protocol` 6; `mcp_mutations_fail_closed` 1. Backup crate: many ignored (Docker). |
| `cargo build --manifest-path apps/api/Cargo.toml --workspace` | 0 | `Finished dev` in 0.80s. Warnings only. |
| `cd apps/web && pnpm test` (`vitest run`) | 0 | 34 files, 206 tests passed. |
| `cd apps/web && pnpm build` (`rsbuild build`) | 0 | Built in 1.79s. daisyUI `@property` warning. |
| Doc review of `docs/features/mcp.md`, `CHANGELOG.md`, `apps/web/src/app/admin/mcp/page.tsx` | n/a | AC-R10, AC-R11. |

## Results

API workspace tests passed (0 failed). Web vitest passed. API and web builds succeeded.

Intent-related tests that passed in this run:

- `as_and_rs_metadata_match_env`
- `register_is_public_only_and_rate_limited`
- `token_and_authorize_bursts_return_429`
- `authorize_unauthenticated_redirects_to_login`
- `authorize_rejects_wrong_resource_and_missing_pkce_and_bad_redirect`
- `consent_csrf_and_role_denial`
- `code_exchange_refresh_rotate_and_logs_omit_secrets` (tracing subscriber capture)
- `token_rejects_wrong_resource`
- `hashed_tokens_lookup_by_access_purpose_only`
- `validate_config_fails_when_oauth_key_missing_or_short_or_reused`
- `validate_config_fails_when_issuer_equals_gotrue_url`
- `initialize_requires_bearer_and_sends_www_authenticate`
- `gotrue_jwt_is_rejected`
- `oauth_and_legacy_bearers_work_and_revoke_blocks` (tracing subscriber capture)
- `http_revoke_then_mcp_is_unauthorized`
- `mutation_gate_defaults_closed_and_rejects_unapproved_configuration`
- `gateway_process_exits_nonzero_when_mcp_mutations_enabled`
- `tools_catalog_omits_image_generation`
- vitest `documents oauth discovery and forbids gotrue jwt paste` and fallback issue/revoke cases

## Acceptance criteria check

| ID | Verdict | Evidence |
| --- | --- | --- |
| AC-R1a | **pass** | `as_and_rs_metadata_match_env`: GET `/.well-known/oauth-authorization-server` 200; issuer = `OAUTH_ISSUER`; authorize/token/register/revoke endpoints; `code_challenge_methods_supported` contains `S256`; grants `authorization_code` and `refresh_token`. `oauth_http` 8 passed. |
| AC-R1b | **pass** | Same test: GET `/.well-known/oauth-protected-resource/mcp` 200; `resource` = `MCP_RESOURCE_URL`; `authorization_servers[0]` = issuer. |
| AC-R2a | **pass** | `initialize_requires_bearer_and_sends_www_authenticate`: POST `/mcp` initialize without Authorization → 401; `WWW-Authenticate` contains `resource_metadata=` and `oauth-protected-resource/mcp`; body has no `result`. |
| AC-R2b | **pass** | Same test: `Authorization: Bearer not-a-valid-token` → 401. |
| AC-R3a | **pass** | `code_exchange_refresh_rotate_and_logs_omit_secrets`: token 200; `access_token` not JWT; refresh present; code reuse → 400. |
| AC-R3b | **pass** | Authorize: wrong resource / missing PKCE → 400. Token: `token_rejects_wrong_resource` → 400 `error=invalid_target`. |
| AC-R3c | **pass** | Same exchange test: refresh grant 200 with new refresh; old refresh → 400. |
| AC-R4 | **pass** | `register_is_public_only_and_rate_limited`: 201, `client_id`, `token_endpoint_auth_method=none`, no `client_secret`. Mismatched redirect on authorize → 400. |
| AC-R5a | **pass** | Unauthenticated GET authorize → 307, `Location` starts with `/admin/login?from=`. Non-writer session → 403. |
| AC-R5b | **pass** | POST authorize with `csrf=bad` → 403. |
| AC-R6 | **pass** | `validate_config_fails_when_oauth_key_missing_or_short_or_reused` ok. `hashed_tokens_lookup_by_access_purpose_only`: AccessToken hash hits; RefreshToken purpose hash misses. |
| AC-R7a | **pass** | `oauth_and_legacy_bearers_work_and_revoke_blocks`: tools/list with OAuth access → 200, `result.tools` array. Tracing subscriber captured logs contain `mcp request` and user id `11111111-1111-1111-1111-111111111111`; captured text does not contain the access token. `tools_catalog_omits_image_generation` ok. |
| AC-R7b | **pass** | Same test: Bearer legacy `mcp_` → 200. |
| AC-R7c | **pass** | `gotrue_jwt_is_rejected`: 401, error contains `gotrue jwt`. |
| AC-R8 | **pass** | `http_revoke_then_mcp_is_unauthorized`: tools/list 200 with access; `POST /oauth/revoke` 200; next tools/list with same Bearer → 401. |
| AC-R9 | **pass** | `gateway_process_exits_nonzero_when_mcp_mutations_enabled`: started `my-cms-api` with `MCP_MUTATIONS_ENABLED=true` against test Postgres; `status.success()` is false (non-zero). Combined stdout/stderr must contain `MCP mutations cannot be enabled before security review` or `config validation failed`. Also `mutation_policy(Some("true"))` is Err. Host/TLS: gateway `main.rs` still applies compose layers; OAuth commits did not add Host/TLS exceptions. |
| AC-R10 | **pass** | `docs/features/mcp.md` names MCP Authorization 2025-06-18; lists issuer env, endpoints, rotate/revoke, initialize Bearer breaking change; “Do **not** paste a GoTrue access JWT”; `oauth_storage` is **not** a complete solution. Vitest asserts 2025-06-18 copy and “Do not paste a GoTrue JWT”. |
| AC-R11 | **pass** | Spec and `docs/features/mcp.md` “Security review (not passed)”. `CHANGELOG.md` Unreleased has no OAuth conformance claim. |
| AC-R12 | **pass** | Register burst hits 429 (`register_is_public_only_and_rate_limited`). `token_and_authorize_bursts_return_429` with `OAUTH_RATE_LIMIT_PER_MINUTE=5`: `POST /oauth/token` and `GET /oauth/authorize` bursts return 429. Token issue: tracing subscriber logs contain `oauth access token issued` and user id; do not contain raw `access`, `refresh`, `code`, or PKCE `verifier`. |

## Gaps

- Live MCP/OAuth against a long-running production-like gateway (full env, real GoTrue) was not exercised; HTTP checks use axum oneshot + testcontainers, plus one spawned `my-cms-api` process for mutations fail-closed.
- Backup crate: tests ignored when Docker is required. Unrelated to this intent.
- Human security review remains **not passed** (AC-R11 by design).

**Counts:** 19 pass, 0 fail, 0 not checked.
