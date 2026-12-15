# Spec: Enable MCP mutations after security review so clients can create, edit, and publish posts, tags, and categories

## Requirements

Each requirement traces to the intent **Problem** (authorized writers cannot mutate via MCP; `MCP_MUTATIONS_ENABLED=true` fails startup; runtime `mutations_allowed` is fail-closed) or **Outcome** (human sign-off; create/edit/publish posts, tags, categories; unauthorized callers cannot mutate; invalid writes fail without side effects; image generation stays off; Host/TLS stays in force).

| ID | Requirement | Trace |
| --- | --- | --- |
| R1 | A named human reviewer must complete the Sign-off block in `docs/features/mcp-security-review.md` (Reviewer, Date, Findings, Decision `approve` or `approve with conditions`). Agents must not fill or change that block. Production writes must not be treated as approved until that Decision exists. | Outcome 1; Signals of success |
| R2 | After a reviewed policy exists, `MCP_MUTATIONS_ENABLED=true` must be a valid startup configuration (gateway starts). Unset and `false` remain valid and keep mutations off. Malformed values still fail startup. Default remains fail-closed. | Problem (startup fail); Outcome 2 |
| R3 | When mutations are enabled in that environment, an authorized writer or administrator Bearer (OAuth access token or valid `mcp_` credential) can create, edit, and publish a post; create and edit a tag; create and edit a category via existing MCP tools. Resulting records are stored in My-CMS (same post/tag/category handlers as REST). | Outcome 2 |
| R4 | Unauthenticated callers, revoked tokens, and users without a current `my-headless-cms-writer` or `my-headless-cms-administrator` role cannot mutate. No new or changed post, tag, or category is persisted. | Outcome 3 |
| R5 | Invalid mutating `tools/call` (missing required fields, bad id, domain validation failure) returns an MCP error the client can distinguish from success (`isError: true` and a non-success code such as `VALIDATION` / `DOMAIN`). Inspection shows no unintended write. | Outcome 4 |
| R6 | Image-generation tools are not advertised. AC6 remains unmet. | Outcome 5 |
| R7 | Host/TLS policy for `/mcp` and OAuth well-known routes is unchanged (loopback vs proxied bind, `HOST_NOT_ALLOWED` / `TLS_REQUIRED`). Do not weaken checks for desktop clients (lesson 2026-12-04). | Outcome 6 |
| R8 | Scope stays `mcp:read` plus current writer/administrator role. Do not introduce `mcp:write` in this intent (would invalidate existing OAuth clients). Role re-check remains per request via `CurrentRoleLookup`. | Outcome 3; open question on write scope |
| R9 | Publish does not require an extra MCP-client confirm beyond role-based permission (same as existing `publish_post` → modify with `isPublished`). If the human Decision is `approve with conditions` that require extra confirm, production writes stay off until that condition is implemented in a follow-up. | Outcome 2; open question on publish confirm |
| R10 | Operator docs (`docs/features/mcp.md`, evidence pack mutation row) must describe the reviewed gate: default off; `true` allowed only after human sign-off; concern 1 updated from “review never happened” to the human residual (or resolved). Agents still must not write the Sign-off fields. | Outcome 1; Signals |
| R11 | After deploy to production (`https://cms-api.ducth.dev`), `GET /healthz` is 200 and one authorized mutating call succeeds against the live resource. Completing the full OAuth live-verification runbook is out of scope except as needed for that proof. | Signals of success |

**Product decisions (intent open questions — not guessed silently):**

- Named reviewer identity and date: **human gate**, not specified here.
- Independent tag/category tools: **keep** existing `create_tag`, `rename_tag`, `create_category`, `edit_category` (already in `tools.rs`).
- Clients to demonstrate writes: **MCP Inspector** (Streamable HTTP) as the required live proof; Claude Code optional.
- OAuth residuals (refresh-reuse family revoke, unbounded DCR, GoTrue `iss` gap, D1 session cookie, D2 restore of `mcp_` credentials, concern 2 live OAuth runbook): **record, do not block** this intent unless the human Decision lists them as conditions.

## Design

### Approach

Keep the existing MCP JSON-RPC surface. Change only the **reviewed mutation policy** so `true` is a legal env value, then let `tools::call` execute the already-wired `domain_posts` handlers. Do not add new tools, new OAuth scopes, new admin UI, or image generation.

### Mutation policy (fail-closed default)

Today (`apps/api/domain_mcp/src/auth.rs`):

- `mutation_policy(Some("true"))` returns `Err("MCP mutations cannot be enabled before security review")`.
- `mutations_allowed()` reads `MCP_MUTATIONS_ENABLED` on the request path and `unwrap_or(false)` (always false in a process that passed `validate_config`).
- `DomainMcpService::validate_config` (`service.rs`) calls `mutation_policy` and fails gateway startup.

Reviewed policy:

1. `mutation_policy(None | Some("false"))` → `Ok(false)` (unchanged).
2. `mutation_policy(Some("true"))` → `Ok(true)` (this is the code change that unblocks writes **after** R1).
3. Any other string → `Err("MCP_MUTATIONS_ENABLED must be false or true")` (still fail-closed on garbage).
4. `mutations_allowed()` stays a single env read returning that boolean; it must not infer “true” from Host, `X-Forwarded-*`, or Bearer presence.
5. Startup still **fails** on malformed values. Startup **succeeds** on `true`; operators turn it on only after the human sign-off.

**critical:** Shipping `true` in production compose/Helm before R1 is a process failure, not a code path. Default env in `apps/api/.env.example`, swarm, and Helm remains unset or `false`. Do not set `MCP_MUTATIONS_ENABLED=true` in checked-in deployment files as part of this intent unless the operator explicitly includes it in the deploy step after sign-off.

### Request path (existing)

`protocol.rs` already:

- Requires Bearer; dual OAuth / `mcp_` credential; `authorize_actor` + `CurrentRoleLookup`.
- `tools/list` returns `tools::catalog()` (includes mutating tool names even when writes are off — keep this; clients see tools but `tools/call` fails when the flag is off).
- `tools/call` passes `mutations_allowed()` into `tools::call`.

`tools.rs` already:

- Treats every name except `list_posts` / `get_post` as mutating; if `!allow_mutations` returns `MUTATIONS_FAIL_CLOSED`.
- Delegates to `PostCreateHandler`, `PostModifyHandler`, `CategoryCreateHandler`, `CategoryModifyHandler`, `create_standalone_tag`, `rename_standalone_tag`.
- `publish_post` sets `isPublished` / `published` then `mutate_edit_post`.
- Validation errors: `VALIDATION`; domain errors: `DOMAIN`; unknown: `UNKNOWN_TOOL`.

No new handler modules. Tighten `inputSchema` only if needed for R5 clarity; do not invent fields beyond existing request structs (`CreatePostRequest`, `ModifyPostRequest`, `CreateCategoryRequest`, `ModifyCategoryRequest`, tag `name` / `id`).

### Authz for writes

- HTTP 401 + `WWW-Authenticate` when Bearer missing/invalid/revoked (unchanged).
- Role denial on lookup failure or missing writer/admin (unchanged).
- Scope remains `mcp:read` (OAuth store + `oauth_bearer.rs`). **Do not** add `mcp:write` in this intent.
- Host/TLS: `apps/api/gateway/src/oauth_ingress.rs` unchanged.

### Tests to change / add

| Test | File | Change |
| --- | --- | --- |
| `mutation_gate_defaults_closed_and_rejects_unapproved_configuration` | `apps/api/domain_mcp/tests/protocol.rs` | Rename/adjust: `true` is `Ok(true)`; malformed still `Err`; default `false`. |
| `gateway_process_exits_nonzero_when_mcp_mutations_enabled` | `apps/api/gateway/tests/mcp_mutations_fail_closed.rs` | Replace with a start-and-healthz test when flag is `true` (mirror `gateway_process_starts_without_mutations_flag`). Keep malformed-value process fail if not already covered. |
| Protocol `tools/call` | `domain_mcp/tests/protocol.rs` | When policy true + authorized actor: `create_post` / `edit_post` / `publish_post` / tag / category succeed against test DB; when false, mutating calls still `MUTATIONS_FAIL_CLOSED`. Unauthorized still 401/role deny. Invalid args `VALIDATION` with no row. |
| Ingress | existing `oauth_ingress_*` in gateway | No change expected; regression if touched. |

### Docs

- `docs/features/mcp.md`: remove “only `false` is accepted”; state default `false`, `true` after human review; concern 1 status follows the human Decision (agent may update the **ledger row** after the human filled Sign-off, never the Sign-off fields).
- `docs/features/mcp-security-review.md`: mutation threat-item tests updated to match new policy; Scope line “MCP mutations (disabled in code)” becomes “MCP mutations gated by `MCP_MUTATIONS_ENABLED` after review”. **Sign-off block stays empty until a human fills it.**
- `CHANGELOG.md` `[Unreleased]`: mutations can be enabled with the flag after review.

### Files to touch

- `apps/api/domain_mcp/src/auth.rs` — `mutation_policy` / comments on `mutations_allowed`
- `apps/api/domain_mcp/src/service.rs` — only if error mapping needs the new message (likely none)
- `apps/api/domain_mcp/src/tools.rs` — only if error messages or schemas need R5 (prefer leave handlers as-is)
- `apps/api/domain_mcp/tests/protocol.rs`
- `apps/api/gateway/tests/mcp_mutations_fail_closed.rs`
- `docs/features/mcp.md`, `docs/features/mcp-security-review.md` (non-sign-off)
- `CHANGELOG.md`
- Optional operator note in `.env.example` comments: flag accepted `true`/`false`, default off — do not enable in example values

### Out of scope (intent)

Filling Sign-off; image generation; website/admin OAuth; GoTrue; backup/restore product behavior; Host/TLS weakening; deletion/bulk/translation/user admin; full OAuth runbook except live mutation proof.

## Diagrams

```mermaid
flowchart TD
  client[MCP client Streamable HTTP]
  ingress[oauth_ingress Host TLS]
  mcp[POST /mcp protocol.rs]
  auth[Bearer OAuth or mcp_ credential]
  roles[CurrentRoleLookup writer or admin]
  flag[mutations_allowed env MCP_MUTATIONS_ENABLED]
  tools[tools.rs call]
  posts[domain_posts handlers]
  db[(PostgreSQL)]

  client --> ingress --> mcp --> auth --> roles
  mcp --> tools
  tools --> flag
  flag -->|false| closed[MUTATIONS_FAIL_CLOSED]
  flag -->|true mutating tool| posts --> db
  flag -->|true read tool| tools
  roles -->|deny| deny[401 or role denial]
```

```mermaid
flowchart LR
  env[MCP_MUTATIONS_ENABLED]
  policy[mutation_policy]
  validate[DomainMcpService validate_config]
  runtime[mutations_allowed]

  env --> policy
  policy -->|Ok false| validate
  policy -->|Ok true after review| validate
  policy -->|Err malformed| failStart[startup fail]
  validate --> gateway[gateway process]
  env --> runtime
  runtime --> toolsCall[tools call allow_mutations]
```

## Acceptance criteria

| ID | Criterion | Covers |
| --- | --- | --- |
| AC-R1 | Given the Sign-off block in `docs/features/mcp-security-review.md`, when an agent runs this intent, then that block is not written by the agent. Given a named human has set Decision to `approve` or `approve with conditions`, when operators enable writes, then R2–R11 may proceed. Given Decision is empty or `reject`, when `MCP_MUTATIONS_ENABLED=true` is used in production, then that is not an approved outcome of this intent. | R1 |
| AC-R2a | Given a complete gateway env as in `mcp_mutations_fail_closed.rs`, when `MCP_MUTATIONS_ENABLED` is unset or `false`, then the process starts and `GET /healthz` is 200. | R2 |
| AC-R2b | Given the same env, when `MCP_MUTATIONS_ENABLED=true`, then the process starts (non-zero exit is a failure) and `GET /healthz` is 200. | R2 |
| AC-R2c | Given the same env, when `MCP_MUTATIONS_ENABLED` is empty or a value other than `true`/`false`, then startup exits non-zero. | R2 |
| AC-R2d | `mutation_policy(None)` and `mutation_policy(Some("false"))` are `Ok(false)`; `mutation_policy(Some("true"))` is `Ok(true)`; other values are `Err`. | R2 |
| AC-R3 | Given mutations allowed, a test DB, and an actor with writer or administrator roles, when `tools/call` `create_post` then `edit_post` then `publish_post` with valid bodies, then each result has `isError: false` and the post row exists, is updated, and is published. Same for `create_tag`/`rename_tag` and `create_category`/`edit_category`. | R3 |
| AC-R4a | Given no Bearer or a revoked token, when a mutating `tools/call` is sent, then the response is unauthorized (HTTP 401 with `WWW-Authenticate`); no new post/tag/category row. | R4 |
| AC-R4b | Given a valid Bearer for a user without writer/admin current role, when a mutating `tools/call` is sent, then the call is denied and no row is written. | R4 |
| AC-R4c | Given `MCP_MUTATIONS_ENABLED` false, when an authorized writer calls `create_post`, then the tool result is `MUTATIONS_FAIL_CLOSED` and no row is written. | R2, R4 |
| AC-R5 | Given mutations allowed and an authorized actor, when `create_post` omits required fields or `edit_post` uses a non-UUID / unknown id, then the result has `isError: true` and code `VALIDATION` or `DOMAIN`, and no unintended row change. | R5 |
| AC-R6 | Given `tools/list`, when catalog is returned, then no image-generation tool name is present. | R6 |
| AC-R7 | Existing `oauth_ingress_*` tests still pass. Design and implementation do not remove or bypass Host/TLS checks for `/mcp`. | R7 |
| AC-R8 | OAuth tokens continue to use scope `mcp:read`. No new required scope is added to token or MCP Bearer checks in this intent. | R8 |
| AC-R9 | `publish_post` succeeds for an authorized writer without an extra confirm tool; it persists published state via the existing modify handler. | R9 |
| AC-R10 | `docs/features/mcp.md` operator notes no longer say only `false` is accepted. Concern 1 is not left as “review never happened” after a human has signed. Sign-off field values are not authored in git by the agent. | R10 |
| AC-R11 | After production deploy: `GET https://cms-api.ducth.dev/healthz` returns 200; an authorized mutating call against `https://cms-api.ducth.dev/mcp` succeeds. Evidence is a live run note, not unit tests alone. | R11 |

## Risks

| Risk | Severity | Mitigation |
| --- | --- | --- |
| Agent or CI fills security-review Sign-off | **regulated** | Spec and docs forbid it. Reviewers check git blame on that block. |
| Production compose sets `MCP_MUTATIONS_ENABLED=true` before human Decision | **critical** | Keep default off in examples/Helm/swarm. Deploy step after R1 only. |
| Enabling writes with only `mcp:read` over-authorizes stolen tokens | **critical** | Tokens already require writer/admin at issue and refresh; per-request `CurrentRoleLookup`; revoke remains. New write scope deferred. |
| Publish without extra human confirm in the MCP client | product | Matches REST modify; R9. Extra confirm only if human conditions require it. |
| Service-role key compromise (existing) | **critical** | Unchanged; listed in evidence pack. Not solved here. |
| Host/TLS weakened to unblock desktop MCP | compatibility / security | R7; lesson 2026-12-04. |
| `tools/list` advertises mutating tools while flag is off | UX | Keep fail-closed on call; document. Do not hide tools (clients would cache a read-only catalog). |
| OAuth residuals (DCR unbounded, refresh reuse, `iss` gap, D1 cookie, D2 mcp_ restore) | recorded | Do not block unless human conditions say so. |
| Image generation accidentally added | product | R6 / AC-R6. |
| Runtime env flip after startup | low | Flag is read at `validate_config` and again in `mutations_allowed`; prefer document that operators restart after changing the flag. No extra cache required. |

## Skills applied

- `dtech-aidlc-design` (stage template, requirements + design, G/W/T acceptance criteria)
- `ui-ux-design`: considered; **not applied to a mockup** — this intent is MCP JSON-RPC / operator docs, not a new admin UI

## Screen designs

Not applicable. No admin or website screen change is required. Existing **MCP connect** (`/admin/mcp`) and OAuth consent pages stay as they are. Do not invent a mockup for MCP JSON-RPC.

If a later human condition requires an extra publish-confirm UI, that is a follow-up intent.
