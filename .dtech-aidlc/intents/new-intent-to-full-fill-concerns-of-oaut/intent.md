# Intent: new intent to full fill concerns of oauth, and then make it ready to production, and to be honest i want you take around to review and refactor / clean code

## Problem

The previous intent `improve-oauth-solution` built a CMS-hosted OAuth authorization server for MCP (commits `9ef2c5e`, `f6b6129`, `d6101b1`, `f15a1e7` on `feat/mcp-authoring`, 4 commits ahead of origin, unpushed). Its tests report "19 pass, 0 fail" ([test-report.md](../improve-oauth-solution/test-report.md)), but it is not releasable and its own artifacts say so. Its `state.json` is still at stage `deploy`; no PR, CI run or release decision exists.

Requester, verbatim: "new intent to full fill concerns of oauth, and then make it ready to production, and to be honest i want you take around to review and refactor / clean code". Proposed by requester: a review plus refactor / clean-code pass. What "ready to production" means is not defined anywhere in the repo (see Open questions).

**A. Concerns carried over from the previous intent (each verified in the repo)**

1. Human security review has not passed. `docs/features/mcp.md` has a section "Security review (not passed)"; spec Risks: "Human security review is **required before** treating this as production-complete". MCP mutations stay held off: `apps/api/domain_mcp/src/auth.rs:35` returns "MCP mutations cannot be enabled before security review".
2. Never run against a live gateway. Test report Gaps: "Live MCP/OAuth against a long-running production-like gateway (full env, real GoTrue) was not exercised".
3. AC-R10, AC-R11 and the Host/TLS half of AC-R9 were checked by reading docs and source, not by a test (test report rows for those ACs).
4. The AC-R9 test is weak. `apps/api/gateway/tests/mcp_mutations_fail_closed.rs:39-40` also passes on the generic text "config validation failed" (printed by `apps/api/gateway/src/main.rs:201` for any config error), so it does not prove the mutations gate caused the exit.
5. Breaking change: `POST /mcp` `initialize` now needs a Bearer token (`docs/features/mcp.md` item 5: "**This is a breaking change**"). `CHANGELOG.md` contains no mention of OAuth or MCP.
6. Backup/restore of the new OAuth tables was left out. Spec Risks, Data: "restore may resurrect revoked tokens". No `oauth_` reference exists in `apps/api/domain_backup/src` or `docs/features/backup-restore.md`.
7. The previous spec scoped the OAuth server to MCP clients only (resource fixed to `MCP_RESOURCE_URL`, scope fixed to `mcp:read`). Whether the website should use it was never asked or decided.

**B. New concerns found while reviewing (not in the previous test report)**

8. The browser sign-in step of the OAuth flow may not work outside tests. `apps/api/domain_auth/src/oauth/authorize.rs:79-91` recognises a logged-in user only from an `Authorization` header or a cookie named `sb-access-token` / `access_token`. Nothing in `apps/web/src` sets such a cookie (the web client uses `persistSession` in `apps/web/src/auth/supabase.ts`), and the login page returns with an in-app `navigate(from)` (`apps/web/src/app/admin/login/page.tsx:33`). Tests inject the header directly, so this was never exercised. Not confirmed end to end; this is exactly what gap 2 hides.
9. Existing deployments would not start. `OAUTH_ISSUER` and `OAUTH_SECRET_KEY` are required (`apps/api/domain_auth/src/service.rs:41-42`), but no file under `deployments/` nor `apps/api/.env.example` defines them, `MCP_CREDENTIAL_HMAC_KEY` or `MCP_RESOURCE_URL`.
10. Rate limiting (`apps/api/domain_auth/src/oauth/rate_limit.rs`) is per process and in memory, keys on the client-supplied `x-forwarded-for` header (all callers without it share one "unknown" bucket), and never drops old keys.
11. Missing configuration falls back to loopback URLs silently instead of failing: `http://127.0.0.1:8989` in `apps/api/domain_auth/src/oauth/mod.rs:24`, `apps/api/domain_mcp/src/auth.rs:28`, `apps/api/domain_mcp/src/protocol.rs:24`.
12. No removal of expired or used rows is visible in `apps/api/domain_auth/src/oauth/store.rs` (its functions only insert, look up, consume and revoke). The consent CSRF cookie is set without `Secure` (`authorize.rs:215`).

**C. Code quality evidence for the requested clean-up**

- Duplication: `authorize_get` and `authorize_post` repeat the same client / redirect / session / role checks (`authorize.rs:177-222` and `224-314`, the latter 91 lines); `lookup()` (`authorize.rs:107`) duplicates `lookup_from_env()` (`domain_mcp/src/auth.rs:19`); the MCP resource URL helper exists twice (`oauth/mod.rs:23`, `domain_mcp/src/auth.rs:27`); role names are re-declared as string literals in `authorize.rs:16-17` although they already appear in at least 6 other source files.
- Oversized units: `mcp_post` is 102 lines (`apps/api/domain_mcp/src/protocol.rs`); `issue_pair` 61 lines (`oauth/token.rs`); test `code_exchange_refresh_rotate_and_logs_omit_secrets` is 189 lines inside a 618-line `apps/api/domain_auth/tests/oauth_http.rs`; `apps/api/gateway/src/main.rs` is 1,997 lines.
- Dead or leftover code: `login_redirect` takes `headers` and discards it (`authorize.rs:61`); unused import `get` in `apps/api/domain_mcp/src/routes.rs:5`; hand-written percent-encoding and HTML-escaping helpers in `authorize.rs:44-55` and `170-175`.
- Scattered configuration: handlers read environment variables on every request (6 reads in `authorize.rs`, 5 in `domain_mcp/src/auth.rs`).
- Error handling: `store`/lookup failures are collapsed into bare 403 / 500 text responses with no log line (`authorize.rs:202-213`), which will make production diagnosis hard.
- Build noise: `cargo build --workspace` passes with warnings, including missing `Debug` on `apps/api/domain_auth/src/current_roles.rs:15` and `apps/api/domain_mcp/src/credentials.rs:13`.

Lessons to respect ([lessons.md](../../lessons.md), 2026-12-04): do not remove Host/TLS policy to unblock clients; record lint failures separately and do not waive them.

## Who

- **Writers and administrators** who connect MCP clients; today no one has completed the flow in a real browser against a real gateway.
- **Existing MCP client users**, broken by the `initialize` change until they follow the new flow.
- **Operators**, who need a deployable configuration, a rollout note and a restore procedure.
- **Security reviewer** (not yet named), who must review the new surface before release.
- **Maintainers** of `apps/api/domain_auth`, `apps/api/domain_mcp`, `apps/api/gateway`, `apps/web/src/app/admin/mcp` and `docs/features/mcp.md`.
- **Asked by:** the repository owner (git user Duc Tran, previous Plan gate approved by "Admin"). **Decides:** the same person, as product owner; security sign-off owner is an open question.

## Outcome

- Every concern in sections A and B is either resolved with evidence or explicitly accepted in writing by the human decider, with the residual risk recorded in `docs/features/mcp.md`.
- An allowed writer or administrator can complete the full OAuth connection from a real MCP client through a real browser login against a production-like gateway and read CMS content; disallowed, expired and revoked access is refused there too.
- A named human has reviewed the OAuth and MCP authorization surface and the result is recorded. MCP mutations remain off unless that person separately approves otherwise.
- Operators can deploy the gateway from the repository's deployment files, know about the breaking change before upgrading, and know what happens to OAuth tokens on restore.
- The OAuth and MCP code added by the previous intent is easier to read and change, with behaviour unchanged except where a section A or B concern requires a change; each such change is listed.
- The work has gone through the Deploy stage: PR open, CI green, release decision recorded.

## Signals of success

1. **Concern ledger closed.** The Test report lists concerns 1-12 with a status of `resolved` (linking a test or run) or `accepted by <name> on <date>`. Zero rows are blank.
2. **Live run recorded.** A written run log shows, against a long-running gateway with real GoTrue (not axum oneshot): discovery, client registration, browser login, consent, token exchange, an MCP read call returning 200, refresh, then revoke followed by 401 on the next call. The log names the environment and the MCP client used.
3. **Browser login step proven.** In that run, a user who starts logged out reaches the consent screen after logging in, without manually adding headers or cookies.
4. **Mutations gate proven strictly.** `cargo test --manifest-path apps/api/Cargo.toml -p gateway --test mcp_mutations_fail_closed` passes, and the test fails if the exit is caused by any config error other than the mutations gate (checkable by reading the assertion: the generic "config validation failed" alternative is no longer sufficient on its own).
5. **Doc-only checks replaced.** Host/TLS behaviour on the new `/oauth/*` and `/.well-known/*` routes is covered by an automated test that fails when a disallowed Host or a non-HTTPS forwarded request is accepted. AC-R10 / AC-R11 evidence is either an automated check or a named human's sign-off.
6. **Security review recorded.** `docs/features/mcp.md` no longer says "Security review (not passed)" unless that is still true; it names the reviewer, date, scope and findings. If the review has not passed, release is recorded as blocked, not shipped.
7. **Mutations still off.** Starting the gateway with `MCP_MUTATIONS_ENABLED=true` exits non-zero, unless the reviewer's recorded decision says otherwise.
8. **Deployable.** Every environment variable required at startup by `domain_auth` and `domain_mcp` appears in `apps/api/.env.example` and in the deployment files under `deployments/`; a gateway started from those files with secrets filled in reaches ready state.
9. **No silent loopback defaults.** Starting the gateway without `MCP_RESOURCE_URL` or `OAUTH_ISSUER` in a non-local configuration fails at startup with a message naming the missing variable.
10. **Breaking change announced.** `CHANGELOG.md` Unreleased contains an entry stating that MCP `initialize` requires a Bearer token and what clients must do.
11. **Restore behaviour decided and documented.** `docs/features/backup-restore.md` (or `docs/features/mcp.md`) states whether OAuth tables are in a backup and what an operator must do after restore; if a behaviour is claimed, a test demonstrates that a token revoked before the restore point is still refused afterwards.
12. **Behaviour preserved by the refactor.** All 19 intent tests named in the previous test report still exist and pass without their assertions being weakened: `cargo test --manifest-path apps/api/Cargo.toml --workspace` exits 0 and `cd apps/web && pnpm test` exits 0 (baseline: 206 web tests, `oauth_http` 8, `protocol` 6).
13. **Cleaner code, measurably.** In `apps/api/domain_auth/src/oauth/` and `apps/api/domain_mcp/src/`: `cargo build -p domain_auth -p domain_mcp` emits 0 warnings from those two crates (baseline: 3); no non-test function exceeds 60 lines (baseline: `mcp_post` 102, `authorize_post` 91, `issue_pair` 61); the role-lookup helper, the MCP resource URL helper and the writer/administrator role names are each defined once across the two crates (baseline: 2, 2, and re-declared).
14. **Lint not waived.** `pnpm lint` in `apps/web` and CI workflow `.github/workflows/ci-my-cms.yml` pass on the PR; any failure is recorded separately, not waived.
15. **Deploy stage done.** A PR for `feat/mcp-authoring` exists, CI is green, and a `review.md` with a release decision exists for this intent.

## Out of scope

- Enabling MCP content mutations, image generation, delete or bulk MCP tools.
- Replacing GoTrue as the CMS identity system, or adding an external identity provider.
- New OAuth features beyond what the previous spec chose (for example confidential clients, CIMD, new scopes), unless an open question below is answered to include them.
- Refactoring code the previous intent did not add or touch, except where needed to remove a duplication listed in section C. In particular, splitting the 1,997-line `apps/api/gateway/src/main.rs` is not assumed.
- Removing the legacy `mcp_<id>.<secret>` fallback credential.
- Weakening Host/TLS policy to make local or desktop clients connect (lessons 2026-12-04).
- Claiming conformance to a published OAuth/MCP profile beyond what tests and the named review support.

**Open questions for the human decider (not guessed):**

1. What does "ready to production" mean here: which environment is the target (docker-swarm, k8s, both), and is the finish line a merged PR, a released image, or a live deployment?
2. Who performs and signs the security review, and is a human review mandatory before release or may specific findings be accepted as residual risk?
3. Should the website (public site and/or admin app) use this OAuth server, or does it stay MCP-only? The previous intent and spec never decided this.
4. Is breaking existing MCP clients on `initialize` acceptable as is, or is a transition period or version note required? Which MCP clients must be proven to work?
5. Backup/restore: must OAuth tables be backed up and restored, or deliberately excluded so that restore forces re-authorization?
6. Rate limiting: is a single gateway instance behind a trusted proxy the production topology, or must limits hold across several instances?
7. How far may the refactor go: only the files the four commits touched, or also neighbouring older code in `domain_auth`, `domain_mcp` and `gateway`? Are the size limits in signal 13 the right bar?
8. Should this intent be parented to `improve-oauth-solution` (this intent's `state.json` currently has `"parent": null`), and should that intent be closed or kept open at `deploy`?
9. Is the security review gate the only condition for ever enabling MCP mutations, or is that a separate future intent?
