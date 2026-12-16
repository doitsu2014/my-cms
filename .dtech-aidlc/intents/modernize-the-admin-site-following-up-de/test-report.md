# Test report: Modernize four admin features to the redesign mockups

Branch `feat/admin-modernize`, HEAD `31bf3ce`, base `ed640e4` (`main` = merge-base `9cd6b00`). Run 2026-12-16. Verdict key: PASS (check run, evidence below), FAIL, NOT VERIFIED (a part of the criterion could not be checked here; what a human must check is stated). No application code, spec or plan was changed; the only file written is this report.

## Commands run

All in `/Users/ductranhuu/workspaces/doitsu-technology/my-cms/apps/web` unless marked (root).

| # | Command | Exit |
|---|---|---|
| 1 | `pnpm test` (vitest run, full suite) | 0 |
| 2 | `pnpm lint` (eslint .) | 0 |
| 3 | `pnpm build` (rsbuild build) | 0 |
| 4 | `pnpm vitest run src/app/admin/components` | 0 |
| 5 | `pnpm vitest run src/test` | 1 (`No test files found`: `src/test/` holds only `setup.ts`, no test files; the polyfill in it is exercised by every dialog test in rows 1, 4, 6, 8, 9) |
| 6 | `pnpm vitest run src/app/admin/users` | 0 |
| 7 | `pnpm vitest run src/App.test.tsx` | 0 |
| 8 | `pnpm vitest run src/App.admin-routes.test.tsx` | 0 |
| 9 | `pnpm vitest run src/app/admin/backup` | 0 |
| 10 | `pnpm vitest run src/app/admin/authorization` | 0 |
| 11 | `pnpm vitest run src/app/admin/mcp` | 0 |
| 12 | `npx tsc --noEmit -p .` (extra, not in plan) | 2 (30 errors, all pre-existing, none in a file changed by this intent) |
| 13 (root) | `git diff main -- apps/web/src/App.tsx \| wc -l` | 0 lines of output |
| 14 (root) | `git diff --stat main -- apps/api apps/web/src/domains apps/web/src/schemas` | no output |
| 15 (root) | `git diff --stat main \| grep -iE "migration\|schema"` | no output |
| 16 (root) | `grep -rnE "(text\|bg\|border)-(gray\|slate\|green\|red\|blue)-[0-9]" apps/web/src/app/admin/{users,backup,authorization,mcp}` | no output |
| 17 (root) | `git diff main -- apps/web/package.json \| wc -l` | 0 lines of output |
| 18 (root) | `grep -rnE "Mockup only\|Preview banner state\|Preview jobs table state" apps/web/src` | no output |
| 19 (root) | extra: wider raw-palette grep over the four page folders (non-test `.tsx`: gray, slate, zinc, red, amber, green, blue, white, black, ... with `text/bg/border/ring/fill/stroke/from/to`) | no output |
| 20 (root) | extra: `grep -rnE "\.(skip\|only\|todo)\(\|xit\(\|xdescribe\(" apps/web/src` | no output (no skipped or focused tests) |

Notes on the commands: rows 4 to 11 are the plan's Proof rows split into single-path runs, because passing two paths in one quoted string matched no files in my shell. Row 5 is the only non-zero exit and is a filter that matches no test file, not a failing test. `pnpm build` writes `apps/web/dist/`, which is gitignored (`git status` shows only the untracked intent directory).

## Results

- Full suite (row 1): 46 test files passed, 325 tests passed, 0 failed, 0 skipped, 10.1 s. The mermaid-editor timeout noted as flaky did not occur in this run.
- Lint (row 2): no errors or warnings. Build (row 3): success, total 6953.9 kB.
- Targeted runs:

| Scope | Files | Tests |
|---|---|---|
| `src/app/admin/components` (incl. `modal-dialog.test.tsx`, `left-menu.test.tsx`, `admin-only-route.test.tsx`) | 10 | 24 |
| `src/app/admin/users` (`page.test.tsx`, `user-form.test.tsx`) | 2 | 21 |
| `src/App.test.tsx` | 1 | 3 |
| `src/App.admin-routes.test.tsx` | 1 | 7 |
| `src/app/admin/backup` | 12 | 110 |
| `src/app/admin/authorization` | 1 | 20 |
| `src/app/admin/mcp` | 1 | 11 |

- Diff size: 26 files under `apps/web/src` changed since `ed640e4` (2353 insertions, 655 deletions), all under `apps/web`; new files are `modal-dialog.tsx` (+test), `user-drawer.tsx`, `user-form.test.tsx`, `users/page.test.tsx`, `backup-summary.tsx` (+test), `App.admin-routes.test.tsx`. Not touched: `App.tsx`, `layoutMain.tsx`, `domains/`, `schemas/`, `apps/api/`, `package.json`, `job-list.tsx`, `job-detail.tsx`, `job-create-panel.tsx`, `instance-selector.tsx`, `backup-status-banner.tsx`, `use-oauth-grants.ts`.
- Restore safety diff check (spec critical risk): `git diff ed640e4..HEAD -- restore-panel.tsx` has no added or removed line that defines or edits `canStart`, `selectTarget`, the `startBackupRestore` call or the `confirm_target` payload; they appear only as context or as references in new markup (`disabled={!canStart}`). Guard behavior is covered by the stepper tests listed under AC-22 and AC-23.
- Type check (row 12): 30 `error TS` lines, all in files this intent did not touch (`rich-text-editor/tiptap-editor.tsx` 6, `blogs/page.tsx` 6, `infrastructure/graphQL/utilities.ts` 5, `rich-text-editor/toolbar/toolbar.tsx` 5, `categories/page.tsx` 4, `seo/head-assets/head-asset-form.tsx` 3, `infrastructure/utilities.ts` 1). Zero errors in any changed file. `pnpm build` does not type-check, so these do not fail the build.
- Tally: 34 criteria. PASS 27, FAIL 0, NOT VERIFIED 7 (AC-5, AC-6, AC-7, AC-8, AC-30, AC-31, AC-34). Every NOT VERIFIED criterion has its automated part passing where one exists; the unverified part needs a browser on a running stack or a PR description.

## Acceptance criteria check

Test paths are under `apps/web/src/`.

| AC | Verdict | Evidence |
|---|---|---|
| AC-1 | PASS | Row 13: `git diff main -- apps/web/src/App.tsx` is empty (App.tsx is not in the diff at all). `components/admin-only-route.test.tsx` passes in row 4 (24 tests, 10 files). |
| AC-2 | PASS | `App.admin-routes.test.tsx:65` `a Writer gets the permission alert on %s` for `/admin/users`, `/admin/users/create`, `/admin/users/edit/abc`, `/admin/backup` (also asserts no fetch). `:76` neither role gets the insufficient-role alert on `/admin/authorization` and `/admin/mcp`. `authorization/page.test.tsx:233` (Writer: badge, no Approve) and `:241` (Administrator: approve and withdraw approval). All pass (rows 8, 10). |
| AC-3 | PASS | Rows 14 and 15: no output; no path under `apps/api/`, `apps/web/src/domains/`, `apps/web/src/schemas/` or a migration/schema file in the diff. |
| AC-4 | PASS | Row 16: no output. Row 19 (wider palette incl. white/black/amber etc.) also no output. Row 17: `package.json` diff is empty. |
| AC-5 | NOT VERIFIED | Needs every Design §5 action run on a local stack. No my-cms stack is running here (the only containers up belong to another project) and no admin login exists in this session. Automated proxies pass: create/edit/reset/delete user (`users/page.test.tsx`, `user-form.test.tsx`), create backup / job drawer / restore start (`backup/page*.test.tsx`, `restore-panel.test.tsx`), approve / revoke / issue / revoke credential (`authorization/page.test.tsx`), copy URL (`mcp/page.test.tsx`). Human must run each action once against real services and compare errors with `main`. |
| AC-6 | NOT VERIFIED | Needs side-by-side screenshots of dashboard, blogs, categories, media, SEO head assets vs `main`; not possible without a running app. Code diff since `ed640e4` for the shell: `top-bar.tsx` navbar gets `sticky top-0 z-30 -mx-6 px-6 border-b border-base-300` and the `divider my-0` line is removed (about 1rem less vertical space on every admin page, accepted in plan Step 2); `left-menu.tsx` aside gets `border-r border-base-300`; `layout.tsx` `drawer-side` gets `z-40` (the plan's conditional fallback; not hand-checked at 375px, see Gaps). `layoutMain.tsx` is untouched. |
| AC-7 | NOT VERIFIED | Test part PASS: `users/page.test.tsx:236` Escape closes the drawer, drops the param, returns focus to the row; `users/page.test.tsx:156` delete confirm is `role="alertdialog"` with Cancel focused; `authorization/page.test.tsx:207` revoke confirm with Cancel focused; `components/modal-dialog.test.tsx:25` Escape closes and focus returns to the opener. Review part not done: axe-core serious/critical check on the four pages in `emerald` and `dark` needs a browser with devtools. Real focus trap, inert background and top layer are native-dialog behavior that jsdom only imitates (plan Risks). |
| AC-8 | NOT VERIFIED | Needs 375px and 1280px browser checks. Code inspection only: drawers use `modal-box w-full sm:w-[520px] max-w-none h-full` (`users/user-drawer.tsx:33`, `backup/page.tsx:157`); users table hides Phone and Created below `md` (`users/page.tsx:391,401,438,447`) inside `overflow-x-auto` (`:347`); restore tables use `overflow-x-auto`; MCP steps are `grid-cols-1 lg:grid-cols-3`. Not proof of "no horizontal page scroll". |
| AC-9 | PASS | `users/page.test.tsx:214` row opens `?user=<id>` over the unchanged list, New user opens `?user=new`. |
| AC-10 | PASS | `users/page.test.tsx:258` unknown id toasts and removes the param; `users/user-form.test.tsx:108` (404 gives "Failed to load user" + `onLoadError`) and `:115` (reject gives "Error loading user"). |
| AC-11 | PASS | `App.admin-routes.test.tsx:89` (`/admin/users/create` gives `/admin/users?user=new`, dialog "New user", `history.length` unchanged) and `:99` (`/admin/users/edit/abc` gives `?user=abc`, dialog "abc@example.com", history unchanged). |
| AC-12 | PASS | `users/page.test.tsx:92`: Total 12; Writer chip count 9 and 9 rows (page 1 holds all 9 at 10 per page), Total still 12; Banned chip gives 2 rows; full-name search "quarterm" gives 1 row; Clear resets chips and search. |
| AC-13 | PASS | `users/page.test.tsx:125`: 10 rows, "Showing 1–10 of 12 users", "Page 1 of 2"; Next gives 2 rows, "Showing 11–12 of 12 users", "Page 2 of 2". |
| AC-14 | PASS | Row: `users/page.test.tsx:139` ("You" badge, Delete disabled, visible "You can't delete your own account"; other row enabled). Drawer: `users/page.test.tsx:266` and `:276`; form: `users/user-form.test.tsx:123` (ban toggle disabled and reason visible only for self). |
| AC-15 | PASS | `users/user-form.test.tsx:49` (empty create: summary plus inline errors, no POST), `:62` (valid create: same body shape, password toast, `onDone`), `:85` (reset password: `POST /users/:id/reset-password`, temporary-password toast). `users/page.test.tsx:286` create posts, drawer closes, list refetches. |
| AC-16 | PASS | `users/page.test.tsx:156` (row menu: confirm opens, no DELETE until Confirm, then exactly one) and `:303` (drawer Delete user: confirm on top, DELETE only after Confirm, drawer closes). |
| AC-17 | PASS | `users/page.test.tsx:175` skeleton, "No users yet", "No users match your filters", "Could not load users.". |
| AC-18 | PASS | `backup/components/backup-summary.test.tsx:49` (Degraded with icon, newest succeeded backup date, instances 3, recent job count) and `:74` ("None in recent jobs", "Unavailable" when lists fail). `backup-status-banner.test.tsx` passes (row 9). |
| AC-19 | PASS | `backup/page.status.test.tsx:145` `ac19_backups_tab_is_default_and_only_the_active_panel_is_in_the_dom`. |
| AC-20 | PASS | `backup/page.test.tsx:137` (disabled gives no Create backup button) and `:155` (dialog with selector and create control; creating closes it and opens the job drawer). |
| AC-21 | PASS | `backup/page.status.test.tsx:171` job opens in a drawer, Download only for an eligible succeeded backup; `:108`, `:194`. `job-list.test.tsx` and `job-detail.test.tsx` are unmodified and pass (row 9). |
| AC-22 | PASS | `backup/components/restore-panel.test.tsx:223` (Continue disabled with no target; step 2 after target; step 3 after upload; `rejected` preflight keeps Continue disabled; `passed` unlocks step 4). |
| AC-23 | PASS | `restore-panel.test.tsx:249` (typed text one char short and wrong case keep Start disabled, exact match enables; changing target clears package, verdict, confirmation; red `border-error` danger zone), `:275` (`startBackupRestore` payload `{ package_id, target_instance_id, confirm_target: 'local-1' }`), `:284` (production: "Restore is disabled for production.", cannot leave step 1), `:293` (re-upload does not jump ahead). Pre-existing guard cases at `:94` to `:208` still pass; only markup selectors changed. |
| AC-24 | PASS | Row 18: no output. |
| AC-25 | PASS | `authorization/page.test.tsx:280` (name, verification icon and text, connected and last-used dates) and `:299` (empty state links to `/admin/mcp`). |
| AC-26 | PASS | `authorization/page.test.tsx:306` (Approve has no `btn-error`, Revoke has it) and `:207` (alert dialog, Cancel focused, revoke only after confirm). Rest of `authorization/page.test.tsx` passes (20 tests, row 10). |
| AC-27 | PASS | `authorization/page.test.tsx:317` (collapsed `details`, text badges, Revoke only for active) and `:137`. |
| AC-28 | PASS | `authorization/page.test.tsx:336` (value shown once with warning; "I've copied it" removes it from the DOM, no re-show control) and `:118`. `dismiss = () => setSecret(null)` at `authorization/use-mcp-credentials.ts` (diff, +3 lines). |
| AC-29 | PASS | `mcp/page.test.tsx:165` (URL field and labelled Copy), `:175` (`writeText` called with the URL, "Copied" toast, error toast when the clipboard rejects). Code: `mcp/page.tsx:39` `getApiUrl('/mcp')`, `:9-17` copy handler. Existing `mcp/page.test.tsx` cases pass (11 tests, row 11). |
| AC-30 | NOT VERIFIED | Test part PASS: `mcp/page.test.tsx:193` three production steps and the Authorization link. Layout review not done: needs screenshots at 1280px (horizontal) and 375px (stacked). Code inspection: `mcp/page.tsx:119` `<ol className="grid grid-cols-1 lg:grid-cols-3 gap-4">`, consistent with the criterion but not rendered. |
| AC-31 | NOT VERIFIED | Test part PASS: `mcp/page.test.tsx:205` every client tab contains the real server URL, never `example.com`, and arrow keys move between tabs. Review part open: the PR description with source URLs does not exist yet (Deploy stage). Code: `mcp/page.tsx:25` records one official source, `https://docs.anthropic.com/en/docs/claude-code/mcp`, for the Claude Code command `claude mcp add --transport http my-cms <url>`; Claude Desktop, Cursor and Generic use the generic wording (`mcp/page.tsx:19-20,28-31`). The reviewer must confirm the PR description lists that URL, and should check the URL itself (not fetched here). |
| AC-32 | PASS | `mcp/page.test.tsx:228` "View connected apps" link to `/admin/authorization`, Technical details contain `/.well-known/oauth-protected-resource/mcp` and the upgrade note; `:134`. |
| AC-33 | PASS | Rows 1 to 3: `pnpm test`, `pnpm lint`, `pnpm build` all exit 0. |
| AC-34 | NOT VERIFIED | Side-by-side with `design/pages/admin-redesign/{users,backup,authorization,mcp-connect}.html` in `emerald` and `dark` needs a browser and the running app; not done. Structural presence is covered by the tests above (stats, chips, drawers, tabs, stepper, hero card, steps, client tabs), but visual fidelity and both themes are not checked. |

## Gaps

Unverified criteria (a human must check):
- AC-5: run each action in the spec's Design section 5 once on a local stack (users create/edit/reset/delete/filter; backup create/refresh/select/download/restore; authorization approve/revoke/issue/copy/revoke credential; MCP copy and link) and compare any server error with `main`.
- AC-6: side-by-side screenshots of dashboard, blogs, categories, media, SEO head assets vs `main`. Expect only the sticky bordered top bar, the sidebar right border, and about 1rem less space where the `divider` was removed.
- AC-7: axe-core in a browser on `/admin/users`, `/admin/backup`, `/admin/authorization`, `/admin/mcp` in `emerald` and `dark`; also real focus trap and Esc in the native dialogs.
- AC-8: 375px (no horizontal page scroll, full-width drawers) and 1280px (520px drawers) on all four pages. Also check at 375px that the open mobile sidebar covers the sticky top bar; `layout.tsx` got `z-40` on `drawer-side` as the plan's fallback, not hand-verified.
- AC-30: MCP steps horizontal at 1280px, stacked at 375px.
- AC-31: PR description must list the official source URL for the Claude Code command (cited in `mcp/page.tsx:25`; not fetched here).
- AC-34: visual comparison with the four redesign mockups in both themes.

Known non-blocking review notes (from the Build review, not fixed here):
- Delete confirm can be closed (Esc or backdrop) while `DELETE` is in flight (`users/page.tsx` ~566; Cancel is disabled but `onClose` is wired to `cancelDelete`).
- Enter in the Reset password input submits the surrounding user form, because the dialog is rendered inside the `<form>` (`users/user-form.tsx` ~506).
- Focus after cancelling the delete confirm opened from a row menu is not asserted by any test.
- Table rows have no `aria-label`; the row-menu summary does (`Actions for {email}`).
- The job drawer closes if the selected job leaves the list.
- Self-ban is blocked only in the UI; `modify_handler.rs` does not block it (pre-existing, spec critical risk; needs human acceptance or a follow-up intent).
- About 30 TypeScript errors exist in other files (30 counted, none in files this intent changed); `pnpm build` does not type-check them.
- `mermaid-editor` test has a known flaky timeout; it passed in this run, so it stays unconfirmed either way.

Additional observations from this run:
- R-G6 asks for 44px standalone actions; the row-menu trigger is `btn btn-ghost btn-sm btn-square` (`users/page.tsx:453`) and the drawer close buttons use `btn-sm` (e.g. `backup/page.tsx:159`), which DaisyUI renders at 2rem (32px). No AC asserts target size, so this is not scored, but a human should check it against DESIGN.md section 4.2.
- Browser behavior (focus trap, inert background, top layer, backdrop click) is only imitated by the jsdom polyfill in `src/test/setup.ts`; no test runs against a real browser.
- The plan's Proof row `pnpm vitest run src/app/admin/components src/test` exits 1 as written, because `src/test` contains no test file; the components half passes.
- `docs/` and the Postman collection were not checked for needed updates (not part of the criteria).
