# Intent: Enable MCP mutations after security review so clients can create, edit, and publish posts, tags, and categories

## Problem

Production MCP at https://cms-api.ducth.dev/mcp already serves **read** tools plus OAuth and fallback credentials. Authorized writers and administrators cannot create, edit, or publish posts, tags, or categories from an MCP client: every mutating call is refused.

Evidence (not invented):

- `docs/features/mcp.md`: "Human security review has **not** occurred. All mutations are disabled, regardless of request headers or network location." Operator notes: "`MCP_MUTATIONS_ENABLED` defaults to `false`; only `false` is accepted. `true` and malformed values fail startup (`MCP mutations cannot be enabled before security review`)." Concern 1 is **open**: "Human security review has not passed" with residual "Release is blocked until a named reviewer signs; mutations stay off regardless."
- `docs/features/mcp-security-review.md`: Status **not reviewed**. Sign-off (Reviewer / Date / Findings / Decision) is empty and "An agent must not fill or change this block." Scope: "Out of scope: … MCP mutations (disabled in code)."
- `apps/api/domain_mcp/src/auth.rs`: `mutation_policy` returns `Err("MCP mutations cannot be enabled before security review")` for `"true"`; `mutations_allowed()` is documented as always `false` until a reviewed policy exists.
- `apps/api/domain_mcp/src/tools.rs`: mutating tools return `MUTATIONS_FAIL_CLOSED` ("remote mutations are fail-closed until human security review").
- `apps/api/gateway/tests/mcp_mutations_fail_closed.rs`: process tests that `MCP_MUTATIONS_ENABLED=true` exits non-zero and that the gateway starts without the flag.
- Requester, via Telegram bot: setting `MCP_MUTATIONS_ENABLED=true` fails API startup with that message; runtime always treats mutations as off. They chose to start this intent (security review, then change the gate, test, PR, deploy).

**Proposed by requester:** enable MCP writes (create/edit/publish posts, tags, categories) after security review, then change the mutation gate, test, open a PR, and deploy.

Pain: MCP is live for reads but the authoring workflow that the original MCP intent described (`my-cms-can-provide-a-mcp-server-entry-po`) is still blocked at the fail-closed gate. No usage metrics for failed write attempts were supplied.

## Who

- **Asked:** the CMS operator / requester (intent `state.json` history: started 2026-12-15 by Admin via MCP / claude-session).
- **Affected:** writers and administrators who already can read CMS content over MCP (OAuth `mcp:read` or `mcp_` credentials) and want to author posts, tags, and categories from MCP clients without using the admin UI.
- **Decides:** a **named human** security reviewer must complete the empty sign-off in `docs/features/mcp-security-review.md` (approve / approve with conditions / reject). Agents must not fill that block. Product/operator decides whether production may turn writes on after that sign-off.
- **Does not decide:** automated tests, bots, or this intent’s authors.

## Outcome

When this intent is done:

1. A **named human** has completed the security-review sign-off for MCP (and the mutation surface in scope). The sign-off is no longer empty; an agent did not write it.
2. An authorized writer or administrator, using a compatible MCP client against the production resource (`https://cms-api.ducth.dev/mcp` after deploy), can **create, edit, and publish** posts, tags, and categories. Resulting records are inspectable in My-CMS, not only in the AI conversation.
3. Users without the required CMS role, unauthenticated callers, and revoked tokens cannot mutate content.
4. Failed or invalid mutation requests are reported as failures; inspection shows no unintended content change.
5. Image generation remains unavailable (AC6 unmet, unchanged).
6. Host/TLS policy for `/mcp` is still in force (lesson 2026-12-04: do not weaken it to unblock clients).

No particular flag name, code path, or deploy sequence is required by this outcome—only that mutations are actually usable for the operations above after human review.

## Signals of success

- `docs/features/mcp-security-review.md` **Sign-off** lists a human reviewer name, a date, findings, and Decision `approve` or `approve with conditions` (not blank; not filled by an agent).
- Concern 1 in `docs/features/mcp.md` is no longer **open** solely because review never happened (it may remain open only if the human left residual conditions).
- With mutations intended on in an environment that has passed review: an authorized MCP client creates a post, edits it, and publishes it; My-CMS inspection matches. The same for a tag and a category (create and edit).
- A caller without writer/administrator role, or without a valid Bearer, is refused; no new/changed post, tag, or category appears.
- A mutating `tools/call` that is invalid (bad id, missing required fields) returns an error code/message the client can distinguish from success; inspection shows no unintended write.
- Image-generation tools are still not advertised; AC6 remains unmet.
- After deploy, `GET https://cms-api.ducth.dev/healthz` is 200 and a live mutating call from an authorized client succeeds (not only unit tests).

## Out of scope

- Filling or forging the human security-review sign-off.
- Image generation (AC6 unmet; documented omitted).
- Website or admin-app use of the MCP OAuth server (concern 7 accepted MCP-only).
- Changing GoTrue, backup/restore product behavior, or Host/TLS policy to make desktop clients work.
- Deletion, bulk operations, translation, user administration.
- Completing the full OAuth live-verification runbook except where needed to prove mutation success in production.
- Inventing a reviewer name or auto-approving mutations because tests pass.

Open questions (do not guess):

- Who is the named human reviewer, and when will they sign?
- If Decision is "approve with conditions," which conditions block production writes?
- Must publish require an extra human confirm in the MCP client, or is role-based permission enough (open in the original MCP intent)?
- Which MCP clients must demonstrate writes (Inspector, Claude Code, other)?
- Independent tag/category tools vs only via posts?
- After review, is write scope still `mcp:read` plus role, or a new write scope?
- Concern 2 (never run against a live gateway) and remaining OAuth residuals (refresh-reuse family revoke, unbounded DCR, GoTrue `iss` gap, D1 session cookie, D2 restore of `mcp_` credentials): must they be closed before mutations, or only recorded?
