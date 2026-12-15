# Review: Enable MCP mutations after security review so clients can create, edit, and publish posts, tags, and categories

## PR

https://github.com/doitsu2014/my-cms/pull/69

Branch `feat/enable-mcp-mutations-after-security-revi` (4 commits vs `origin/main`; local `main` still ahead of origin — origin/main was not pushed).

Human review required: **yes** — MCP mutation policy / write authz; Sign-off in `docs/features/mcp-security-review.md` is empty; production flag must stay off.

Intent artifacts: `spec.md`, `plan.md`, `test-report.md` in `.dtech-aidlc/intents/enable-mcp-mutations-after-security-revi/`.

## Findings

- **major** — `docs/features/mcp-security-review.md` Sign-off (Reviewer/Date/Findings/Decision empty) — AC-R1: production writes are not an approved outcome until a named human fills Decision. Agents must not fill this block. (Expected gate, not a code defect.)
- **major** — AC-R11 not evidenced — live `GET https://cms-api.ducth.dev/healthz` and mutating `POST /mcp` were not run; Deploy of production writes is blocked until Sign-off.
- **minor** — test-report Gaps — full workspace suite beyond `domain_mcp` protocol, `mcp_mutations_fail_closed`, and `oauth_ingress_*` was not run.

Diff vs `origin/main`: `auth.rs` `mutation_policy(Some("true"))` → `Ok(true)`; default still fail-closed; no `mcp:write`; `oauth_ingress.rs` untouched; `MCP_MUTATIONS_ENABLED=true` not set in compose/Helm/swarm (only commented off in `apps/api/.env.example`). Sign-off fields not authored. Scope matches spec/plan.

## CI status

**pending** — https://github.com/doitsu2014/my-cms/pull/69/checks

- GitGuardian Security Checks: pass
- Automation Test my-cms-api `test`: in progress (https://github.com/doitsu2014/my-cms/actions/runs/49494959756)
- CodeQL Analyze (actions, javascript-typescript): in progress (https://github.com/doitsu2014/my-cms/actions/runs/49494955894)

Local Test stage (recorded in test-report): protocol 13 passed; gateway mutation process 5 passed; oauth_ingress 4 passed.

## Release decision

**ready-with-risks** — code may merge with `MCP_MUTATIONS_ENABLED` default off; production writes are **not ready** until a named human Sign-off (Decision `approve` / `approve with conditions`) and operators then enable the flag.
