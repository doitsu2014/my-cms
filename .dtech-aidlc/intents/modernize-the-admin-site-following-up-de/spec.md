# Spec: Modernize four admin features to the redesign mockups

Intent: [`intent.md`](intent.md). Visual and UX change only for `/admin/users`, `/admin/backup`, `/admin/authorization`, `/admin/mcp` in `apps/web`. No backend, API contract or schema change. Reference mockups: `design/pages/admin-redesign/` (redesign) and `design/pages/admin/` (current production).

## Requirements

Trace: **P** = intent Problem bullet (P-U Users, P-B Backup, P-A Authorization, P-M MCP), **O** = Outcome, **D1..D5** = intent binding decisions.

### Shared (shell, guards, stack)

| ID | Requirement | Trace |
|---|---|---|
| R-G1 | Route and role guards stay exactly as in `apps/web/src/App.tsx` today: `/admin/users`, `/admin/users/create`, `/admin/users/edit/:id`, `/admin/backup` wrapped in `ProtectedRoute` + `AdminOnlyRoute`; `/admin/authorization`, `/admin/mcp` wrapped in `ProtectedRoute` only, with the in-page Writer-or-Administrator check unchanged; OAuth client Approve / Remove approval rendered for Administrators only. | D2, O |
| R-G2 | No change to backend services, API calls, request payloads, or the `apps/web/src/domains/*` API functions and schemas. All data shown is what the pages already load, or derived client-side from it. | D2 |
| R-G3 | Only DaisyUI 5 + Tailwind 4 classes and theme variables, `emerald` / `dark` themes, Roboto. No raw palette colors (`text-gray-500` on the Authorization/MCP pages is replaced by `text-base-content/60`). No new npm dependency. | D3, DESIGN.md §2.6 |
| R-G4 | Every action available on the four production pages today remains reachable (inventory in Design §5). | O |
| R-G5 | Shared shell: chrome-only refinements from `admin-redesign/_layout.js` apply to the whole admin (sticky top bar with bottom hairline, sidebar right hairline). Content-area changes (max width, spacing) apply only to the four pages, inside their own page wrapper. Other admin pages render the same content as before. | D1, open question 1 |
| R-G6 | Accessibility per DESIGN.md §4.2 on all four pages: AA contrast in both themes, visible DaisyUI focus outline, 44px standalone actions, status never by color alone (icon or text with every badge), drawers/dialogs are modal with focus moved inside, Esc closes, focus returns to the opener. | DESIGN.md §4.2 |
| R-G7 | Responsive: usable at 375px and at >=1280px widths. Drawers take full width below `sm`; tables drop secondary columns below `md`. | O |

### Users (`/admin/users`)

| ID | Requirement | Trace |
|---|---|---|
| R-U1 | A right-side detail drawer is the main create and edit UI. Clicking a row (or its Edit menu item) opens the drawer for that user; "New user" opens the drawer with the new-user form. The list, filters, search, sort and page stay as they were behind the drawer. | P-U, D4 |
| R-U2 | Drawer state is addressed by the query parameter `user`: `?user=new` (create) or `?user=<id>` (edit). Opening/closing the drawer updates the URL with `replace`, keeping other state. An unknown id shows the existing "Failed to load user" error toast and closes the drawer. | D4, open question 2 |
| R-U3 | `/admin/users/create` redirects (replace) to `/admin/users?user=new`; `/admin/users/edit/:id` redirects (replace) to `/admin/users?user=<id>`. Both stay behind `AdminOnlyRoute`. | D4 |
| R-U4 | Summary stats (Total, Administrators, Writers, Banned) and one-click filter chips for Role (All / Administrator / Writer) and Status (All / Active / Banned) with live counts, next to a search that matches email or full name. Clear resets search and chips. | P-U |
| R-U5 | Result count text is computed from the rows actually shown: `Showing {from}–{to} of {filtered} users` and `Page {n} of {pages}`, consistent with the pager (10 per page). No "Showing 12 of 12" against 10 rows. | D5 |
| R-U6 | On the signed-in admin's own row and drawer: a "You" badge; Delete (row menu and drawer danger zone) and the Ban toggle stay visible but disabled, with the visible reason text "You can't delete your own account" / "You can't ban your own account" (not only a `title` tooltip). | P-U, D2 |
| R-U7 | Drawer content keeps the production form: Identity (email, full name, phone), Credentials (password on create only), Role, and on edit Account status (ban toggle) and Reset password (existing dialog asking the admin for a new password, then the existing toast showing the temporary password). Validation errors show inline plus an error summary at the top of the create form. Save success: existing toast, drawer closes, list refreshes. Create success keeps the existing toast that shows the password once. | P-U, D2 |
| R-U8 | Delete always goes through the existing confirm modal, from either the row menu or the drawer danger zone. | D2 |
| R-U9 | Loading (skeleton rows), empty ("No users yet" + New user), no-match ("No users match your filters" + Clear) and fetch-error states are shown. | P-U |

### Backup (`/admin/backup`)

| ID | Requirement | Trace |
|---|---|---|
| R-B1 | A status summary replaces the single banner at the top: Health (from `useBackupStatus` state, icon + text), Last successful backup (newest `operation: 'backup'`, `status: 'succeeded'` job in the loaded list, or "None in recent jobs"), Instances (count + environment names from `listBackupInstances`), Recent jobs (count of loaded jobs, labelled "Recent jobs", not "last 7 days"). The existing `BackupStatusBanner` alert text (degraded, disabled reason, escalation owner) still shows below the summary whenever it shows today. | P-B |
| R-B2 | "Backups" and "Restore" are separate tabs (`role="tablist"`); Backups is the default. The routine task and the destructive one never share a scroll. | P-B |
| R-B3 | "Create backup" is a header primary action opening a dialog that contains the existing `InstanceSelector` + `JobCreatePanel`. It is hidden whenever `JobCreatePanel` is hidden today (`status.state === 'disabled'`). | P-B, R-G4 |
| R-B4 | Selecting a job opens the job detail in a right-side drawer (existing `JobDetail`, including Download only for eligible succeeded backups), instead of a panel under the table. The job list keeps its polling, refresh and selection behavior. | P-B |
| R-B5 | Restore is a 4-step stepper: 1 Choose target, 2 Upload package, 3 Preflight review, 4 Confirm. A step unlocks only when the previous is satisfied: target selected and restorable; package uploaded; preflight verdict `passed`. | P-B |
| R-B6 | Safety guards unchanged: Start restore enabled only when `preflight.verdict === 'passed'` and the typed text equals the target id exactly (existing `canStart`). Changing the target resets package, preflight and typed confirmation, and returns the stepper to step 2. Production targets show "Restore is disabled for production." and cannot be advanced past step 1. The typed-id confirmation sits alone in a red (`error`) danger zone in step 4. | D2 |
| R-B7 | No "Mockup only" / preview-state control strip anywhere in the product. | D5 |

### Authorization (`/admin/authorization`)

| ID | Requirement | Trace |
|---|---|---|
| R-A1 | Connected apps render as rows: name, verification badge (icon + "verified by your admin" / "not verified"), Connected and Last used side by side, and a header count. Empty state links to `/admin/mcp`; header has a "Connect an app" link to `/admin/mcp`. | P-A |
| R-A2 | Approve / Remove approval (Administrators only, unchanged rule) is a neutral `btn-ghost` control placed apart from Revoke/Remove, which is `btn-error btn-outline`. Revoke/Remove always opens the existing `ConfirmRevoke` alert dialog with Cancel focused. | P-A, D2 |
| R-A3 | Fallback credentials are a secondary, collapsed-by-default section below Connected apps, with the existing explanation text, Issue button and the credentials list as a table (status badge with text, created, expires, Revoke for active ones). | P-A |
| R-A4 | One-time credential reveal: after Issue, the value shows once in a read-only field with Copy and a visibility toggle, the warning "Copy it now — you won't be able to see it again.", and an "I've copied it" button. Pressing it clears the value from component state (`dismiss()` in `use-mcp-credentials.ts`); it cannot be shown again. Issuing again shows only the new value. | P-A, D2 |
| R-A5 | Loading, unauthenticated redirect, insufficient-role alert and error alerts behave as today. | D2 |

### MCP connect (`/admin/mcp`)

| ID | Requirement | Trace |
|---|---|---|
| R-M1 | Hero card at the top with the MCP server URL (`getApiUrl('/mcp')`, unchanged) in a large read-only monospace field and a prominent primary Copy button; a success toast "Copied" confirms the copy, an error toast if the clipboard is unavailable. | P-M |
| R-M2 | The three existing steps render as a horizontal 3-card guide at `lg` and a stacked list below, same text as production, with the link to Authorization. | P-M |
| R-M3 | Client setup tabs (Claude Desktop, Claude Code, Cursor, Generic) with snippets built from the real server URL, never `cms.example.com`. Each client's wording is either verified against that client's official documentation (source URL recorded in the PR description) or kept generic ("open your app's MCP / connector settings and add a remote server with this URL"). The note "Snippets are illustrative. Menu names and file paths can differ between app versions." stays. | P-M, D5 |
| R-M4 | "View connected apps" link to `/admin/authorization`. The production Technical details (OAuth, well-known paths, `MCP_RESOURCE_URL`, upgrade note) stay as a collapsed section with production text, not the mockup's rewritten text. | P-M, R-G4 |

## Design

### 1. Open questions resolved

**Shared shell scope (R-G5).** Apply only chrome that does not change any page's content: in `apps/web/src/app/admin/components/top-bar.tsx` make the navbar `sticky top-0 z-30 border-b border-base-300`; in `components/left-menu.tsx` add `border-r border-base-300` to the `<aside>`. Do **not** change `layoutMain.tsx` padding or the content background: the mockup's tinted `bg-base-200/60` content area contradicts DESIGN.md §2.5 ("content area sits on `bg-base-100`") and would restyle every other page. Do not add the mockup's custom `:focus-visible` rule; DESIGN.md §4.2 says admin uses the DaisyUI focus outline. The four pages get `max-w-7xl mx-auto w-full` and `gap-6` on their own root `div`. Rationale: matches the mockups where it matters, and other admin pages render the same content, per the intent's success signal. The follow-up intent can move content-area changes into the shell.

**Drawer URL addressing (R-U2).** One query parameter `user` read and written with `useSearchParams` from `react-router-dom` (already a dependency): `new` or a user id (Supabase UUIDs never equal `new`). Writes use `{ replace: true }` so Back leaves the page instead of stepping through drawer states. Filters, search, sort and page stay component state (as today), so they survive drawer open/close because the list component is not unmounted.

### 2. Users

Files:
- `apps/web/src/app/admin/users/page.tsx`: restructure. Load users once with the existing request minus the `role` / `email` params (`page=1&perPage=200`), then filter, count and sort client-side. The API's read-list handler (`apps/api/domain_user/src/handlers/read_list/read_list_handler.rs`) already filters inside the same first 200 rows, so results match today for the same filter. Add stat cards, chips with counts, search over `email` and `fullName`, fixed count text (R-U5), row menu (Edit, Delete), row click opens the drawer. Keep the existing delete confirm modal and `DELETE /users/:id` call.
- `apps/web/src/app/admin/users/user-drawer.tsx` (new): DaisyUI `<dialog className="modal modal-end">` opened with `showModal()` (native focus trap and Esc), with `modal-box` at `w-full sm:w-[520px]`. Header (avatar initials, title, role/status badges, "You"), body = `UserForm`, footer Cancel / Save (or Create user). Danger zone (edit only): Delete user, disabled with reason when self.
- `apps/web/src/app/admin/users/user-form.tsx`: add optional props `onDone?: () => void` and `isSelf?: boolean`; when `onDone` is given, call it instead of `navigate('/admin/users')` after save / create / reset, and do not render the FAB (drawer footer submits the form through `form` attribute / id). `isSelf` disables the ban toggle and shows the reason. Add a create-mode error summary listing the current `errors`. Requests and payloads unchanged.
- `apps/web/src/app/admin/users/create/page.tsx`, `edit/page.tsx`: replace bodies with `<Navigate to="/admin/users?user=new" replace />` and `` <Navigate to={`/admin/users?user=${encodeURIComponent(id)}`} replace /> ``. Routes in `App.tsx` unchanged.

### 3. Backup

Files under `apps/web/src/app/admin/backup/`:
- `page.tsx`: header with title, "Admins only" badge, Create backup button; `BackupSummary`; `BackupStatusBanner` (kept, rendered below the summary only when it has something to say, as today); tabs (local `useState<'backups' | 'restore'>`); Backups tab = `JobList`; job detail in a `modal modal-end` dialog keyed on `selectedJobId`; Restore tab = `RestorePanel`. Create dialog = `modal` containing existing `InstanceSelector` + `JobCreatePanel`; closes on `onCreated`.
- `components/backup-summary.tsx` (new): 4 stat tiles computed from props `status`, `instances`, `jobs` (R-B1). Pure, no fetch.
- `components/restore-panel.tsx`: keep its state, `run`, `selectTarget`, `upload`, `preflightNow`, `canStart`, `start` logic and `WARNING_TEXT`, `CountsTable`, `VerdictPanel`. Add a derived `step` (1 until a restorable target, 2 until `pkg`, 3 until passed preflight, else 4) and a DaisyUI `steps` indicator; Back / Continue only move between unlocked steps. `selectTarget` already resets `pkg`, `preflight`, `confirmText`; it also sets the view to step 1 → 2 path. Step 4 renders the recap (target, package id, preflight verdict) and the danger zone (`border-error bg-error/5`) with the typed-id input and Start restore.
- No "Mockup only" strip (R-B7).

### 4. Authorization and MCP

- `apps/web/src/app/admin/authorization/page.tsx`: layout per R-A1..R-A3; keep the auth/role branches and `ConfirmRevoke` as is; reveal block per R-A4.
- `apps/web/src/app/admin/authorization/use-mcp-credentials.ts`: add `dismiss = () => setSecret(null)` to the returned object. No request change.
- `apps/web/src/app/admin/mcp/page.tsx`: hero card, steps guide, client tabs (DaisyUI `tabs tabs-border` with `role="tab"` / `role="tabpanel"`, arrow-key navigation), production Technical details. Snippets are template strings over `serverUrl`.

### 5. Action inventory (R-G4)

| Page | Production action | Where it lives after |
|---|---|---|
| Users | Create user | Header "New user" → drawer |
| Users | Edit email / name / phone / role / ban | Row click or row menu Edit → drawer |
| Users | Reset password | Drawer, Security actions → existing dialog |
| Users | Delete user (confirm) | Row menu and drawer danger zone → existing modal |
| Users | Filter email / role, clear, sort, paginate | Search, chips, Clear, column sort, pager |
| Backup | Pick instance, create backup | Header Create backup → dialog |
| Backup | Retry instances load | Inside dialog / restore step 1 (`InstanceSelector` onRetry) |
| Backup | Refresh jobs, select job, download package | Backups tab, job drawer |
| Backup | Pick target, upload, preflight, typed confirm, start restore | Restore tab stepper |
| Authorization | Approve / remove approval (admin) | Row, neutral control |
| Authorization | Revoke / remove app (confirm) | Row, destructive control → `ConfirmRevoke` |
| Authorization | Issue, copy, revoke MCP credential | Fallback credentials section |
| MCP | Copy server URL, open Authorization, read technical details | Hero, steps, details |

## Diagrams

```mermaid
flowchart LR
  App["App.tsx routes (unchanged guards)"] --> Layout["layout.tsx / layoutMain.tsx"]
  Layout --> TopBar["components/top-bar.tsx (sticky + border)"]
  Layout --> LeftMenu["components/left-menu.tsx (border-r)"]
  App --> Users["users/page.tsx"]
  App --> UCreate["users/create/page.tsx → Navigate ?user=new"]
  App --> UEdit["users/edit/page.tsx → Navigate ?user=id"]
  Users --> Drawer["users/user-drawer.tsx"]
  Drawer --> Form["users/user-form.tsx (onDone, isSelf)"]
  App --> Backup["backup/page.tsx"]
  Backup --> Summary["components/backup-summary.tsx"]
  Backup --> Banner["components/backup-status-banner.tsx"]
  Backup --> Jobs["components/job-list.tsx"]
  Backup --> Detail["components/job-detail.tsx (in drawer)"]
  Backup --> Create["components/instance-selector.tsx + job-create-panel.tsx (in dialog)"]
  Backup --> Restore["components/restore-panel.tsx (stepper)"]
  App --> Auth["authorization/page.tsx"]
  Auth --> Creds["authorization/use-mcp-credentials.ts (+dismiss)"]
  Auth --> Grants["authorization/use-oauth-grants.ts"]
  App --> Mcp["mcp/page.tsx"]
```

```mermaid
sequenceDiagram
  actor Admin
  participant Router as react-router
  participant Edit as users/edit/page.tsx
  participant List as users/page.tsx
  participant Drawer as users/user-drawer.tsx
  Admin->>Router: open /admin/users/edit/42
  Router->>Edit: AdminOnlyRoute passes
  Edit->>Router: Navigate replace /admin/users?user=42
  Router->>List: render list (one GET /users)
  List->>Drawer: searchParams.user = 42 → showModal()
  Drawer->>Drawer: UserForm loads GET /users/42
  Admin->>Drawer: Save
  Drawer->>List: onDone → refetch, delete user param (replace)
```

```mermaid
stateDiagram-v2
  [*] --> ChooseTarget
  ChooseTarget --> ChooseTarget: production / not restorable (blocked, reason shown)
  ChooseTarget --> UploadPackage: restorable target selected
  UploadPackage --> PreflightReview: package uploaded
  PreflightReview --> PreflightReview: verdict rejected
  PreflightReview --> Confirm: verdict passed
  Confirm --> Confirm: typed text != target id (Start disabled)
  Confirm --> Started: typed text == target id, Start restore
  UploadPackage --> UploadPackage: selectTarget resets package, preflight, confirm
  PreflightReview --> UploadPackage: target changed (reset)
  Confirm --> UploadPackage: target changed (reset)
```

## Acceptance criteria

Tests are vitest + Testing Library in `apps/web`, next to the files they cover. "Test" means an automated test in the diff; "Review" means a reviewer check with screenshots of both themes.

| ID | Criterion | Covers |
|---|---|---|
| AC-1 | `git diff main -- apps/web/src/App.tsx` shows no change to any `Route` line for the four features; existing `components/admin-only-route.test.tsx` passes. | R-G1 |
| AC-2 | Test: Given a Writer, When rendering `/admin/users` and `/admin/backup` through the app routes, Then the "You do not have permission" alert shows. Given a Writer on `/admin/authorization`, Then no Approve / Remove approval button exists; Given an Administrator, Then it exists. Given a user with neither role on `/admin/mcp` and `/admin/authorization`, Then the insufficient-role alert shows. | R-G1, R-A5 |
| AC-3 | `git diff --stat main` lists no file under `apps/api/`, `apps/web/src/domains/`, or any migration/schema path. | R-G2 |
| AC-4 | `grep -rnE "(text|bg|border)-(gray|slate|green|red|blue)-[0-9]" apps/web/src/app/admin/{users,backup,authorization,mcp}` returns nothing; `apps/web/package.json` dependencies unchanged. | R-G3 |
| AC-5 | Review: each action in Design §5 is performed once on a running app (local stack) and succeeds or shows the same server error as production. | R-G4 |
| AC-6 | Review: dashboard, blogs, categories, media, SEO head assets pages show the same content and padding as on `main` (side-by-side screenshots); only the top bar is sticky with a bottom border and the sidebar has a right border. | R-G5 |
| AC-7 | Test: Given the user drawer open, When pressing Escape, Then the dialog closes and focus returns to the row that opened it. Given the confirm dialogs, Then they have `role="alertdialog"` or are native modal dialogs with Cancel focused first. Review: no axe-core serious/critical violations on the four pages in both themes (browser devtools axe). | R-G6 |
| AC-8 | Review: at 375px wide, all four pages have no horizontal page scroll, drawers are full-width; at 1280px, drawers are 520px wide. | R-G7 |
| AC-9 | Test: Given users loaded, When clicking a row, Then the URL has `?user=<id>`, the drawer shows that user's email, and the table remains rendered with the same filter chip pressed. When clicking "New user", Then `?user=new` and the create form show. | R-U1, R-U2 |
| AC-10 | Test: Given `/admin/users?user=<unknown>`, When the user GET fails, Then an error toast shows and the `user` param is removed. | R-U2 |
| AC-11 | Test: Given an Administrator, When navigating to `/admin/users/create`, Then location is `/admin/users?user=new` with the new-user drawer open; When navigating to `/admin/users/edit/abc`, Then location is `/admin/users?user=abc` with that user's drawer open; history length did not grow (replace). | R-U3 |
| AC-12 | Test: Given 3 admins, 9 writers, 2 banned, When clicking the Writer chip, Then its count reads 9, the table shows 9 matching rows across pages, and the stats still read Total 12; When searching a full name substring, Then the matching user is shown. Clear resets all. | R-U4 |
| AC-13 | Test: Given 12 users and no filter, Then page 1 shows 10 rows and the text "Showing 1–10 of 12 users" and "Page 1 of 2"; page 2 shows 2 rows and "Showing 11–12 of 12 users". | R-U5 |
| AC-14 | Test: Given the signed-in admin's own row, Then the row has a "You" badge, the row-menu Delete and drawer Delete are disabled, the drawer Ban toggle is disabled, and the texts "You can't delete your own account" and "You can't ban your own account" are visible (not only in `title`). Given another user's row, Then those controls are enabled. | R-U6 |
| AC-15 | Test: Given the create drawer, When submitting empty, Then an error summary lists the email and password errors and fields show inline errors, no POST is sent. When submitting valid data, Then `POST /users` is called with the same body shape as today, the drawer closes, and the list refetches. Given edit, When Reset password is confirmed, Then `POST /users/:id/reset-password` is called and the temporary-password toast shows. | R-U7 |
| AC-16 | Test: When Delete is chosen from the row menu or drawer, Then the confirm modal opens and `DELETE /users/:id` is only sent after Confirm. | R-U8 |
| AC-17 | Test: Then skeleton rows render while loading; "No users yet" for an empty response; "No users match your filters" when filters exclude all; an error message when the fetch rejects. | R-U9 |
| AC-18 | Test (`backup-summary`): Given status `degraded`, 3 instances, and jobs including a succeeded backup, Then Health shows an icon plus "Degraded", Last successful backup shows that job's date, Instances 3, Recent jobs equals the job count; Given no succeeded backup, Then "None in recent jobs". Existing `backup-status-banner.test.tsx` passes. | R-B1 |
| AC-19 | Test: Given `/admin/backup`, Then the Backups tab is selected and no restore controls are in the DOM; When selecting the Restore tab, Then the job list is not in the DOM. | R-B2 |
| AC-20 | Test: Given status `disabled`, Then no Create backup button renders; Given `ready`, When clicking it, Then a dialog with the instance selector and create control opens, and creating a job closes it and selects the job. | R-B3 |
| AC-21 | Test: When selecting a job row, Then a dialog opens containing the job detail; Download is present only for a succeeded `backup` job with `download_eligible`. Existing `job-list.test.tsx` and `job-detail.test.tsx` pass. | R-B4 |
| AC-22 | Test: Given step 1 with no target, Then Continue is disabled; after a restorable target, step 2 unlocks; after upload, step 3 unlocks; after a `rejected` preflight, step 4 stays locked; after `passed`, step 4 unlocks. | R-B5 |
| AC-23 | Test: In step 4, Given passed preflight, When the typed text differs from the target id by one character, Then Start restore is disabled; When it matches exactly, Then it is enabled and `startBackupRestore` is called with `confirm_target` equal to the id. When the target is changed, Then preflight, package and typed text are cleared and Start is disabled. Given a production target, Then "Restore is disabled for production." shows and step 2 never unlocks. Existing `restore-panel.test.tsx` guard cases pass (updated only for markup, not for rules). | R-B6 |
| AC-24 | `grep -rn "Mockup only\|Preview banner state\|Preview jobs table state" apps/web/src` returns nothing. | R-B7 |
| AC-25 | Test: Given grants, Then each row shows name, verification text with icon, connected and last-used dates; Given none, Then an empty state with a link to `/admin/mcp`. | R-A1 |
| AC-26 | Test: Given an Administrator, Then Approve has no `btn-error` class and Revoke has `btn-error`; When clicking Revoke, Then an alert dialog opens with Cancel focused and the revoke call is only made after confirming. Existing `authorization/page.test.tsx` passes. | R-A2 |
| AC-27 | Test: Then the Fallback credentials section is collapsed on load (`details` without `open`) and, when opened, lists credentials with text status badges and Revoke only for active ones. | R-A3 |
| AC-28 | Test: When issuing a credential, Then its value appears once with the "won't be able to see it again" warning; When clicking "I've copied it", Then the value is no longer anywhere in the DOM and no control re-shows it. | R-A4 |
| AC-29 | Test: Then the server URL equals `getApiUrl('/mcp')`; When clicking Copy, Then `navigator.clipboard.writeText` is called with it and a "Copied" toast shows; When clipboard rejects, Then an error toast shows. Existing `mcp/page.test.tsx` passes. | R-M1 |
| AC-30 | Test: Then the three steps render with production text and a link to `/admin/authorization`. Review: horizontal at 1280px, stacked at 375px. | R-M2 |
| AC-31 | Test: For each client tab, Then the panel text contains the real server URL and not `example.com`; arrow keys move between tabs. Review: the PR description lists an official source URL for each client-specific menu path / file path / command, or that tab uses the generic wording. | R-M3 |
| AC-32 | Test: Then a "View connected apps" link to `/admin/authorization` exists and the Technical details section contains `/.well-known/oauth-protected-resource/mcp` and the upgrade note. | R-M4 |
| AC-33 | In `apps/web`: `pnpm test`, `pnpm lint`, `pnpm build` all exit 0. | all |
| AC-34 | Review: side-by-side with `design/pages/admin-redesign/{users,backup,authorization,mcp-connect}.html` in `emerald` and `dark`, each page has the mockup's sections, tabs, drawers, stepper, chips and hero card, apart from the deviations listed under Risks. | R-U1, R-U4, R-B1..R-B5, R-A1..R-A4, R-M1..R-M3 |

## Risks

- **critical — self-ban is client-side only.** The API blocks self-delete (`domain_user/src/handlers/delete/delete_handler.rs`) but `modify_handler.rs` does not block an admin banning themself. The production edit form also lets an admin ban their own account today. R-U6 locks it in the UI, as the intent requires; a direct API call can still do it. Adding a server rule is out of scope (no backend change). Human review: accept, or open a follow-up intent.
- **critical — restore guards.** `restore-panel.tsx` is restructured into a stepper. The guard logic (`canStart`, `selectTarget` resets, production block via `capabilities.restore`) must be kept, not rewritten; AC-22/AC-23 and the existing `restore-panel.test.tsx` cover it. Reviewer must check that the diff does not touch `canStart` or the `startBackupRestore` payload.
- **Security — one-time credential.** `dismiss()` clears React state only; the value may still be in the clipboard and was never persisted. Same as production, plus an explicit clear.
- **Data — users list ceiling.** The page reads the first 200 users (as today, the API's maximum page). Client-side filtering matches the API's current behavior, which also filters inside those 200. Over 200 users, counts and search miss later users, same ceiling as today. Out of scope to fix.
- **Data — backup summary.** "Last successful backup" and "Recent jobs" come from the loaded job page, not a server aggregate; labels say "recent" so they do not claim completeness. Deviation from the mockup's "Jobs in last 7 days".
- **Compatibility — bookmarks.** `/admin/users/create` and `/admin/users/edit/:id` keep working through redirects (AC-11). Toasts and form behavior inside `UserForm` stay; the FAB is removed only in the drawer.
- **Compatibility — shell.** Sticky top bar affects all admin pages' scroll; content is unchanged. If a page relies on scrolling the top bar away (none found), revert to per-page.
- **Mockup deviations (deliberate):** content background stays `bg-base-100` (DESIGN.md §2.5); no custom focus ring; Reset password keeps the production flow (admin enters a password, temporary password toast), not the mockup's "must set a new password at next sign-in"; MCP Technical details keep production text; MCP snippets verified or generic; users count text fixed; no "Mockup only" strip.
- **Third-party UI wording (MCP snippets)** can go stale. Mitigated by the illustrative note and generic fallback (R-M3).
- **Agent extension conflict (for human review):** the extension and `ui-ux-design` skill ask for a self-contained `mockups/design-preview.html` under the intent directory. The caller asked to link the existing `design/pages/admin-redesign/` mockups instead of duplicating them, so none was created. The existing mockups load DaisyUI, Tailwind and Roboto from CDNs, so they are not fully self-contained. Approver can request the supplementary file.

## Skills applied

- `ui-ux-design` (`.claude/skills/ui-ux-design`): states (loading, empty, error, success, destructive), accessibility, desktop/mobile behavior, Screen designs mapping. Step 3 (create `mockups/design-preview.html`) not done; see the conflict under Risks.
- Project design system `design/DESIGN.md` §2 and §4.2 used as constraints (not a skill).
- Agent extension `.dtech-aidlc/agents/dtech-aidlc-designer.md` read and applied, except the mockup-file instruction noted above.

## Screen designs

Illustrative reference mockups (static HTML with sample data, CDN-loaded DaisyUI; not production code): `../../../design/pages/admin-redesign/`. Rationale: `../../../design/pages/admin-redesign/index.html`. Current production: `../../../design/pages/admin/`. No new mockup was created (see Risks). Where this spec differs from a mockup, the spec wins.

| Screen / interaction | Mockup | Requirements | Code paths |
|---|---|---|---|
| Shell: sticky top bar, sidebar border | `admin-redesign/_layout.js` (header, aside only) | R-G5 | `apps/web/src/app/admin/components/top-bar.tsx`, `components/left-menu.tsx` |
| Users list: stats, search, role/status chips with counts, table, pager, count text | `admin-redesign/users.html` (ignore its "Showing N of N" text) | R-U4, R-U5, R-U9 | `apps/web/src/app/admin/users/page.tsx` |
| Users row menu (Edit, Delete), "You" badge, locked self actions with reason | `users.html` `#row-menu`, `#ue-banned-self`, `#ue-del-hint` | R-U1, R-U6, R-U8 | `users/page.tsx`, `users/user-drawer.tsx` |
| Edit user drawer (Identity, Role, Security actions, danger zone) | `users.html` `#user-drawer` | R-U1, R-U2, R-U6, R-U7 | `users/user-drawer.tsx`, `users/user-form.tsx` |
| New user drawer with error summary | `users.html` `#new-user`, `#nu-summary` | R-U1, R-U7 | `users/user-drawer.tsx`, `users/user-form.tsx` |
| Bookmark redirects | none (URL only) | R-U3 | `users/create/page.tsx`, `users/edit/page.tsx` |
| Backup header + status summary + banner alert | `admin-redesign/backup.html` top section (stat "Jobs in last 7 days" becomes "Recent jobs") | R-B1 | `backup/page.tsx`, `backup/components/backup-summary.tsx`, `components/backup-status-banner.tsx` |
| Backups / Restore tabs, job list | `backup.html` `#tab-backups`, `#tab-restore`, `#panel-backups` | R-B2, R-B4 | `backup/page.tsx`, `components/job-list.tsx` |
| Create backup dialog | `backup.html` `#dlg-create` | R-B3 | `backup/page.tsx`, `components/instance-selector.tsx`, `components/job-create-panel.tsx` |
| Job detail drawer | `backup.html` `#dlg-job` | R-B4 | `backup/page.tsx`, `components/job-detail.tsx` |
| Restore stepper and danger zone | `backup.html` `#panel-restore` (ignore the `#mock-health` / `#mock-jobs` "Mockup only" strip) | R-B5, R-B6, R-B7 | `components/restore-panel.tsx` |
| Connected apps rows, Approve vs Revoke, confirm dialog | `admin-redesign/authorization.html` `#apps`, `#dlg-revoke` | R-A1, R-A2 | `authorization/page.tsx`, `authorization/use-oauth-grants.ts` |
| Fallback credentials and one-time reveal with "I've copied it" | `authorization.html` `#fallback`, `#issued`, `#cred-done` | R-A3, R-A4 | `authorization/page.tsx`, `authorization/use-mcp-credentials.ts` |
| MCP hero URL card, steps guide, client tabs | `admin-redesign/mcp-connect.html` (snippet paths illustrative; technical details text not adopted) | R-M1..R-M4 | `apps/web/src/app/admin/mcp/page.tsx` |

States not shown in the mockups, defined here only: users fetch error, unknown `?user=` id, MCP clipboard failure, Authorization insufficient-role and loading (unchanged from production). Evidence unavailable: no usage data or user feedback exists (intent); the real menu paths of Claude Desktop and Cursor were not verified in this stage (R-M3 handles it at Build); no mockup was opened in a browser at mobile width during Design.
