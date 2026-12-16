# Plan: Please design and implement new menu / feature for authorization aspects management, in current behavior, it supports only MCP feature, and present in MCP connect page, break them out to separate the responsibility.

From: intent.md, spec.md (revision fnv1a64:19813472cbfcd857:20602), code at commit 54e8786 <!-- revision or date of the inputs this plan was made from -->

## Steps
<!-- 1. Step — what changes. Ordered. Mark steps that can run in parallel. -->

All web commands run from `apps/web`; the Rust command runs from `apps/api`. No commits or pushes. All changes stay uncommitted in the working tree; Build evidence is the diff from HEAD (staged, unstaged, untracked). All steps run in this one working tree, in order 1 to 5. No API, schema, data or Postman change.

1. **Split the page: move Connected apps and Fallback credentials to a new Authorization page** (AC3, AC4, AC5, AC6, AC7, AC8, AC9; part of AC12). Do this as one change, because moving the hooks breaks the old page's imports until it is trimmed.
   1. Tests first:
      - Create `apps/web/src/app/admin/authorization/page.test.tsx` by copying the header of `apps/web/src/app/admin/mcp/page.test.tsx` (lines 1-80: `auth` object, the three `vi.mock` calls, `grantX`, `grantExpired`, `stubFetch`, `json`), importing `AdminAuthorizationPage from './page'`, and rendering it in a `MemoryRouter` at `/admin/authorization` with routes `/admin/authorization` and `/admin/login` ("login page content"). `describe('Authorization page')` with `beforeEach` identical to today's.
      - Move (cut from `mcp/page.test.tsx`, paste unchanged except the render helper) these 11 tests, with the `activeRow` constant they use: `shows issue success secret once labelled`; `keeps fallback credentials collapsed, with badge, created and expiry dates`; `keeps the row and shows an error when revoke fails`; `reports a list request that rejects`; `lists connected apps with "—" and "Never" for missing dates`; `shows the empty state for no connected apps`; `shows an error state when connected apps cannot load`; `revokes only after confirmation, with Cancel focused first`; `shows the approval badge but no Approve action to writers`; `lets an administrator approve and withdraw approval of an app`; `shows an error when approval fails`.
      - Add to the Authorization test file:
        - `shows the Authorization heading, both sections and no set-up content` (AC3): headings "Authorization", "Connected apps", "Fallback credentials" present; `queryByRole('heading', { name: 'Connect an app' })` is null; `queryByLabelText('MCP server URL')` is null.
        - `shows insufficient role and requests nothing` (AC9): roles `[]`, alert matches `/insufficient current role/i`, and the `stubFetch()` mock `not.toHaveBeenCalled()`.
        - `redirects unauthenticated visitors to login with from` (AC9): `authenticated = false`, "login page content" shown.
        - `shows loading` (AC9): `loading = true`, text `/loading authorization/i`.
      - In `mcp/page.test.tsx` keep `documents oauth discovery and forbids gotrue jwt paste inside Technical details`, `shows insufficient role`, `redirects unauthenticated visitors to login with from`, `shows loading`, `shows the MCP server URL with a labelled copy button`. Replace `has the three blocks, numbered steps and no upgrade-note alert (S6)` with:
        - `shows only set-up content and no authorization controls (S6)` (AC7): role Administrator; `stubFetch` routes `GET /oauth/grants` -> `[grantX]` and `GET /mcp/credentials` -> `[activeRow-like row]` (so a regression would render rows); heading "Connect an app" present; `queryByRole('heading', { name: 'Connected apps' })` and `{ name: 'Fallback credentials' }` null; list "Connect steps" is an `OL` with 3 `li`; `queryByRole('note')` null; no button matching `{ name: /^Revoke$/ }`, `{ name: /^Remove$/ }` (exact, so it does not match "Remove approval"), `{ name: /^Approve/ }`, `{ name: /^Remove approval/ }`, `{ name: /issue mcp credential/i }`; after `await new Promise((r) => setTimeout(r, 0))`, `fetchMock.mock.calls.some(([u]) => /\/oauth\/grants|\/mcp\/credentials/.test(String(u)))` is `false`. Then `unmount()`, set roles to `[UserRoleEnum.Writer]`, `fetchMock.mockClear()`, render again and repeat the same assertions (spec: "Given a writer").
        - `shows the initialize upgrade note` (AC8; this exact name also makes the existing reference at `docs/features/mcp.md:45` correct again): `within(steps).getByRole('link', { name: 'Authorization' })` has `href="/admin/authorization"`; the Technical details `<details>` text matches `/initialize.*requires a Bearer token/i`, contains `a[href="/admin/authorization"]` (query via `details.querySelector`, since the closed `<details>` may hide content from role queries), and does not match `/below/i`.
      - Run `pnpm vitest run src/app/admin/authorization src/app/admin/mcp` and see the new/changed tests fail (page does not exist yet).
   2. Code:
      - `git mv apps/web/src/app/admin/mcp/use-oauth-grants.ts apps/web/src/app/admin/authorization/use-oauth-grants.ts` and the same for `use-mcp-credentials.ts`. Content unchanged (they import only `react` and `@/` paths).
      - Create `apps/web/src/app/admin/authorization/page.tsx`, `export default function AdminAuthorizationPage()`: cut from `mcp/page.tsx` `formatDate`, `credentialStatus`, `BADGE`, `ConfirmRevoke`, the hook calls (`useMcpCredentials(authenticated && allowed)`, `useOAuthGrants(authenticated && allowed)`, called before any early return, as today), `pending` state, the gate (lines 83-101) with loading text "Loading authorization…", `<Navigate to="/admin/login?from=/admin/authorization" replace />`, alert "Insufficient current role. Writer or administrator is required to manage authorization.", the `confirm` handler, the "Connected apps" `<section>` (lines 164-238, including the `isAdmin &&` guard around Approve / Remove approval), the "Fallback credentials" `<details>` (lines 240-307) and the `pending && <ConfirmRevoke …/>` block. Header: `<h1 className="text-2xl font-bold mb-1">Authorization</h1>` and `<p className="text-gray-500">Apps and credentials that can act on your CMS on your behalf.</p>`. The secret Copy button calls `navigator.clipboard.writeText(secret)` inline. Wrapper classes unchanged (`p-4 max-w-3xl mx-auto w-full space-y-6`).
      - Trim `apps/web/src/app/admin/mcp/page.tsx`: remove the hook imports and calls, `formatDate`, `credentialStatus`, `BADGE`, `ConfirmRevoke`, `pending`, `confirm`, the two moved sections, the dialog block, and now-unused imports (`useEffect`, `useRef`, `useState`, the `type` imports). Keep `copyText`, `getApiUrl`, the gate (loading text "Loading MCP connect…" unchanged; role alert becomes "Insufficient current role. Writer or administrator is required to connect MCP apps."), header, "Connect an app" section and Technical details. Import `Link` from `react-router-dom` (beside `Navigate`). Step 3 becomes `Done. The app appears under <strong>Connected apps</strong> on the <Link to="/admin/authorization" className="link">Authorization</Link> page.` The upgrade note ends `(or use a fallback credential from the <Link to="/admin/authorization" className="link">Authorization</Link> page).` No redirect.
   3. Run `pnpm vitest run src/app/admin/authorization src/app/admin/mcp` (all pass) and `pnpm lint` (exit 0). Leave changes uncommitted.

2. **Route and menu entry** (AC1, AC2). Depends on step 1.
   - Test first in `apps/web/src/app/admin/components/left-menu.test.tsx`: `it('shows Authorization and MCP connect to writers in Administration')`: set `auth.userInfo.roles = [UserRoleEnum.Writer]`, render `LeftMenu` in `MemoryRouter`, `const admin = screen.getByText('Administration').closest('details')!`; `within(admin).getByRole('link', { name: 'Authorization' })` has `href="/admin/authorization"`; `within(admin).getByRole('link', { name: 'MCP connect' })` has `href="/admin/mcp"`. Import `within` from `@testing-library/react`.
   - `apps/web/src/app/admin/components/left-menu.tsx`: add `<li><MenuItem displayName="Authorization" slug="/admin/authorization" /></li>` directly before the "MCP connect" `<li>`, unconditional.
   - `apps/web/src/App.tsx`: `import AdminAuthorizationPage from './app/admin/authorization/page';` next to the `AdminMcpConnectPage` import (line 26), and before the `/admin/mcp` route (line 53) add `<Route path="/admin/authorization" element={<ProtectedRoute><AdminLayout><AdminAuthorizationPage /></AdminLayout></ProtectedRoute>} />`. No `AdminOnlyRoute`.
   - Run `pnpm vitest run src/app/admin/components/left-menu.test.tsx`, `grep -n '/admin/authorization' src/App.tsx` (one route line, no `AdminOnlyRoute`), `pnpm lint`. Leave changes uncommitted.

3. **Consent page copy** (AC11). Run after step 2, in the same working tree. Skip this step and AC11 if the product owner rejects open point P1.
   - Test first: in `apps/api/domain_auth/src/api/oauth/consent_page.rs`, test `script_in_client_name_is_escaped`, after `let html = consent_html(...)` add `assert!(html.contains("Admin › Authorization."));` and `assert!(!html.contains("MCP connect"));`. Run `cargo test -p domain_auth consent_page` in `apps/api`, see it fail.
   - Change line 272 to `... You can revoke it any time in Admin › Authorization.</p>`. No logic change.
   - Run `cargo test -p domain_auth consent_page` (pass) and `grep -n "MCP connect" apps/api/domain_auth/src/api/oauth/consent_page.rs` (no output). Leave changes uncommitted.

4. **Docs and changelog** (AC10). Run after step 3, in the same working tree. Wording as in spec.md Design table, "Docs (R6)" row:
   - `docs/features/mcp.md` line 28: "revoke it again from **Authorization** (`/admin/authorization`)"; line 29: "**Connected apps** (`/admin/authorization`) …", keep the sentence "Fallback `mcp_` credentials sit below in a collapsed section.", add "The MCP connect page (`/admin/mcp`) only shows the server URL and set-up steps."; line 30: "from **Authorization** (`/admin/authorization`)". Line 45 needs no edit: step 1 names the mcp test `shows the initialize upgrade note`, which that line already cites.
   - `docs/architecture/software-architecture.md` line 47 (`domain_auth` row): "Connected apps, managed in the admin **Authorization** page `/admin/authorization`".
   - `docs/features/backup-restore.md` line 212: replace the `**MCP connect**` pointer with "tại trang **Authorization** (`/admin/authorization`)".
   - `docs/features/mcp-security-review.md` line 11: add `apps/web/src/app/admin/authorization/` to the file scope list.
   - `CHANGELOG.md` `[Unreleased]` > `### Changed` (line 10): add "Admin: Connected apps, app approval and fallback MCP credentials moved from **MCP connect** to the new **Authorization** page (`/admin/authorization`)."
   - `docs/plans/` is not edited.
   - Run the two AC10 greps (see Proof) and read each hit. Leave changes uncommitted.

5. **Full verification** (AC12, AC2 manual, AC13 manual). No code change unless a check fails; then fix the file in the working tree (still uncommitted) and update this plan if the fix deviates from it.
   - `pnpm test` and `pnpm lint` in `apps/web`, both exit 0.
   - Compare the `it(` lists: every name removed from `mcp/page.test.tsx` appears in `authorization/page.test.tsx`, except `has the three blocks, numbered steps and no upgrade-note alert (S6)`, whose checks are now split between `shows only set-up content and no authorization controls (S6)` and `shows the initialize upgrade note` (mcp) and `shows the Authorization heading, both sections and no set-up content` (authorization).
   - Manual AC2 / AC13 on a running stack (normally done by the Test stage): writer opens Admin > Authorization, sees the heading; connects an MCP client, revokes it there, then `POST /mcp` with its token returns 401; administrator approves on Authorization, consent page shows "verified by your admin", after Remove approval "not verified".

Order: steps run one after another in this working tree, 1 to 5. No separate worktrees or parallel runs.

## Files touched
<!-- path — reason -->

- `apps/web/src/app/admin/authorization/page.tsx` (new) — `AdminAuthorizationPage`: gate + Connected apps + Fallback credentials, moved code (R2, R3, R5).
- `apps/web/src/app/admin/authorization/use-oauth-grants.ts` — `git mv` from `mcp/`, unchanged.
- `apps/web/src/app/admin/authorization/use-mcp-credentials.ts` — `git mv` from `mcp/`, unchanged.
- `apps/web/src/app/admin/authorization/page.test.tsx` (new) — 11 moved tests + 4 new (AC3-AC6, AC9).
- `apps/web/src/app/admin/mcp/page.tsx` — trimmed to set-up only; step 3 and upgrade note link to `/admin/authorization` (R4).
- `apps/web/src/app/admin/mcp/page.test.tsx` — moved tests removed; S6 test replaced by two (AC7, AC8).
- `apps/web/src/App.tsx` — `/admin/authorization` route (R1, R5).
- `apps/web/src/app/admin/components/left-menu.tsx` — "Authorization" menu entry (R1).
- `apps/web/src/app/admin/components/left-menu.test.tsx` — writer sees both links (AC1).
- `apps/api/domain_auth/src/api/oauth/consent_page.rs` — line 272 copy + two asserts in `script_in_client_name_is_escaped` (AC11).
- `docs/features/mcp.md`, `docs/architecture/software-architecture.md`, `docs/features/backup-restore.md`, `docs/features/mcp-security-review.md`, `CHANGELOG.md` — point authorization actions at the new page (R6, AC10).

## Risks
<!-- What this change could break, the riskiest step, and options considered and rejected. -->

- **What could break.**
  - Writers locked out of revoking their apps if the new route is wrapped in `AdminOnlyRoute` or the gate checks only Administrator. Guarded by AC2 grep and AC9 / moved writer tests.
  - Approve / Remove approval shown to writers if the `isAdmin &&` guard is lost in the move. The API still refuses (administrator mount), so this exposes a button, not data; AC6 tests both roles.
  - Hooks called after an early return (rules-of-hooks) or with `enabled` not tied to `authenticated && allowed`, causing requests for users without a role. Keep the original call order; AC9 asserts no `fetch`.
  - The MCP page still fetching grants / credentials if an import survives; `pnpm lint` (unused imports) and AC7's fetch assertion catch it.
  - Secret leaking beyond component state: code moves verbatim, AC5 covers shown-once.
  - Bookmarks to `/admin/mcp` keep working (no redirect); users find a link in step 3.
  - `cargo test -p domain_auth` compiles the crate; an unrelated build break in the workspace would block AC11, not caused by this change.
- **Riskiest step: step 1.** It moves ~240 lines and two hooks and rewrites a shared test file in one change; a missed import or guard there is the only way to change behaviour. Mitigation: tests first, code cut verbatim, `pnpm lint` before moving on, reviewer diff of `it(` lists (AC12).
- **Options rejected.**
  - Shared hooks folder (`apps/web/src/hooks/…`) or leaving hooks in `mcp/` and importing across folders: only one page uses them now; `authorization/` owns them (spec YAGNI).
  - Copy-then-delete instead of `git mv`: loses file history for no gain.
  - Redirect `/admin/mcp` -> `/admin/authorization` or tabs on one page: contradicts decisions 2 and 5.
  - `AdminOnlyRoute` on the new route or a role filter on the menu item: writers must reach the page; menu filtering is a follow-up if wanted.
  - Splitting step 1 into "add page" then "trim old page": between the two halves the working tree would need a temporary cross-folder import or duplicated UI, and tests and lint would fail in between; doing both in one change is smaller and keeps the tree green at each check.
  - Editing `docs/features/mcp.md:45`: unnecessary, because the new mcp test takes the name that line already cites.
- **Open point P1 (from spec).** Step 3 changes consent page copy, which the intent lists as out of scope for behaviour. If the product owner says no, drop step 3 and AC11.

## Proof
<!-- What proves each step: tests (test-first for risky behavior), plus other evidence such as a screenshot against the approved mock. -->

| Step | AC | Proof (command, run where noted) |
|---|---|---|
| 1 | AC3, AC4, AC5, AC6, AC9 | `apps/web`: `pnpm vitest run src/app/admin/authorization` — 15 tests pass (11 moved, 4 new), seen failing first. |
| 1 | AC7, AC8 | `apps/web`: `pnpm vitest run src/app/admin/mcp` — 7 tests pass, incl. `shows only set-up content and no authorization controls (S6)` (exact `/^Remove$/`, no grants/credentials fetch) and `shows the initialize upgrade note`. |
| 1, 2 | lint | `apps/web`: `pnpm lint` exits 0. |
| 2 | AC1 | `apps/web`: `pnpm vitest run src/app/admin/components/left-menu.test.tsx` passes. |
| 2 | AC2 | `grep -n '/admin/authorization' apps/web/src/App.tsx` shows exactly one `<Route>` line without `AdminOnlyRoute`; manual: as a writer the page shows the "Authorization" heading. |
| 3 | AC11 | `apps/api`: `cargo test -p domain_auth consent_page` passes (seen failing first); `grep -n "MCP connect" apps/api/domain_auth/src/api/oauth/consent_page.rs` prints nothing. |
| 4 | AC10 | `grep -rn "admin/mcp\|MCP connect" docs/features docs/architecture apps/api/domain_auth/src` — every hit is about MCP set-up (expected remaining: `docs/features/mcp.md` line 29 set-up sentence and line 45 upgrade-note test reference, `mcp-security-review.md` line 11 MCP page path); none about connected apps, approval, revoke or fallback credentials. `grep -n "admin/authorization" docs/features/mcp.md docs/architecture/software-architecture.md docs/features/backup-restore.md docs/features/mcp-security-review.md CHANGELOG.md` — at least one line per file. |
| 5 | AC12 | `apps/web`: `pnpm test` exits 0 and `pnpm lint` exits 0; `it(` list comparison as in step 5. |
| 5 | AC13 | Manual on a running stack (Test stage): revoke on Authorization -> `POST /mcp` with old token = 401; approve / remove approval on Authorization -> consent page badge "verified by your admin" / "not verified". |

Visual check (optional): open `/admin/authorization` and `/admin/mcp` as writer and administrator and compare with `mockups/design-preview.html`.
