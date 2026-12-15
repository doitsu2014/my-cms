# Intent: improve-oauth-solution

## Problem

Writers and administrators still cannot complete a standards-based OAuth path to MCP. A prior intent (`i-want-to-implement-oauth-standard-endpo`) was **closed at deploy** with the recorded reason: “Closing after the OAuth secret primitive increment; OAuth endpoints, MCP integration, and release gates remain incomplete.” (`state.json` closed 2026-12-14). Parent for this intent is unset (`improve-oauth-solution/state.json` `"parent": null`).

What shipped is a **partial primitive only**. Git `cc94932` (“feat(auth): add OAuth secret primitives”). Test report: in-memory secrets in `apps/api/domain_auth/src/oauth_secrets.rs` (OS CSPRNG 256-bit URL-safe secrets, HMAC-SHA-256 with purpose separation, reject keys shorter than 32 bytes or equal to supplied legacy/GoTrue keys). Focused tests: `cargo test --manifest-path apps/api/Cargo.toml -p domain_auth --test oauth_storage` — 3 passed. The same report states this **does not** implement an authorization server, persistence, AS key load/rotation, authorization or token endpoints, or MCP bearer integration. AC0–AC9 (and AC1a, AC1b, AC4a, AC8a) remain blocked or not checked. Outstanding: MCP `initialize` authentication bypass; no named human OAuth/security review.

MCP remains non-OAuth as documented: GoTrue is not an authorization server; clients must not paste a GoTrue JWT; issuance is still `POST /mcp/credentials` behind `SupabaseAuthLayer` plus `CurrentRoleLookup`; resource verifies HMAC-SHA256, 8-hour TTL, revocation, audience (`MCP_RESOURCE_URL`). ([docs/features/mcp.md](../../../docs/features/mcp.md).)

Lessons ([.dtech-aidlc/lessons.md](../../lessons.md)) do not cover MCP/OAuth; they warn against weakening host/TLS policy for local convenience (2026-12-04).

Proposed by requester: complete a **strong, secure OAuth solution** so MCP clients can authorize without copy-paste CMS secrets. **Which OAuth profile, which endpoints, who is the authorization server, and whether prior design decisions from the closed spec remain in force are not decided in this intent.**

## Who

- Writers and administrators who connect remote MCP clients and today still issue/copy a CMS opaque credential instead of a completed OAuth client flow.
- Operators who must keep CMS identity (GoTrue) from being confused with MCP/OAuth credentials, and must not expose service keys.
- Security reviewers who still lack a completed, named review of issuance, hashing, audience, revocation, role lookup, TLS/host, CSRF, logging, rate limits, replay, and any new OAuth surface.

## Outcome

An authorized writer or administrator can obtain MCP **read** access through a completed, security-reviewed OAuth authorization path that a product owner can map to an **explicitly chosen** published practice (chosen in design, not here), without CMS privileges they lack, without using a raw GoTrue access JWT as the MCP bearer, and without opening mutations until a separate approved policy says otherwise. Unauthorized, expired, and revoked access is refused. Existing CMS login remains the identity source unless a later decision explicitly replaces it. The existing secret primitive may be reused only if design confirms it; it is not by itself a complete OAuth solution.

## Signals of success

- A reviewer can name the chosen practice (document + version or date) and check implemented discovery, token, and resource-challenge behavior against that citation; no undocumented custom-only flow is claimed as “OAuth complete.”
- A writer/admin allowed to use MCP can complete the agreed client connection path and invoke a **read** MCP operation; inspection shows the call is attributed to that user. Mutations remain disabled unless a separate approved policy says otherwise.
- A user without a **current** `my-headless-cms-writer` or `my-headless-cms-administrator` role cannot complete MCP tool use; a revoked or expired credential/token is refused on a subsequent call.
- A raw GoTrue access JWT presented as the MCP Bearer is rejected (same rule as today).
- Authorization and token (or equivalent chosen) endpoints required by the chosen practice exist and are exercised in tests; passing `oauth_storage` primitive tests alone is **not** treated as success.
- `MCP_MUTATIONS_ENABLED=true` still fails startup until a human security review of the new authorization path is recorded; host/TLS policy is not removed to make clients connect ([lessons.md](../../lessons.md) 2026-12-04).
- Operator docs (`docs/features/mcp.md`) state how to issue, revoke, and rotate secrets/tokens for the chosen method, and do not instruct pasting GoTrue JWTs into MCP clients.

## Out of scope

- Treating the closed intent’s spec (`i-want-to-implement-oauth-standard-endpo/spec.md`) as already approved architecture for this intent (issuer host, `domain_auth` as AS, CIMD/DCR, lifetimes, consent route, PostgreSQL token store, MCP 2026-07-28 vs 2025-03-26, etc.). Those remain **open decisions**.
- Enabling MCP content mutations, image generation, or relaxing `MCP_MUTATIONS_ENABLED`.
- Replacing GoTrue as the CMS identity system, or documenting isolated GoTrue as `/oauth/authorize` / AS metadata, unless a later decision explicitly does so.
- Backup/restore, translation, user administration, delete/bulk MCP tools.
- Claiming human security review passed, or claiming OAuth/MCP profile conformance from the primitive tests.

Open questions (not guessed):

- Which practice is in scope: MCP authorization spec (which revision), RFC 6749/6750, RFC 9700, RFC 9728, RFC 8414, PKCE, DCR/CIMD, or a subset?
- Who is the authorization server: CMS (`domain_auth` or other), GoTrue (despite current non-AS status), or an external IdP?
- Keep, replace, or wrap existing opaque `mcp_<id>.<secret>` credentials and the new `oauth_secrets` primitive?
- Which MCP clients must work, and is browser copy-paste still an allowed fallback?
- Must this intent close the outstanding initialize-auth bypass, issuer check, rate limits, CSRF, and ingress items, or only the OAuth surface?
- Should this intent be parented to `i-want-to-implement-oauth-standard-endpo` or `my-cms-can-provide-a-mcp-server-entry-po` for trace? Current `parent` is null.
