# Plan: Enable MCP mutations after security review so clients can create, edit, and publish posts, tags, and categories

Source of truth: `spec.md` in this directory (R1–R11, AC-R1–AC-R11). Do not widen scope. Do not fill the Sign-off block in `docs/features/mcp-security-review.md`. Do not set `MCP_MUTATIONS_ENABLED=true` in checked-in compose, Helm, swarm, or example env values.

`CARGO` below means `cargo <cmd> --manifest-path apps/api/Cargo.toml`.

## Steps

Working rules: commit after each step whose named tests pass. Message names intent id `enable-mcp-mutations-after-security-revi` and the step. Risky behaviour is **test-first**. Agents never write Sign-off fields (AC-R1).

`[P]` = optional parallel worktrees after the policy unit test is committed; default is sequential on the current branch.

**Step 0. Baseline (no commit).** Confirm `mutation_policy(Some("true"))` is currently `Err` in `apps/api/domain_mcp/src/auth.rs`, `gateway_process_exits_nonzero_when_mcp_mutations_enabled` exists, and Sign-off in `docs/features/mcp-security-review.md` is empty. Note existing `CARGO test -p domain_mcp --test protocol` and `CARGO test -p gateway --test mcp_mutations_fail_closed` results for Test stage.

**Step 1. Reviewed `mutation_policy` (R2, AC-R2d) — test-first.**
- Update `mutation_gate_defaults_closed_and_rejects_unapproved_configuration` in `apps/api/domain_mcp/tests/protocol.rs`: `None` / `"false"` → `Ok(false)`; `"true"` → `Ok(true)`; `""` and other strings → `Err`.
- Change `apps/api/domain_mcp/src/auth.rs`: `Some("true")` → `Ok(true)`; other strings → `Err("MCP_MUTATIONS_ENABLED must be false or true")`; comments on `mutations_allowed` (still one env read, `unwrap_or(false)` for malformed at request path; no Host / `X-Forwarded-*` / Bearer inference).
- Touch `apps/api/domain_mcp/src/service.rs` only if the startup error string must match the new malformed message (likely none).
- Test: `CARGO test -p domain_mcp --test protocol mutation_gate_defaults_closed_and_rejects_unapproved_configuration -- --exact`.
- Commit: `fix(mcp): allow MCP_MUTATIONS_ENABLED=true after review (... step 1)`.

**Step 2. Gateway process tests (AC-R2a, AC-R2b, AC-R2c) — test-first.** `[P]` with step 3 after step 1.
- In `apps/api/gateway/tests/mcp_mutations_fail_closed.rs`: replace `gateway_process_exits_nonzero_when_mcp_mutations_enabled` with a start-and-`GET /healthz` 200 test when `MCP_MUTATIONS_ENABLED=true` (mirror `gateway_process_starts_without_mutations_flag`). Keep unset/`false` start test. Add process fail for empty and non-boolean values (AC-R2c) if not already covered.
- Test: `CARGO test -p gateway --test mcp_mutations_fail_closed -- --test-threads=1`.
- Commit: `test(mcp): gateway starts when mutations flag is true (... step 2)`.

**Step 3. Protocol `tools/call` mutations (R3–R6, R8–R9; AC-R3, AC-R4a–c, AC-R5, AC-R6, AC-R9) — test-first.** `[P]` with step 2 after step 1.
- Add tests in `apps/api/domain_mcp/tests/protocol.rs` (reuse existing app/Bearer helpers; set `MCP_MUTATIONS_ENABLED` around the call, restore after):
  - Flag true + writer/admin actor: `create_post` → `edit_post` → `publish_post` each `isError: false` and row published; `create_tag`/`rename_tag`; `create_category`/`edit_category`.
  - Flag false + authorized writer: `create_post` → `MUTATIONS_FAIL_CLOSED`, no row (AC-R4c).
  - No Bearer / revoked: HTTP 401 + `WWW-Authenticate`, no row (AC-R4a). Extend existing unauthorized/revoke tests if they already cover mutating calls.
  - Valid Bearer without writer/admin: denied, no row (AC-R4b).
  - Invalid args: omit required fields / bad id → `isError: true` and `VALIDATION` or `DOMAIN`, no unintended row (AC-R5).
  - Keep `tools_catalog_omits_image_generation` (AC-R6). Assert no `mcp:write` scope in Bearer checks (AC-R8). `publish_post` uses existing modify handler, no extra confirm tool (AC-R9).
- Prefer not to change `apps/api/domain_mcp/src/tools.rs` unless a test proves schemas/messages fail R5.
- Test: `CARGO test -p domain_mcp --test protocol -- --test-threads=1`.
- Commit: `test(mcp): mutating tools/call when flag is true (... step 3)`.

**Step 4. Docs and operator comments (R10, AC-R10). Sequential after steps 1–3.**
- `docs/features/mcp.md`: stop saying only `false` is accepted; default off; `true` only after human Sign-off. Update concern 1 **ledger row** only if a human already filled Decision; otherwise leave residual wording that review is a human gate. Document restart after flipping the flag.
- `docs/features/mcp-security-review.md`: Scope line from “MCP mutations (disabled in code)” to gated by `MCP_MUTATIONS_ENABLED` after review; update threat-item test names to match steps 1–3. **Do not write Reviewer, Date, Findings, or Decision.**
- `CHANGELOG.md` `[Unreleased]`: mutations may be enabled with the flag after review.
- Optional: comment only in `apps/api/.env.example` (and swarm/Helm env comments if those files already mention the flag) that accepted values are `true`/`false`, default off. Do not enable the flag in values.
- Proof: git diff of `mcp-security-review.md` contains no Sign-off field values; `CARGO test -p domain_mcp --test protocol tools_catalog_omits_image_generation -- --exact` still passes.
- Commit: `docs(mcp): mutation flag after security review (... step 4)`.

**Step 5. Regression Host/TLS (AC-R7).** No code change unless a test fails. Run existing `oauth_ingress_*` tests: `CARGO test -p gateway oauth_ingress`. If they fail because this intent touched ingress, stop — spec forbids weakening Host/TLS.

**Out of this build (do not implement here):**
- AC-R1 Sign-off (human).
- AC-R11 live `https://cms-api.ducth.dev` healthz and mutating call (Deploy after human Decision).
- Image generation, `mcp:write`, extra publish-confirm UI, production compose `true` before R1.

## Files touched

| Path | Reason |
| --- | --- |
| `apps/api/domain_mcp/src/auth.rs` | `mutation_policy` / comments |
| `apps/api/domain_mcp/src/service.rs` | only if malformed startup message needs alignment |
| `apps/api/domain_mcp/src/tools.rs` | only if R5 tests require it |
| `apps/api/domain_mcp/tests/protocol.rs` | policy unit test + `tools/call` tests |
| `apps/api/gateway/tests/mcp_mutations_fail_closed.rs` | process start on `true`; malformed fail |
| `docs/features/mcp.md` | operator gate |
| `docs/features/mcp-security-review.md` | non-sign-off scope/tests |
| `CHANGELOG.md` | Unreleased |
| `apps/api/.env.example` | optional comment, value stays off |

Do not touch: Sign-off block, `oauth_ingress.rs`, OAuth scopes, production compose/Helm values, `spec.md`, `intent.md`, `state.json`.

## Test approach

| Step | Test-first? | Command / proof |
| --- | --- | --- |
| 1 | **Yes** | `CARGO test -p domain_mcp --test protocol mutation_gate_defaults_closed_and_rejects_unapproved_configuration -- --exact` |
| 2 | **Yes** | `CARGO test -p gateway --test mcp_mutations_fail_closed -- --test-threads=1` |
| 3 | **Yes** | `CARGO test -p domain_mcp --test protocol -- --test-threads=1` |
| 4 | No | Diff excludes Sign-off; catalog test still passes |
| 5 | No | `CARGO test -p gateway oauth_ingress` |

Never claim pass without running the command and reading the result.
