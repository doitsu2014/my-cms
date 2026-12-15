# Intent: I want to implement OAuth standard endpoints and methodologies for mcp, and enhacne the MCP authorization methods to help me following up the best practice global.

## Problem

Writers and administrators can already obtain a CMS-issued opaque MCP credential after GoTrue browser login and call Streamable HTTP at `/mcp` (MCP 2025-03-26). Authorization is **not** OAuth: GoTrue is documented as not an authorization server; clients must not paste a GoTrue JWT; issuance is `POST /mcp/credentials` behind `SupabaseAuthLayer` plus `CurrentRoleLookup`; the resource verifies HMAC-SHA256 hash, 8-hour TTL, revocation, and audience (`MCP_RESOURCE_URL`). ([docs/features/mcp.md](../../../docs/features/mcp.md); parent-era spec [my-cms-can-provide-a-mcp-server-entry-po/spec.md](../my-cms-can-provide-a-mcp-server-entry-po/spec.md) Identity constraint.)

That model leaves a gap against how remote MCP clients typically authenticate: they expect OAuth-style discovery, tokens, and resource-server challenges rather than a copy-paste CMS secret. Human security review has **not** occurred. JWT validation still lacks an issuer check. Mutations stay fail-closed (`MCP_MUTATIONS_ENABLED` only `false`/unset). Test report AC1/AC7/AC9 were not live-checked (no E2E client, no revoke/expiry/replay matrix, no ingress/TLS proof). ([mcp.md](../../../docs/features/mcp.md) Security review; [test-report.md](../my-cms-can-provide-a-mcp-server-entry-po/test-report.md).)

Lessons in [.dtech-aidlc/lessons.md](../../lessons.md) do not cover MCP/OAuth; they warn against weakening host/TLS policy for convenience.

Proposed by requester: implement OAuth standard endpoints and methodologies for MCP, and enhance MCP authorization to follow global best practice. **Which OAuth profile, which endpoints, and whether the CMS, GoTrue, or a third party is the authorization server are not decided here.**

## Who

- Writers and administrators who connect AI MCP clients to this CMS and today must issue/copy a CMS credential instead of a standards-based OAuth client flow.
- Operators who must keep GoTrue as the only identity system (existing spec constraint) while not exposing service keys or treating GoTrue JWTs as MCP credentials.
- Security reviewers who still lack a completed review of issuance, hashing, audience, revocation, role lookup, TLS/host, CSRF, logging, rate limits, and replay.

## Outcome

An authorized writer or administrator can complete MCP access using authorization that a product owner can map to an agreed global MCP/OAuth practice (once that practice is chosen in design), without gaining CMS privileges they lack, without using a raw GoTrue access JWT as the MCP credential, and without opening mutations until security review allows it. Unauthorized or revoked access is refused. Existing CMS login remains the identity source unless a later decision explicitly replaces it.

## Signals of success

- Documented authorization behavior matches an explicitly named practice (document + version/date cited in design) rather than an undocumented custom-only flow; a reviewer can check the citation against implemented discovery/token/resource behavior.
- A writer/admin who is allowed to use MCP can complete the agreed client connection path and invoke a **read** MCP operation; inspection shows the call is attributed to that user. Mutations remain disabled unless a separate approved policy says otherwise.
- A user without a **current** `my-headless-cms-writer` or `my-headless-cms-administrator` role cannot complete MCP tool use; a revoked or expired credential/token is refused on a subsequent call.
- A raw GoTrue access JWT presented as the MCP Bearer is rejected (same rule as today).
- `MCP_MUTATIONS_ENABLED=true` still fails startup until a human security review of the new authorization path is recorded; host/TLS policy is not removed to make clients connect ([lessons.md](../../lessons.md) 2026-12-04 host/TLS).
- Operator docs (`docs/features/mcp.md`) state how to issue, revoke, and rotate secrets for the chosen method, and do not instruct pasting GoTrue JWTs into MCP clients.

## Out of scope

- Enabling MCP content mutations, image generation, or relaxing `MCP_MUTATIONS_ENABLED`.
- Replacing GoTrue as the CMS identity system, or documenting GoTrue as an OAuth AS, unless a later decision explicitly does so (current spec forbids treating isolated GoTrue as `/oauth/authorize` / AS metadata).
- Backup/restore, translation, user administration, delete/bulk MCP tools.
- Claiming human security review passed.

Open questions (not guessed):

- Which “global best practice” is in scope: MCP authorization spec (which revision), RFC 6749/6750, RFC 9728 protected-resource metadata, RFC 8414 AS metadata, PKCE, DCR, or a subset?
- Who is the authorization server: CMS, GoTrue (despite current 404 on OAuth routes), or an external IdP?
- Keep, replace, or wrap the existing opaque `mcp_<id>.<secret>` credentials?
- Which MCP clients must work (Claude, others), and is browser copy-paste still an allowed fallback?
- Must this intent finish the outstanding security-review items (issuer check, rate limits, CSRF, ingress) or only the OAuth/MCP-auth surface?
- Parent of this intent is unset (`state.json` `"parent": null`); is `my-cms-can-provide-a-mcp-server-entry-po` the parent for maintain/trace?
