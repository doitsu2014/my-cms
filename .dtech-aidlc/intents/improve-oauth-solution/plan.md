# Plan: improve-oauth-solution

Intent: implement MCP Authorization 2025-06-18 on CMS `domain_auth` (AS) + `domain_mcp` (RS). Protocol JSON-RPC stays 2025-03-26. Do not treat this plan as security-review approval or OAuth conformance.

Out of scope: CIMD, confidential DCR, enabling mutations, backup/restore of OAuth tables, Host/TLS weakening, parenting to other intents.

## Steps

1. **AS config and secret key wiring (R6, R9 unchanged).** Extend `apps/api/domain_auth/src/service.rs` `required_env` with `OAUTH_ISSUER` and `OAUTH_SECRET_KEY`. In `validate_config`, require issuer HTTPS or loopback HTTP, **not equal** to `SUPABASE_URL`; construct `OAuthSecretKey::new` from `OAUTH_SECRET_KEY` vs `MCP_CREDENTIAL_HMAC_KEY` and `SUPABASE_JWT_SECRET` (fail if missing, &lt;32 bytes, or reused). Keep `apps/api/domain_auth/src/oauth_secrets.rs` as-is. Export a small helper (e.g. `oauth_key_from_env`) from `apps/api/domain_auth/src/lib.rs`. Update unit tests in `service.rs`. **Test:** `cargo test --manifest-path apps/api/Cargo.toml -p domain_auth service` — missing/short/reused key and issuer==GoTrue URL fail; valid distinct keys pass. Existing `oauth_storage` tests still pass.

2. **PostgreSQL store and migrations (R3, R6, hashes only).** Add SeaORM migration + descriptors on `DomainAuthService` (today `migrations()` is empty). New files: `apps/api/domain_auth/src/oauth/mod.rs`, `store.rs`, `migrations.rs`. Tables: `oauth_clients` (client_id, name, redirect_uris exact, token_endpoint_auth_method=`none`, created_at); `oauth_authorization_codes` (code_hash, client_id, redirect_uri, resource, scope, sub, code_challenge S256, expires_at ≤10m, used_at); `oauth_access_tokens` (token_hash AccessToken purpose, sub, resource=`MCP_RESOURCE_URL`, scope `mcp:read`, expires_at +1h, revoked_at); `oauth_refresh_tokens` (token_hash RefreshToken, parent access id, expires_at +8h, rotated/revoked); `oauth_revocations` if needed for audit or fold revoke into token rows. Store HMAC hashes only. Add `sea-orm` / `sea-orm-migration` to `apps/api/domain_auth/Cargo.toml`. **Test:** `cargo test -p domain_auth --test oauth_store` (new) against test Postgres/test_helpers: insert hashed code/token, lookup by AccessToken hash, wrong purpose hash misses, plaintext never in row.

3. **RFC 8414 + RFC 9728 metadata (R1).** Handlers in `apps/api/domain_auth/src/oauth/metadata.rs`. Public `RouteRegistration` (`Mount::Public`) from `DomainAuthService::register_routes`: `GET /.well-known/oauth-authorization-server` (issuer exactly `OAUTH_ISSUER`, authorize/token/register/revoke URLs, `code_challenge_methods_supported` includes `S256`, grants `authorization_code` + `refresh_token`); `GET /.well-known/oauth-protected-resource/mcp` (`resource`=`MCP_RESOURCE_URL`, `authorization_servers` lists issuer). Gateway already mounts public domain routers in `apps/api/gateway/src/main.rs` — no Host/TLS change. **Test:** axum oneshot on auth router (new `apps/api/domain_auth/tests/oauth_http.rs`) AC-R1a, AC-R1b.

4. **Public DCR (R4) + rate limit skeleton (R12).** `POST /oauth/register` in `apps/api/domain_auth/src/oauth/register.rs`: public clients only; persist exact redirect_uris; response `client_id`, `token_endpoint_auth_method=none`; **no** usable `client_secret`. In-process fail-closed limiter on register/authorize/token (`apps/api/domain_auth/src/oauth/rate_limit.rs`); over limit HTTP 429. **Test:** AC-R4 register shape; authorize later with mismatched redirect fails (step 5); burst register returns 429 (AC-R12 partial).

5. **Authorize + consent HTML + login redirect (R3, R5, CSRF).** `GET/POST /oauth/authorize` in `apps/api/domain_auth/src/oauth/authorize.rs`. Require S256 PKCE, `resource` exact `MCP_RESOURCE_URL`, `scope=mcp:read`; exact redirect_uri match; no implicit grant. Unauthenticated: 302 to existing `apps/web/src/app/admin/login/page.tsx` with `from` returning to authorize query (do not put SPA tokens in query). Session: reuse GoTrue cookie/JWT verification already used by CMS (same JWT secret/audience as `auth_layer_from_env`), then `CurrentRoleLookup` — missing writer/admin → 403 or OAuth `access_denied`, no consent. Consent is **AS-rendered HTML** (Allow/Deny, client name, resource, scope, CSRF field from `OAuthSecretPurpose::CsrfNonce`). POST without valid nonce rejected (AC-R5b). On Allow, one-time hashed code TTL ≤10m, redirect with `code`. Match mockup copy in `.dtech-aidlc/intents/improve-oauth-solution/mockups/design-preview.html` only as UX reference — production HTML lives in the AS crate. **Test:** unauthenticated redirect (AC-R5a); role denial; CSRF reject; missing PKCE / wrong resource → `invalid_request`/`invalid_target` no code (AC-R3b); exact redirect mismatch fails (AC-R4 remainder).

6. **Token, refresh rotation, revoke (R3, R6, R8, R12 logs).** `POST /oauth/token` (`oauth/token.rs`): `authorization_code` + verifier S256, resource bind, single-use code; issue opaque (non-JWT) access + refresh via `generate_secret` + purpose hashes; TTLs 1h / 8h. `grant_type=refresh_token` rotates refresh; old refresh refused (AC-R3c). `POST /oauth/revoke` marks access/refresh hashes revoked. Tracing: never log code, verifier, access_token, refresh_token (assert via test subscriber). Rate-limit token endpoint 429. **Test:** AC-R3a (opaque tokens, code reuse fails); AC-R3b token-side; AC-R3c; AC-R8 store-level revoked; AC-R12 log redaction on successful issue.

7. **MCP: auth on every method + dual Bearer (R2, R7, R8).** Change `apps/api/domain_mcp/src/protocol.rs`: authenticate **before** `initialize` and all other methods (close bypass). 401 with `WWW-Authenticate: Bearer realm="mcp", resource_metadata="<RFC9728 url>"` (AC-R2a/b). Extend `apps/api/domain_mcp/src/credentials.rs` / new `apps/api/domain_mcp/src/oauth_bearer.rs`: (1) JWT-shaped → `VerifyError::GoTrueJwt`; (2) `mcp_` → existing legacy verify; (3) else AccessToken HMAC lookup in `domain_auth` store, expiry, revoke, resource==`MCP_RESOURCE_URL`, scope contains `mcp:read`; (4) `CurrentRoleLookup` writer/admin. Do not change credential issuance in `credentials.rs` / `routes.rs` except shared `mcp_audience()`. Mutations stay unadvertised; `mutation_policy` unchanged. **Test:** replace `initialize_does_not_require_bearer` in `apps/api/domain_mcp/tests/protocol.rs`; add AC-R2a/b, AC-R7a tools/list with OAuth (subject in logs, no secret), AC-R7b legacy still works, AC-R7c GoTrue JWT, AC-R8 MCP after revoke. Command: `cargo test --manifest-path apps/api/Cargo.toml -p domain_mcp`.

8. **Gateway fail-closed mutations (R9).** Confirm `apps/api/gateway/src/main.rs` still runs `validate_config` on all services including MCP (`MCP_MUTATIONS_ENABLED=true` / malformed → non-zero, existing error string). Do not add Host/TLS exceptions. If gateway tests assert required_env length for auth, update `apps/api/gateway` tests only to include new auth env names — not to loosen policy. **Test:** existing domain_mcp mutation_policy unit test; gateway/bin test if present for validate_config; document operator command: start with `MCP_MUTATIONS_ENABLED=true` → exit non-zero.

9. **Admin MCP copy (R7, R10).** Update `apps/web/src/app/admin/mcp/page.tsx` and `page.test.tsx`: keep issue/revoke fallback; show `MCP_RESOURCE_URL` / OAuth client discovery URLs; copy that clients should use OAuth, not paste GoTrue JWT. No new SPA consent route. **Test:** `apps/web` vitest for MCP page — OAuth copy present, fallback issue/revoke still works.

10. **Operator docs + security-review placeholder (R10, R11).** Update `docs/features/mcp.md`: name MCP Authorization **2025-06-18**; list issuer env (`OAUTH_ISSUER`, `OAUTH_SECRET_KEY`), endpoints, rotation/revoke for OAuth and fallback; initialize now requires Bearer (breaking); forbid GoTrue JWT paste; state `oauth_storage` primitive tests are **not** a complete solution; list security-review items (issuance, hashing, audience, revocation, role lookup, TLS/host, CSRF, logging redaction, rate limits, replay) as **not passed**; no conformance claim. Residual: backup/restore of hashed OAuth rows out of scope; after incident rotate `OAUTH_SECRET_KEY`. **Test:** checklist review of the doc against AC-R10/AC-R11 (no cargo).

### Parallel worktrees

- After step 1 lands: **store/migrations (step 2)** can proceed in one worktree while **docs/web copy (steps 9–10)** proceeds in another (docs do not need tables).
- After step 2: **metadata (3)** and **DCR+rate-limit (4)** can split; **authorize (5)** depends on 4; **token/revoke (6)** depends on 5.
- **MCP dual Bearer (7)** needs store + token verify API from 2/6; can start stub verify against store hashes in parallel with HTML consent once hashes exist.
- **R9 gateway** is independent of OAuth HTTP once MCP `validate_config` is unchanged — run anytime after step 7’s protocol tests exist.

## Files touched

- `apps/api/domain_auth/src/lib.rs`, `service.rs`, `oauth_secrets.rs` (reuse only), `Cargo.toml`
- New: `apps/api/domain_auth/src/oauth/{mod,store,migrations,metadata,register,authorize,token,revoke,rate_limit}.rs` and consent HTML template/string
- New tests: `apps/api/domain_auth/tests/oauth_http.rs`, `oauth_store.rs`; keep `tests/oauth_storage.rs`
- `apps/api/domain_mcp/src/protocol.rs`, `auth.rs`, `credentials.rs` (verify dispatch only), `service.rs` if RS needs `OAUTH_SECRET_KEY`/`OAUTH_ISSUER` to verify/hash, `lib.rs`; maybe `oauth_bearer.rs`
- `apps/api/domain_mcp/tests/protocol.rs`, `tests/credentials.rs` as needed
- `apps/api/gateway/src/main.rs` only if composition/env tests require it; Host/TLS/mutation fail-closed stay
- `apps/web/src/app/admin/mcp/page.tsx`, `page.test.tsx`
- `docs/features/mcp.md`
- Login page `apps/web/src/app/admin/login/page.tsx` — **no change** unless `from` cannot round-trip authorize URL (prefer query encoding in AS redirect only)

## Test approach

- Spec ACs are the success criteria. Primitive `cargo test -p domain_auth --test oauth_storage` is **not** sufficient for R3–R8.
- Test-first (or alongside) for: initialize 401 + `WWW-Authenticate`, GoTrue JWT reject, PKCE/resource bind, code reuse, refresh rotation, exact redirect, CSRF, key reuse at startup, 429, log redaction, dual Bearer, revoke.
- HTTP tests: axum oneshot on domain routers with disposable env keys and Postgres (`test_helpers` / existing mcp credential tests). Stub `CurrentRoleLookup` with wiremock like domain_mcp.
- Do not claim a test passed unless the command was run. Mutations remain disabled in every MCP success path.
- Human security review remains a placeholder (AC-R11); implementation must not add release notes claiming conformance.
