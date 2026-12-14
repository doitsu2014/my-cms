# MCP resource (OAuth + CMS-issued fallback credentials)

Status: Streamable HTTP resource at `/mcp` (MCP JSON-RPC **2025-03-26**). Authorization practice selected for this CMS: **MCP Authorization, 2025-06-18** plus the RFCs named in the `improve-oauth-solution` spec (RFC 6749 authorization-code, RFC 6750, RFC 7636 S256, RFC 8414, RFC 8707, RFC 9728, RFC 7009, RFC 7591 public DCR, RFC 9700 BCP). This is a product selection, **not** a conformance certificate. Image generation is omitted. Human security review has **not** occurred. All mutations are disabled, regardless of request headers or network location.

Passing `cargo test -p domain_auth --test oauth_storage` (primitive hashing tests) is **not** a complete OAuth solution.

## How authorization works

1. MCP clients discover the resource at `GET /.well-known/oauth-protected-resource/mcp` (`resource` = `MCP_RESOURCE_URL`) and the authorization server at `{OAUTH_ISSUER}/.well-known/oauth-authorization-server`.
2. Public clients register at `POST /oauth/register` (no `client_secret`). They run authorization-code + S256 PKCE at `GET/POST /oauth/authorize` and `POST /oauth/token`, with `resource` exactly `MCP_RESOURCE_URL` and scope `mcp:read`. `POST /oauth/revoke` revokes access or refresh hashes.
3. Unauthenticated authorize redirects to the existing CMS login (`/admin/login?from=...`). After GoTrue session, only users with **current** `my-headless-cms-writer` or `my-headless-cms-administrator` (via `CurrentRoleLookup`) may consent. Consent CSRF uses `OAuthSecretPurpose::CsrfNonce`.
4. Issued access tokens are **opaque** (not GoTrue JWTs), HMAC-hashed with `OAuthSecretPurpose::AccessToken` and `OAUTH_SECRET_KEY`. Access TTL 1 hour; refresh 8 hours, rotated.
5. `POST /mcp` (including `initialize`) requires `Authorization: Bearer`. Unauthorized responses are HTTP 401 with `WWW-Authenticate` pointing at the RFC 9728 URL. **This is a breaking change** for clients that probed `initialize` without a token.
6. Dual Bearer: a valid OAuth access token **or** a valid legacy `mcp_<id>.<secret>` credential. A raw GoTrue JWT is rejected. After verification, `CurrentRoleLookup` runs again.

Do **not** treat GoTrue as an OAuth authorization server. Do **not** paste a GoTrue access JWT into an MCP client.

## Operator notes

- Env: `OAUTH_ISSUER` (HTTPS or loopback HTTP, **not** equal to `SUPABASE_URL`), `OAUTH_SECRET_KEY` (≥32 bytes, distinct from `MCP_CREDENTIAL_HMAC_KEY` and `SUPABASE_JWT_SECRET`), `MCP_CREDENTIAL_HMAC_KEY` (required, non-empty, distinct from `SUPABASE_JWT_SECRET`), `MCP_RESOURCE_URL` (canonical `/mcp` URL), plus existing `SUPABASE_URL` / `SUPABASE_SERVICE_ROLE_KEY` / `DATABASE_URL`. Supply secrets through the deployment secret manager, never a checked-in file. Set `SUPABASE_INTERNAL_URL` to the trusted internal GoTrue base when needed.
- Rotate `OAUTH_SECRET_KEY` after an incident (invalidates hashed OAuth material). Revoke OAuth tokens via `POST /oauth/revoke`. Revoke fallback credentials from **MCP connect** (`/admin/mcp`). After restore of hashed OAuth rows, treat resurrected tokens as a residual risk and rotate the key.
- `MCP_MUTATIONS_ENABLED` defaults to `false`; only `false` is accepted. `true` and malformed values fail startup (`MCP mutations cannot be enabled before security review`). Host and forwarded-host headers do not authorize mutations. Do not disable Host/TLS checks for desktop clients.
- Image generation is not advertised. **AC6 remains unmet.**
- Pre-existing tag names that collide after trim + case-insensitive compare cause the uniqueness migration to **fail**; do not merge them silently.

## Security review (not passed)

This intent does **not** claim that review passed or that the deployment is OAuth-conformant. Remaining human review items: issuance, hashing, audience/`resource` bind, revocation, `CurrentRoleLookup` wiring (service-key compromise is critical), TLS/host/proxy, CSRF/session handling, logging/redaction, rate limits, replay, transactions, and denial behavior. JWT validation checks signature and audience but does not currently configure an issuer check.

For local testing, use isolated PostgreSQL and GoTrue instances, disposable secrets, a trusted internal admin route and loopback-only ingress; keep `MCP_MUTATIONS_ENABLED` unset or `false`. A compatibility proxy used for local testing is not a production route. Do not expose mutation endpoints or treat a passing smoke test as approval. A suitable rollback trigger is any credential leak, unexpected authorization, or role lookup failure pattern; disable MCP ingress, revoke affected tokens/credentials, and rotate compromised secrets (`OAUTH_SECRET_KEY`, `MCP_CREDENTIAL_HMAC_KEY`). After any approved deployment, check ingress/TLS, current-role denial, revocation, credential redaction, and absence of image tools without issuing content mutations.
