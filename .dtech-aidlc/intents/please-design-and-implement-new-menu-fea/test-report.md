# Test report: Please design and implement new menu / feature for authorization aspects management, in current behavior, it supports only MCP feature, and present in MCP connect page, break them out to separate the responsibility.

Tested on HEAD 54e8786 plus the uncommitted working tree (Build output). No product code, test or doc was changed by the tester; only this file was written. Raw logs: `/private/tmp/claude-501/s/740798281135/scratchpad/` (`web-test.log`, `web-lint.log`, `web-build.log`, `cargo.log`, `greps.log`).

## Commands run
- `cd apps/web && pnpm test` (`vitest run`) — exit 0
- `cd apps/web && pnpm lint` (`eslint .`) — exit 0
- `cd apps/web && pnpm build` (`rsbuild build`) — exit 0 (`dist/` is git-ignored)
- `cd apps/web && pnpm exec vitest run src/app/admin/mcp src/app/admin/authorization src/app/admin/components/left-menu.test.tsx --reporter=verbose` — exit 0 (per-test evidence for AC1, AC3-AC9)
- `cd apps/api && cargo test -p domain_auth consent_page` — exit 0
- `grep -n '/admin/authorization\|AdminOnlyRoute' apps/web/src/App.tsx` (AC2) — exit 0
- `grep -rn "admin/mcp\|MCP connect" docs/features docs/architecture apps/api/domain_auth/src` (AC10 first grep) — exit 0, 4 lines
- `grep -n "admin/authorization" docs/features/mcp.md docs/architecture/software-architecture.md docs/features/backup-restore.md docs/features/mcp-security-review.md CHANGELOG.md` (AC10 second grep) — exit 0, every file matches
- `grep -n "MCP connect\|Authorization" apps/api/domain_auth/src/api/oauth/consent_page.rs` (AC11) — exit 0, only the negative assert at line 400 names "MCP connect"
- `grep -rn "MCP connect"` over md/ts/tsx/rs outside `docs/plans`, `.dtech-aidlc`, `target`, `dist` (extra stale-pointer sweep) — exit 0, no stale pointer found

## Results
- Web suite: 41 files, 272 tests, all passed (8.73 s). The known flaky `mermaid-editor.test.tsx` passed on the first run, so no rerun was needed.
- Targeted run of the three affected files: 25 tests passed (left-menu 3 shown in the filtered output, `mcp/page.test.tsx` 7, `authorization/page.test.tsx` 15).
- Lint: no errors or warnings reported (only an unrelated `baseline-browser-mapping` data-age notice).
- Build: succeeded.
- API: `cargo test -p domain_auth consent_page` passed; the consent-page test asserts `html.contains("Admin › Authorization.")` (line 399) and `!html.contains("MCP connect")` (line 400).
- No failures, no reruns, no flakiness observed.

## Acceptance criteria check
- AC1 — pass. `left-menu.test.tsx` "shows Authorization and MCP connect to writers in Administration" passed: within the Administration `details`, link "Authorization" has `href="/admin/authorization"` and "MCP connect" has `href="/admin/mcp"`. Source: `left-menu.tsx:71` area (MCP connect) with the Authorization item added before it.
- AC2 — pass for the automated check, not checked for the manual part. `App.tsx:54` is the only `/admin/authorization` route: `<ProtectedRoute><AdminLayout><AdminAuthorizationPage /></AdminLayout></ProtectedRoute>`, no `AdminOnlyRoute` (the import at line 5 and the other routes use it, this one does not). Manual "writer sees the Authorization heading" was not run: see Gaps.
- AC3 — pass. `authorization/page.test.tsx` "shows the Authorization heading, both sections and no set-up content" (headings Authorization, Connected apps, Fallback credentials present; no "Connect an app" heading; no server URL field) and "lists connected apps with "—" and "Never" for missing dates".
- AC4 — pass. Tests "shows the empty state for no connected apps", "shows an error state when connected apps cannot load", "revokes only after confirmation, with Cancel focused first" passed.
- AC5 — pass. Tests "shows issue success secret once labelled", "keeps fallback credentials collapsed, with badge, created and expiry dates", "keeps the row and shows an error when revoke fails", "reports a list request that rejects" passed.
- AC6 — pass. Tests "shows the approval badge but no Approve action to writers", "lets an administrator approve and withdraw approval of an app", "shows an error when approval fails" passed.
- AC7 — pass. `mcp/page.test.tsx` "shows only set-up content and no authorization controls (S6)" passed for both administrator and writer: "Connect an app" heading present, no "Connected apps" / "Fallback credentials" heading, three steps in the "Connect steps" list, no Revoke / Remove / Approve / Remove approval / Issue MCP credential button, and `fetch` never called with `/oauth/grants` or `/mcp/credentials`. "shows the MCP server URL with a labelled copy button" and the Technical details test also passed.
- AC8 — pass. "shows the initialize upgrade note" passed: step 3 has link "Authorization" with `href="/admin/authorization"`, Technical details contains `a[href="/admin/authorization"]` and does not match /below/i. Source: `mcp/page.tsx:72-73` ("Done. The app appears under Connected apps on the ..." plus Link) and `:93`.
- AC9 — pass. "shows insufficient role and requests nothing", "redirects unauthenticated visitors to login with from", "shows loading" passed in `authorization/page.test.tsx`; the same three pass in `mcp/page.test.tsx`.
- AC10 — pass. First grep returns 4 lines, none describing authorization actions as living on the MCP page: `mcp-security-review.md:11` (file scope list names both the mcp and authorization folders), `mcp.md:29` (the sentence "The MCP connect page (`/admin/mcp`) only shows the server URL and set-up steps."), `mcp.md:45` (cites the MCP page test name "shows the initialize upgrade note", which still exists at `mcp/page.test.tsx:131`), and the consent-page negative assert. Second grep matches `mcp.md:28,29,30`, `software-architecture.md:47`, `backup-restore.md:212` (Vietnamese, "trang **Authorization** (`/admin/authorization`)"), `mcp-security-review.md:11`, `CHANGELOG.md:12,16,27`. The `[Unreleased]` entry at `CHANGELOG.md:12` matches the spec text. `docs/plans/` is untouched (not in `git status`).
- AC11 — pass. `cargo test -p domain_auth consent_page` exit 0. `consent_page.rs:272` reads "You can revoke it any time in Admin › Authorization."; the only "MCP connect" left in the file is the negative assert at line 400, as expected.
- AC12 — pass. `pnpm test` exit 0 and `pnpm lint` exit 0. Test-name comparison (HEAD `mcp/page.test.tsx` vs. now): all 17 original names are either still in `mcp/page.test.tsx` (documents oauth discovery..., shows insufficient role, redirects..., shows loading, shows the MCP server URL...) or exist verbatim in `authorization/page.test.tsx` (issue secret shown once; fallback collapsed with badge and dates; revoke failure; list failure; connected apps "—"/"Never"; empty; load error; revoke after confirmation; writer no Approve; admin approve/withdraw; approval failure). Two names were replaced as the spec directs: "has the three blocks, numbered steps and no upgrade-note alert (S6)" became "shows only set-up content and no authorization controls (S6)" and "shows the initialize upgrade note" was added.
- AC13 — not checked. Manual end-to-end check on a running stack (MCP client connect, revoke then `POST /mcp` returns 401, admin approve then consent page badge). The my-cms stack is not running: nothing listens on the gateway port 8989 (`curl` http code 000). The listeners on 5432, 5173 and 8080 belong to unrelated `dragonx-localhost-*` containers (page title "Dragon Capital"), not this repo, so they were not used. Starting this stack needs Supabase/GoTrue, a writer and an administrator login and an MCP client, which are credentials/config the tester does not have and must not change (host/TLS policy, `.dtech-aidlc/lessons.md`). Human action: start the stack with the repo's local commands, as a writer connect an MCP client, open Admin > Authorization, Revoke the app and confirm `POST /mcp` with its token returns 401; as an administrator Approve the app on Authorization and confirm the consent page shows "verified by your admin", then Remove approval and confirm "not verified".

## Gaps
- AC13 not checked (reason and human steps above). The manual part of AC2 (writer opens `/admin/authorization` in a real browser and sees the heading) is also unchecked; the route wiring is verified by grep and the page by Vitest only.
- Coverage is unit/jsdom only: no test renders `App.tsx` routing to prove a writer reaches `/admin/authorization` through `ProtectedRoute`/`AdminLayout`; that rests on the route line and the per-page gate tests.
- `consent_page` cargo test filter ran only the consent-page tests of `domain_auth` (other crates' suites and the full `cargo test` were not requested and were not run).
- Visual check not done: the design mockup (`mockups/design-preview.html`) was not compared to the running UI, and the mobile drawer layout was not looked at.
- Flaky tests: none observed (mermaid-editor passed first time).
