# Spec: improve-oauth-solution

Chosen practice (locked for this intent): **MCP Authorization, 2025-06-18** plus RFC 6749 §4.1, RFC 6750, RFC 7636 (S256 PKCE required), RFC 8414, RFC 8707, RFC 9728, RFC 7009, RFC 7591 (public-client DCR only), RFC 9700 BCP. MCP JSON-RPC protocol remains **2025-03-26** (`MCP_PROTOCOL_VERSION`). This is a product selection, not a conformance certificate.

Authorization server: **CMS `domain_auth`**, composed by `gateway`. Identity remains **GoTrue** (existing CMS login). GoTrue is not an AS and is not advertised as `/oauth/*`. Resource server: **`domain_mcp`** at `MCP_RESOURCE_URL` (canonical `/mcp`).

Existing `oauth_secrets` primitives (`OAuthSecretKey`, `OAuthSecretPurpose`, `generate_secret`) are **reused** for authorization codes, access tokens, refresh tokens, transaction ids, and consent CSRF nonces. Existing opaque `mcp_<id>.<secret>` credentials remain a documented **fallback** Bearer; OAuth access tokens are the primary MCP client path.

## Requirements

Trace: Problem / Outcome in `intent.md`.

| ID | Requirement | Trace |
| --- | --- | --- |
| R1 | Publish RFC 9728 protected-resource metadata for `/mcp` and RFC 8414 AS metadata for the CMS issuer. | Outcome: named published practice; Signals: discovery |
| R2 | Unauthenticated or invalid Bearer on `POST /mcp` (including `initialize`) returns HTTP 401 with RFC 6750 `WWW-Authenticate` pointing at resource metadata. Close the current `initialize` auth bypass. | Problem: initialize bypass; Outcome: unauthorized refused |
| R3 | Implement authorization-code + S256 PKCE: `GET/POST /oauth/authorize`, `POST /oauth/token` (code and refresh_token), `POST /oauth/revoke`. No implicit grant. `resource` (RFC 8707) must equal `MCP_RESOURCE_URL`. Scope is `mcp:read` only. | Outcome: OAuth path; Signals: endpoints exercised |
| R4 | Public MCP clients register via RFC 7591 `POST /oauth/register` as public clients only (no confidential client_secret issued to unauthenticated DCR). Redirect URIs stored exactly; authorization requires exact match. | Who: MCP clients; RFC 9700 redirect protection |
| R5 | Consent and login: unauthenticated authorize redirects to existing CMS login; after GoTrue session, only users with **current** `my-headless-cms-writer` or `my-headless-cms-administrator` (via `CurrentRoleLookup`) may consent. Consent CSRF uses `OAuthSecretPurpose::CsrfNonce`. | Who: writers/admins; Outcome: no extra CMS privileges |
| R6 | Issued access tokens are opaque (not GoTrue JWTs), HMAC-hashed with `OAuthSecretPurpose::AccessToken` using `OAUTH_SECRET_KEY` (≥32 bytes, distinct from `MCP_CREDENTIAL_HMAC_KEY` and `SUPABASE_JWT_SECRET`). Access TTL 1 hour; refresh 8 hours, rotated, hashed with `RefreshToken`. Codes single-use, TTL ≤ 10 minutes. | Outcome: reuse primitive; not raw GoTrue JWT |
| R7 | `POST /mcp` accepts either a valid OAuth access token **or** a valid legacy `mcp_<id>.<secret>` credential. A raw GoTrue JWT is rejected. After verification, `CurrentRoleLookup` runs again; missing writer/admin refuses tools. | Outcome: dual Bearer; Signals: GoTrue JWT rejected |
| R8 | Revoked or expired access/refresh tokens and revoked legacy credentials fail subsequent MCP calls. Token revocation endpoint marks hashes revoked. | Outcome: revoked/expired refused |
| R9 | `MCP_MUTATIONS_ENABLED=true` or malformed still fails gateway startup. Mutations stay disabled. Host/TLS policy is not removed for client convenience. | Signals; lessons.md 2026-12-04 |
| R10 | Operator docs (`docs/features/mcp.md`) name the 2025-06-18 practice, issuer env, how to issue/revoke/rotate OAuth material and fallback credentials, and forbid pasting GoTrue JWTs. Passing `oauth_storage` tests alone is not success. | Signals: docs |
| R11 | Record a named human security-review placeholder (issuance, hashing, audience, revocation, role lookup, TLS/host, CSRF, logging redaction, rate limits, replay). This intent **does not** claim that review passed. | Who: security reviewers; **regulated** |
| R12 | Rate-limit `/oauth/token`, `/oauth/authorize`, and `/oauth/register` (fail closed with HTTP 429). Do not log secrets, codes, or tokens. | Problem: outstanding rate/CSRF/logging |

## Design

### Decisions (were open in intent)

- Practice: MCP Authorization **2025-06-18** + RFCs listed above. Not MCP 2026-07-28. Protocol JSON-RPC stays 2025-03-26.
- AS: `domain_auth` inside the gateway process. Not GoTrue, not an external IdP in this intent.
- CIMD is **out**; DCR public-only is **in**.
- Fallback copy-paste credentials **remain** on `/admin/mcp`.
- Initialize **must** authenticate (bypass closed).
- Parent remains `null` unless a human later parents to `i-want-to-implement-oauth-standard-endpo`. Closed spec is **not** architecture except where this document independently restates a choice.

### Modules and files

| Area | Change |
| --- | --- |
| `apps/api/domain_auth/src/oauth_secrets.rs` | Keep; wire from AS store |
| `apps/api/domain_auth/src/oauth/` (new) | authorize, token, revoke, register, metadata handlers |
| `apps/api/domain_auth/src/oauth/store.rs` (new) | PostgreSQL hashed codes/tokens/clients; SeaORM migrations under `domain_auth` |
| `apps/api/domain_auth/src/service.rs` | `register_routes` public mounts; `required_env` adds `OAUTH_ISSUER`, `OAUTH_SECRET_KEY`; migrations |
| `apps/api/domain_auth/src/current_roles.rs` | Reuse at consent and token issuance |
| `apps/api/gateway/src/main.rs` | Compose new public routes; keep `MCP_MUTATIONS_ENABLED` fail-closed |
| `apps/api/domain_mcp/src/protocol.rs` | Auth before all methods; 401 + `WWW-Authenticate: Bearer realm="mcp", resource_metadata="<url>"` |
| `apps/api/domain_mcp/src/auth.rs` | Verify OAuth access token then legacy credential; reject GoTrue JWT (existing) |
| `apps/api/domain_mcp/src/credentials.rs` | Unchanged issuance; shared audience `mcp_audience()` |
| `apps/web/src/app/admin/mcp/page.tsx` | Document OAuth client URL + keep issue/revoke fallback |
| `apps/web` consent route (new, e.g. `apps/web/src/app/oauth/consent` **or** HTML from AS) | Consent UI: **AS-rendered HTML** at `GET /oauth/authorize` (no SPA token in query). Login redirect to existing `apps/web/src/app/admin/login/page.tsx` with `from` |
| `docs/features/mcp.md` | Operator procedure |

`OAUTH_ISSUER` is a HTTPS (or loopback HTTP for local) issuer URL **not equal** to GoTrue `SUPABASE_URL`. Metadata issuer must match exactly.

### Token verification at resource

1. Parse `Authorization: Bearer`.
2. If token looks like a JWT (three base64 segments), reject as GoTrue JWT (existing `VerifyError::GoTrueJwt`).
3. Else if prefix `mcp_`, legacy credential verify (hash, expiry, revoke, audience).
4. Else OAuth access-token lookup by HMAC (`AccessToken` purpose), expiry, revoke, audience/`resource` == `MCP_RESOURCE_URL`, scope contains `mcp:read`.
5. `CurrentRoleLookup::roles(sub)`; require writer or admin.

### Persistence

New tables in `domain_auth` migrations (names illustrative): `oauth_clients`, `oauth_authorization_codes`, `oauth_access_tokens`, `oauth_refresh_tokens`, `oauth_revocations`. Store hashes only. No plaintext secrets.

### Compatibility

Do not weaken Host/`X-Forwarded-Proto` checks (lessons 2026-12-04). Local clients must send correct Host.

## Diagrams

```mermaid
sequenceDiagram
  participant Client as MCP client
  participant RS as domain_mcp POST /mcp
  participant Meta as RFC9728 metadata
  participant AS as domain_auth
  participant GT as GoTrue
  participant User as Writer or admin

  Client->>RS: POST initialize no Bearer
  RS-->>Client: 401 WWW-Authenticate resource_metadata
  Client->>Meta: GET /.well-known/oauth-protected-resource/mcp
  Meta-->>Client: authorization_servers issuer
  Client->>AS: GET /.well-known/oauth-authorization-server
  AS-->>Client: authorize token register pkce S256
  Client->>AS: POST /oauth/register public client
  Client->>AS: GET /oauth/authorize PKCE resource MCP_RESOURCE_URL scope mcp:read
  alt no CMS session
    AS->>User: redirect /admin/login
    User->>GT: existing CMS login
  end
  User->>AS: consent POST CSRF nonce
  AS->>AS: CurrentRoleLookup writer or admin
  AS-->>Client: redirect code
  Client->>AS: POST /oauth/token code verifier
  AS-->>Client: opaque access_token refresh_token
  Client->>RS: POST /mcp Bearer access_token
  RS->>RS: hash AccessToken audience role lookup
  RS-->>Client: initialize result 2025-03-26
```

```mermaid
flowchart LR
  gateway[gateway main.rs]
  auth[domain_auth DomainAuthService]
  mcp[domain_mcp DomainMcpService]
  secrets[oauth_secrets.rs]
  store[oauth store PostgreSQL]
  creds[credentials.rs legacy]
  lookup[CurrentRoleLookup]
  gotrue[GoTrue identity]
  gateway --> auth
  gateway --> mcp
  auth --> secrets
  auth --> store
  auth --> lookup
  lookup --> gotrue
  mcp --> secrets
  mcp --> creds
  mcp --> lookup
```

## Acceptance criteria

Every criterion is testable. Primitive-only `cargo test -p domain_auth --test oauth_storage` is **not** sufficient for R3–R8.

**AC-R1a.** Given gateway with `OAUTH_ISSUER` and `MCP_RESOURCE_URL` set, when `GET {issuer}/.well-known/oauth-authorization-server`, then 200 JSON includes `issuer` equal to `OAUTH_ISSUER`, `authorization_endpoint`, `token_endpoint`, `registration_endpoint`, `revocation_endpoint`, `code_challenge_methods_supported` containing `S256`, `grant_types_supported` containing `authorization_code` and `refresh_token`.

**AC-R1b.** When `GET /.well-known/oauth-protected-resource/mcp`, then 200 JSON `resource` equals `MCP_RESOURCE_URL` and `authorization_servers` lists `OAUTH_ISSUER`.

**AC-R2a.** Given `POST /mcp` JSON-RPC `initialize` without Authorization, then HTTP 401 and `WWW-Authenticate` includes `resource_metadata=` with the RFC 9728 URL. Body does not return a successful initialize result.

**AC-R2b.** Given the same with an invalid Bearer, then HTTP 401 and no protocol success.

**AC-R3a.** Given a public client, PKCE S256, `resource` = `MCP_RESOURCE_URL`, `scope=mcp:read`, and a consented writer, when exchanging a one-time code at `POST /oauth/token`, then 200 with opaque `access_token` (not a JWT) and `refresh_token`. Reusing the code fails.

**AC-R3b.** Given `resource` not equal to `MCP_RESOURCE_URL` or missing PKCE, when authorize or token, then error (`invalid_request` / `invalid_target`) and no tokens.

**AC-R3c.** `POST /oauth/token` with `grant_type=refresh_token` rotates refresh; old refresh is refused.

**AC-R4.** `POST /oauth/register` with a redirect_uri returns `client_id` and `token_endpoint_auth_method=none` and does not return a usable `client_secret`. Authorize with a different redirect_uri fails.

**AC-R5a.** Unauthenticated `GET /oauth/authorize` redirects to `/admin/login` (or equivalent existing login) with a return parameter. User without current writer/admin after login cannot complete consent (403 or OAuth `access_denied`).

**AC-R5b.** Consent POST without valid CSRF nonce is rejected.

**AC-R6.** `OAUTH_SECRET_KEY` shorter than 32 bytes or equal to `MCP_CREDENTIAL_HMAC_KEY` or `SUPABASE_JWT_SECRET` fails startup. Access tokens verify only with AccessToken purpose hash.

**AC-R7a.** `POST /mcp` tools/list with a valid OAuth access token for a writer succeeds and audit/log subject is that user id (no secret). Mutations remain unadvertised/disabled.

**AC-R7b.** `POST /mcp` with a valid legacy `mcp_` credential still succeeds (fallback).

**AC-R7c.** `POST /mcp` with a signed GoTrue access JWT as Bearer returns unauthorized with existing gotrue-jwt message class.

**AC-R8.** After `POST /oauth/revoke` (or admin revoke of legacy id), the next `POST /mcp` with that token/credential is unauthorized.

**AC-R9.** Command: start gateway with `MCP_MUTATIONS_ENABLED=true`. Expected: process exits non-zero with the existing mutations-cannot-be-enabled error. Host/TLS middleware remains as today.

**AC-R10.** `docs/features/mcp.md` states MCP Authorization 2025-06-18, lists OAuth endpoints, rotation/revoke, and “do not paste GoTrue JWT”. It does not call `oauth_storage` a complete OAuth solution.

**AC-R11.** Spec/docs list security-review items as **not passed**. No release note claims OAuth conformance.

**AC-R12.** Burst of token/register requests beyond the configured limit returns 429. Test logs for a successful token issue do not contain the raw access_token or code.

## Risks

- **critical** / **regulated**: New OAuth surface (DCR, authorize, token). Open DCR can be abused for redirect phishing if URI validation is weak. Public-only DCR and exact redirect match are mandatory.
- **critical**: `CurrentRoleLookup` still uses `SUPABASE_SERVICE_ROLE_KEY`. Compromise remains full identity lookup. Do not log the key.
- **critical**: Closing initialize-without-auth may break existing MCP clients that probe initialize first; clients must handle 401 + metadata (2025-06-18). Document the break.
- **Security**: Opaque tokens in logs, Referer leakage of authorize query, mix-up if issuer equals GoTrue URL. Mitigate: no secret logs, exact issuer, `resource` bind.
- **Data**: New PostgreSQL tables; hashed secrets only; backup/restore of these tables is **out of scope** this intent (call out residual: restore may resurrect revoked tokens unless hashed rows restore too — operators rotate `OAUTH_SECRET_KEY` after incident).
- **Compatibility**: Dual Bearer (OAuth + legacy) increases attack surface until a later intent removes fallback.
- **Lessons**: Do not disable host/TLS to satisfy desktop clients.
- Human security review is **required before** treating this as production-complete; this spec cannot approve it.

Conflict note: project designer extension asks for an HTML mockup; this spec includes one under the intent directory only. Closed intent `i-want-to-implement-oauth-standard-endpo/spec.md` is not imported as approved architecture.

## Skills applied

- `dtech-aidlc-design` (stage procedure)
- `ui-ux-design` (consent + MCP connect operator UI)

## Screen designs

UI-facing: consent and MCP connect copy.

Illustrative mockup (not production): [`mockups/design-preview.html`](mockups/design-preview.html). Opens locally, no external services. Sample data only.

| Screen | Interaction | Requirements | System paths | Evidence |
| --- | --- | --- | --- | --- |
| MCP connect (existing) | Issue/revoke fallback secret; show resource URL and “use OAuth in the client” | R7, R10 | `apps/web/src/app/admin/mcp/page.tsx` | Page exists; OAuth copy **not** in source yet |
| Login (existing) | Redirect from authorize when unauthenticated | R5 | `apps/web/src/app/admin/login/page.tsx` | Exists; `from` query already used by MCP page |
| OAuth consent (new) | Show client name, resource, scope `mcp:read`; Allow / Deny; CSRF field | R3, R5 | AS HTML from `domain_auth` `/oauth/authorize` (new; not in repo today) | **Unavailable in system** — mockup only |
| Error: insufficient role | Static denial, no consent | R5 | same AS response | Unavailable |
| Error: invalid redirect / PKCE | Generic error, no token | R3, R4 | AS | Unavailable |

Mockup assumptions: DaisyUI-like admin chrome matching MCP connect; desktop and narrow width. Deny and Allow are inert except toggling a status region. No live OAuth.

Checks: file is self-contained HTML; keyboard-focusable buttons; no network calls. Automated visual QA was not run in a browser in this session.
