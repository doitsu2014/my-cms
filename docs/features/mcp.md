# MCP resource (CMS-issued credentials)

Status: implemented as a Streamable HTTP resource at `/mcp` (MCP 2025-03-26 JSON-RPC). Image generation is omitted. Human security review has **not** occurred. All mutations are disabled, regardless of request headers or network location.

## How authorization works

1. A writer or administrator signs in with the existing CMS/GoTrue browser login (`apps/web/src/app/admin/login/page.tsx`).
2. They open **MCP connect** (`/admin/mcp`) and issue a CMS-owned credential. Issuance uses the GoTrue JWT on `POST /mcp/credentials` (existing `SupabaseAuthLayer`) and then `CurrentRoleLookup` against GoTrue admin `GET /auth/v1/admin/users/{id}`. Users without a **current** `my-headless-cms-writer` or `my-headless-cms-administrator` role are refused.
3. The credential is an opaque secret `mcp_<id>.<secret>`, TTL **8 hours**, audience-bound to `MCP_RESOURCE_URL` (default `http://127.0.0.1:8989/mcp`). Only a keyed HMAC-SHA256 hash is stored (`MCP_CREDENTIAL_HMAC_KEY`, distinct from `SUPABASE_JWT_SECRET`). Revoke from the same page.
4. The MCP client sends that credential as `Authorization: Bearer` on `POST /mcp`. The resource verifies hash, expiry, revocation, and audience, takes `sub` from the record, then calls `CurrentRoleLookup` again. A raw GoTrue JWT is rejected.

Do **not** treat GoTrue as an OAuth authorization server. Do not paste a GoTrue access JWT into an MCP client.

## Operator notes

- Env: `MCP_CREDENTIAL_HMAC_KEY` (required, non-empty, distinct from `SUPABASE_JWT_SECRET`), `MCP_RESOURCE_URL` (canonical `/mcp` URL), plus existing `SUPABASE_URL` / `SUPABASE_SERVICE_ROLE_KEY` / `DATABASE_URL`. Supply secrets through the deployment secret manager, never a checked-in file. Set `SUPABASE_INTERNAL_URL` to the trusted internal GoTrue base when needed; the admin lookup uses `/auth/v1/admin/users/{id}` without rewriting it.
- `MCP_MUTATIONS_ENABLED` defaults to `false`; only `false` is accepted. `true` and malformed values fail startup. No private-network enablement policy has been approved, so no deployment may enable mutation through this setting. Host and forwarded-host headers do not authorize mutations.
- The existing gateway policy is unchanged; do not assume backup-specific host/TLS checks cover MCP. Restrict ingress and enforce TLS independently until the MCP ingress policy has been reviewed.
- Image generation is not advertised and cannot be enabled by a configuration flag. **AC6 remains unmet.**
- Pre-existing tag names that collide after trim + case-insensitive compare cause the uniqueness migration to **fail**; do not merge them silently.

## Security review

Issuance, hashing, audience, revocation, `CurrentRoleLookup` wiring (service-key compromise is critical), JWT issuer validation, TLS/host/proxy, CSRF/session handling, logging/redaction, rate limits, replay, transactions, and denial behavior remain for human review. JWT validation checks signature and audience but does not currently configure an issuer check. This document does not claim that review passed.

For local testing, use isolated PostgreSQL and GoTrue instances, disposable secrets, a trusted internal admin route and loopback-only ingress; keep `MCP_MUTATIONS_ENABLED` unset or `false`. A compatibility proxy used for local testing is not a production route. Do not expose mutation endpoints or treat a passing smoke test as approval. A suitable rollback trigger is any credential leak, unexpected authorization, or role lookup failure pattern; disable MCP ingress, revoke affected credentials, and rotate compromised secrets. After any approved deployment, check ingress/TLS, current-role denial, revocation, credential redaction, and absence of image tools without issuing content mutations.
