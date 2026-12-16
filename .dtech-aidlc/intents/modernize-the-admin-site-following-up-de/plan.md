# Plan: Modernize four admin features to the redesign mockups

Spec: [`spec.md`](spec.md) (authoritative). Branch `feat/admin-modernize`, base `ed640e4`. All paths below are relative to the repo root; all commands run in `apps/web` unless stated. Frontend only: no file under `apps/api/`, `apps/web/src/domains/`, migrations or `apps/web/src/App.tsx` changes. No new npm dependency. Commit after each step with message `modernize-the-admin-site-following-up-de step N: <intent>`.

Conventions every step follows:
- DaisyUI 5 + Tailwind 4 classes and theme variables only (`text-base-content/60`, `border-base-300`, `badge-*`, `btn-*`); no raw palette classes (AC-4). Icons from `lucide-react` (already installed).
- Texts with an apostrophe in JSX are written as string expressions, e.g. `{"You can't delete your own account"}`, so `react/no-unescaped-entities` stays clean.
- Tests are vitest + Testing Library next to the file they cover. Mock patterns to copy: `vi.mock('@/auth/AuthContext', …)`, `vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))`, `vi.mock('@/config/api.config', async () => ({ ...(await vi.importActual('@/config/api.config')), authenticatedFetch: vi.fn() }))` (see `src/app/admin/backup/page.test.tsx`, `src/App.test.tsx`).
- Each of the four page roots becomes `<div className="max-w-7xl mx-auto w-full flex flex-col gap-6">` (R-G5); the shell padding in `layoutMain.tsx` is not touched.

## Steps

### 1. Modal dialog primitive and jsdom dialog support (R-G6; enables AC-7, AC-9, AC-16, AC-20, AC-21)
jsdom 29 has no `HTMLDialogElement.showModal` (checked: `typeof dialog.showModal === 'undefined'`), and the spec puts the user drawer, job drawer and create dialog on native modal `<dialog>` (top layer, inert background, Esc). Nested dialogs (delete confirm and Reset password over the user drawer) must also be native modals: a `modal-open` element outside an open modal dialog is inert, and inside `modal-box` it is clipped by the box's `scale`.
- `apps/web/src/test/setup.ts`: add a guarded polyfill, only when `showModal` is missing: `showModal()` sets the `open` attribute; `close()` removes it and dispatches a `close` event; one `document` `keydown` listener that, on `Escape`, takes the last `dialog[open]`, dispatches a cancelable `cancel` event and, if not prevented, calls `close()`. This mirrors browser behavior; production code does not depend on it.
- `apps/web/src/app/admin/components/modal-dialog.tsx` (new, ~30 lines): `ModalDialog({ onClose, className, role, labelledBy, children })`. Mounted only while open by its parent. On mount: remember `document.activeElement` as opener, `if (!dialog.open) dialog.showModal()` (guard keeps React StrictMode's double effect from throwing `InvalidStateError`). On unmount: focus the opener. `onClose` is wired to the dialog's native `close` event (Esc, `dialog.close()`). Backdrop is `<div className="modal-backdrop" aria-hidden="true" onClick={() => ref.current?.close()} />` (a `div`, not DaisyUI's `<form method="dialog">`, so no nested `<form>` when rendered inside `UserForm`).
- Test `apps/web/src/app/admin/components/modal-dialog.test.tsx`: opening from a button puts a `dialog[open]` in the DOM; Escape calls `onClose`; after the parent unmounts it, focus is back on the opener button.

### 2. Shell chrome (R-G5; AC-6; reviewer note 7)
- `apps/web/src/app/admin/components/top-bar.tsx`: navbar class becomes `navbar bg-base-100 min-h-16 sticky top-0 z-30 -mx-6 px-6 border-b border-base-300`, and the `<div className="divider my-0"></div>` after it is deleted (the border replaces it). `-mx-6 px-6` cancels `main`'s `px-6`, so the hairline runs edge to edge of the content column instead of stopping 24px short (fixes note 7) while the navbar's content stays at the same x position.
- `apps/web/src/app/admin/components/left-menu.tsx`: add `border-r border-base-300` to the `<aside>`.
- Check by hand at 375px: the open mobile sidebar (`.drawer-side` in `layout.tsx`) must cover the sticky bar. If it does not, add `z-40` to the `drawer-side` div in `apps/web/src/app/admin/layout.tsx` (chrome only).
- Test: existing `left-menu.test.tsx` passes. AC-6 is a Review item (screenshots of dashboard, blogs, categories, media, SEO head assets vs `main`); the only expected delta is the removed `divider` (about 1rem of vertical space under the top bar on every admin page), which the reviewer accepts as part of the chrome change.

### 3. `UserForm` for the drawer (R-U2, R-U6, R-U7; AC-10, AC-14, AC-15; reviewer note 4)
File `apps/web/src/app/admin/users/user-form.tsx`. Requests and payloads stay byte-identical.
- Props become `{ id?: string; isSelf?: boolean; onDone: () => void; onCancel: () => void; onLoadError: () => void }`. After create, update and reset-password success, call `onDone()` where it called `navigate('/admin/users')`. The FAB block and `useNavigate` are removed: after Step 6 the drawer is the only caller of `UserForm` (the create/edit pages become redirects), so the FAB has no remaining use.
- Load failure (note 4): both failure paths keep their existing toast and then call `onLoadError()`: non-OK response → `toast.error('Failed to load user')` (this is the unknown-id / 404 path named in R-U2); thrown error → `toast.error('Error loading user')`. Add a `cancelled` flag in the fetch effect so a late response after the drawer closed neither toasts nor calls `onLoadError`.
- `isSelf`: the ban toggle is `disabled`, and the helper text under it reads "You can't ban your own account" (visible text, replacing the default hint).
- Create mode: above the cards, when `errors` is non-empty, an `alert alert-error` (`role="alert"`) titled "Fix these fields" listing each error message. Inline errors stay.
- Footer (inside the `<form>`, `sticky bottom-0 bg-base-100 border-t border-base-300`): Cancel (`onCancel`) and submit ("Create user" / "Save changes"), both disabled while `isLoading`, spinner while submitting. Rejected option: a drawer-owned footer submitting through the `form` attribute, because the drawer cannot see `isSubmitting` to disable Save against double submit.
- The Reset password dialog renders through `ModalDialog` (Step 1) while `resetOpen`; texts, validation, request and the temporary-password toast are unchanged; Cancel has `autoFocus`.
- Test `apps/web/src/app/admin/users/user-form.test.tsx` (mock `authenticatedFetch`, `sonner`, `AuthContext`):
  - create, submit empty → the alert lists "Invalid email" and "Password must be at least 8 characters", inline errors render, no POST (AC-15).
  - create, valid data → one `POST /users` with body `{ email, password, role, fullName, phone }` exactly as today, success toast with the password, `onDone` called (AC-15).
  - edit, Reset password confirmed → `POST /users/:id/reset-password` with `{ password }`, toast "Password reset. Share this securely: <temp>", `onDone` called (AC-15).
  - edit, GET returns 404 → `toast.error('Failed to load user')` and `onLoadError` called; GET rejects → `toast.error('Error loading user')` and `onLoadError` called (AC-10, note 4).
  - edit with `isSelf` → ban toggle disabled and "You can't ban your own account" visible; without `isSelf` → enabled (AC-14).

### 4. Users list page (R-U4, R-U5, R-U6, R-U8, R-U9; AC-12, AC-13, AC-14, AC-16, AC-17; reviewer note 6)
File `apps/web/src/app/admin/users/page.tsx`.
- Load: one `GET /users?page=1&perPage=200` per token (drop the `role` / `email` params; the API filters inside the same first 200 rows, so results match). Keep a `loadUsers` function for Retry and for refetch after the drawer saves. New `loadError` state, set when the fetch rejects or the response is not OK (note 6: deliberate UX change, no new backend state; today the page silently shows "No users yet" instead).
- Stats row (4 `stat` tiles over all loaded users): Total, Administrators, Writers, Banned.
- Filters: search input (case-insensitive substring over `email` and `fullName`), Role chips All / Administrator / Writer, Status chips All / Active / Banned, each chip a `btn btn-sm` with `aria-pressed` and a count. A chip's count = users matching the search and the other group's chip. Clear (shown when any filter is active) resets search, both chips and page 1. Any filter change resets to page 1. Sort by column header stays as today.
- Count text (R-U5), shown whenever rows exist: `Showing {from}–{to} of {filtered} users` and `Page {n} of {pages}`, computed from the same slice the table renders (10 per page). Pager stays.
- States: loading → `TableSkeleton`; error → `alert alert-error` "Could not load users." with Retry; empty response → "No users yet" + New user; filters exclude all → "No users match your filters" + Clear.
- Rows: the whole `<tr>` is clickable and keyboard operable (`tabIndex={0}`, Enter/Space) and opens the drawer (wired in Step 5; here it calls an `openUser(id)` stub that Step 5 fills). Status badges keep text ("Active" / "Banned"), self row shows a "You" badge. Columns Phone and Created get `hidden md:table-cell` (R-G7). Last cell: a row menu (`details.dropdown dropdown-end`, `summary` labelled `Actions for {email}`, click does not bubble to the row) with Edit and Delete. For the signed-in admin's row, Delete is `disabled` and the item shows the visible text "You can't delete your own account".
- Delete confirm (R-U8, AC-7): replace the `modal-open` dialog with `ModalDialog role="alertdialog"` (labelled by its title), same texts, Cancel with `autoFocus`, `DELETE /users/:id` only on Confirm, same success/error toasts. Opened from the row menu here and from the drawer in Step 5. On success, if the deleted id is the open drawer's id, the drawer closes too.
- "New user" header button (Step 5 wires it to `?user=new`).
- Test `apps/web/src/app/admin/users/page.test.tsx` (MemoryRouter at `/admin/users`, mock `authenticatedFetch` by URL + method, `AuthContext` with `userInfo: { id: 'me', roles: ['administrator'] }`, `sonner`). Fixture: 12 users, 3 Administrators (one is `me`), 9 Writers, 2 banned, distinct full names.
  - AC-12: Writer chip reads 9, click it → 9 matching rows across pages (10-per-page, so page 1 shows 9), stats still Total 12; type a full-name substring → that user shows; Clear → chips back to All, search empty, 12 users.
  - AC-13: page 1 → 10 rows, "Showing 1–10 of 12 users", "Page 1 of 2"; Next → 2 rows, "Showing 11–12 of 12 users".
  - AC-14 (row part): `me` row has "You", its menu Delete is disabled and "You can't delete your own account" is visible text; another row's Delete is enabled.
  - AC-16 (row part): row menu Delete → `alertdialog` opens with Cancel focused, no DELETE sent; Confirm → exactly one `DELETE /users/<id>`.
  - AC-17: pending fetch → skeleton; `data: []` → "No users yet"; search with no match → "No users match your filters"; rejected fetch → "Could not load users.".

### 5. User drawer addressed by `?user=` (R-U1, R-U2, R-U6, R-U7, R-U8, R-G6, R-G7; AC-7, AC-9, AC-10, AC-14, AC-15, AC-16)
- `apps/web/src/app/admin/users/user-drawer.tsx` (new): `ModalDialog className="modal modal-end"` with `modal-box` `w-full sm:w-[520px] max-w-none h-full rounded-none p-0`. Header: initials avatar, title ("New user" or the email), role and status badges with text, "You" when self, close button. Body: `<UserForm key={id} id={…} isSelf onDone onCancel onLoadError />`. Edit only: danger zone (`border-error bg-error/5`) with "Delete user", disabled with the visible text "You can't delete your own account" when self; it calls the page's delete handler, which opens the Step 4 confirm on top of the drawer. Header data comes from the loaded list (`users.find`); the danger zone renders only once that user is in the list.
- `apps/web/src/app/admin/users/page.tsx`: `const [params, setParams] = useSearchParams()`; `user = params.get('user')`. `openUser(id)` / "New user" → `setParams(p => { p.set('user', id); return p }, { replace: true })`; `closeUser()` deletes the param the same way. The drawer is mounted while `user` is set. `onDone` → `closeUser()` + `loadUsers()`; `onCancel` and the dialog `close` event (Esc, backdrop) → `closeUser()`; `onLoadError` → `closeUser()`. Filters, search, sort and page are component state, and the list never unmounts, so they survive.
- Tests added to `apps/web/src/app/admin/users/page.test.tsx` (with a location probe component that renders `location.search`):
  - AC-9: Writer chip pressed, click a row → search is `?user=<id>`, the dialog shows that user's email, the table is still rendered and the Writer chip still has `aria-pressed="true"`; "New user" → `?user=new` and the create form (Password field, "Create user") shows.
  - AC-7: open the drawer by clicking a row, press Escape → no `dialog[open]`, `user` param gone, `document.activeElement` is that row.
  - AC-10: start at `/admin/users?user=unknown`, `GET /users/unknown` → 404 → `toast.error('Failed to load user')`, `user` param removed, no open dialog.
  - AC-14 (drawer part): drawer for `me` → Delete user disabled with "You can't delete your own account", ban toggle disabled with "You can't ban your own account"; drawer for another user → both enabled.
  - AC-15 (list part): create in the drawer → POST, drawer closes, `GET /users` is called a second time.
  - AC-16 (drawer part): drawer Delete user → `alertdialog` on top, DELETE only after Confirm; after success the drawer is closed.

### 6. Bookmark redirects and route-level guards (R-U3, R-G1, R-A5; AC-1, AC-2, AC-11; reviewer note 8)
- `apps/web/src/app/admin/users/create/page.tsx` → `return <Navigate to="/admin/users?user=new" replace />;`
- `apps/web/src/app/admin/users/edit/page.tsx` → ``return <Navigate to={`/admin/users?user=${encodeURIComponent(id ?? '')}`} replace />;``
- `App.tsx` is not edited (AC-1).
- Test `apps/web/src/App.admin-routes.test.tsx` (new; same pattern as `src/App.test.tsx`: `window.history.pushState` then `render(<App />)`, mocked `AuthContext` and `./app/admin/layout`; `authenticatedFetch` mocked by URL; `@/infrastructure/utilities.auth` mocked as in `authorization/page.test.tsx`; global `fetch` stubbed to empty lists):
  - AC-2, Writer: `/admin/users`, `/admin/users/create`, `/admin/users/edit/abc`, `/admin/backup` each show exactly "You do not have permission to access this page." (text from `components/admin-only-route.tsx`).
  - AC-2, neither role (`roles: []`): `/admin/authorization` shows exactly "Insufficient current role. Writer or administrator is required to manage authorization." and `/admin/mcp` shows exactly "Insufficient current role. Writer or administrator is required to connect MCP apps." (texts from the two page files, unchanged).
  - AC-11, Administrator: record `window.history.length` after `pushState('/admin/users/create')`; after render, `window.location.pathname + search` is `/admin/users?user=new`, the new-user dialog is open, and `history.length` is unchanged. Same for `/admin/users/edit/abc` → `/admin/users?user=abc` with that user's email in the dialog (`GET /users/abc` mocked).
  - AC-2 Approve part is in Step 10 (page-level, existing tests).
- Run also: existing `src/App.test.tsx`, `components/admin-only-route.test.tsx` (AC-1).

### 7. Backup status summary (R-B1; AC-18)
- `apps/web/src/app/admin/backup/components/backup-summary.tsx` (new, pure): props `status: BackupStatus | null`, `phase`, `instances`, `instancesState`, `jobs`. Four `stat` tiles:
  - Health: icon + text per `status.state` (`ready` → "Ready", `not_ready` → "Not ready", `degraded` → "Degraded", `disabled` → "Disabled"); `phase` loading → "Loading…", error → "Unavailable".
  - Last successful backup: newest `created_at`/`finished_at` among jobs with `operation === 'backup' && status === 'succeeded'`, formatted with `toLocaleString()`; else "None in recent jobs".
  - Instances: count + unique environment names; "Unavailable" when `instancesState === 'error'`.
  - Recent jobs: `jobs.length`, label "Recent jobs".
- Test `apps/web/src/app/admin/backup/components/backup-summary.test.tsx`: degraded + 3 instances + jobs including a succeeded backup → icon (svg) and "Degraded", that job's date, "3", job count; no succeeded backup → "None in recent jobs". Existing `backup-status-banner.test.tsx` passes.

### 8. Restore stepper (R-B5, R-B6, R-G4; AC-22, AC-23; reviewer notes 1, 5)
File `apps/web/src/app/admin/backup/components/restore-panel.tsx`. Unchanged and not to be edited: `run`, `selectTarget`'s resets, `upload`, `preflightNow`, the `canStart` expression, `start` and its `startBackupRestore` payload, `restoreBlockedReason`, `WARNING_TEXT`, `CountsTable`, `VerdictPanel`.
- New props (note 1): `instancesState?: 'loading' | 'ready' | 'error'` (default `'ready'`) and `onRetry?: () => void`. Step 1 always renders `InstanceSelector` with that `state` and `onRetry` (today it is hidden when the list is empty), so "Unable to load backup instances." + Retry is reachable from the Restore tab even when backup is disabled and the Create dialog is hidden.
- Derived `maxUnlocked`: 1 until the selected target exists in `instances` with `capabilities.restore`; 2 until `pkg`; 3 until `preflight?.verdict === 'passed'`; else 4. State `viewStep` (initial 1); the rendered step is `Math.min(viewStep, maxUnlocked)` (note 5), so a reset can never leave the view on a locked step.
- Explicit view resets, so clamping never auto-advances later: choosing a file (existing `onChange` that clears `pkg` and `preflight`) also calls `setViewStep(2)`; `selectTarget` is only reachable in step 1 and the view is already 1 there; its resets drop `maxUnlocked` to 2, which is the spec's "returns the stepper to step 2".
- UI: DaisyUI `ul.steps` with 4 `li.step` ("Choose target", "Upload package", "Preflight review", "Confirm"), `step-primary` up to the shown step, `aria-current="step"` on it. One panel at a time:
  1. `InstanceSelector` (legend "Restore target", `disabledReason` as today; production shows "Restore is disabled for production.").
  2. File input "Backup package (.zip)", Upload, "Package uploaded. Reference: …".
  3. Preflight button, `VerdictPanel`.
  4. Recap (`dl`: target id, package reference, preflight "Passed") and the danger zone `rounded-box border border-error bg-error/5 p-4` holding only the "Type the target id to confirm" input, its hint and Start restore.
  Back (hidden in step 1) sets `viewStep` to shown − 1; Continue sets shown + 1 and is disabled when shown + 1 > `maxUnlocked`. The error alert and "Restore started" status render below the panels as today.
- Test `apps/web/src/app/admin/backup/components/restore-panel.test.tsx`: existing cases kept with markup-only edits (a helper clicks Continue between steps; the old first lines of `ac26_…` that typed the id before preflight become "the confirm input is not in the DOM before step 4"). New cases:
  - AC-22: Continue disabled with no target; after the local target → step 2; after upload → step 3; rejected preflight → Continue disabled (step 4 locked); passed → step 4.
  - AC-23: in step 4, `local-` / `LOCAL-1` → Start disabled; `local-1` → enabled and `startBackupRestore` gets `confirm_target: 'local-1'`. Back to step 1, pick another restorable target → package reference, verdict and typed text gone, step 4 locked, Start not reachable. `[prod]` only → "Restore is disabled for production.", Continue stays disabled, the file input never renders.
  - Note 5: from step 4, Back to step 2 and choose a new file → step 2 shown, Continue disabled; after uploading again the view stays on step 2 (no auto-advance).
  - Note 1: `instancesState="error"` with `onRetry` → "Unable to load backup instances." and Retry calls `onRetry`.

### 9. Backup page: header, summary, tabs, create dialog, job drawer (R-B1..R-B4, R-B7, R-G4; AC-18..AC-21, AC-24; reviewer notes 1, 2, 3)
File `apps/web/src/app/admin/backup/page.tsx`. Instance loading, `useBackupJobs`, `useBackupStatus` and their calls are unchanged.
- Header: h1 "Backup", badge "Admins only", "Create backup" `btn btn-primary` rendered only when `backupStatus.status?.state !== 'disabled'` (same rule as `JobCreatePanel` today).
- Below: `BackupSummary`, then `BackupStatusBanner` exactly as today.
- Tabs: `role="tablist"` (`tabs tabs-border`) with two `role="tab"` buttons ("Backups", "Restore"), `aria-selected`, `aria-controls`, ArrowLeft/ArrowRight switch; local `useState<'backups' | 'restore'>('backups')`. Only the active `role="tabpanel"` is rendered. Backups → `JobList` (props unchanged). Restore → `<RestorePanel token instances instancesState={state} onRetry={() => void load()} onStarted={handleJobStarted} />`.
- Note 3, decided: switching tabs unmounts the inactive panel, so leaving the Restore tab discards target, package, preflight and typed confirmation. This is intended (a half-finished destructive flow is not kept around hidden) and required by AC-19 ("no restore controls in the DOM").
- Create dialog: `ModalDialog` while `createOpen && status not disabled`, containing the existing `InstanceSelector` (with `onRetry`) and `JobCreatePanel`; `onCreated` → close the dialog, then `handleJobStarted(job)`.
- Note 2, decided: the job drawer auto-opens after a backup is created and after a restore starts. `handleCreated` and `handleRestoreStarted` are identical today; they merge into one `handleJobStarted(job)` = `setSelectedJobId(job.id)` + `refreshJobs()` + `refreshStatus()`. The drawer opens once the refreshed list contains the job (production showed the same job's detail under the table).
- Job drawer: `ModalDialog className="modal modal-end"` (`modal-box w-full sm:w-[520px]`) while `selectedJob` exists, containing `JobDetail` unchanged; `onClose` → `setSelectedJobId(null)`.
- No "Mockup only" strip (R-B7).
- Tests (existing files, markup-only edits plus new cases):
  - `apps/web/src/app/admin/backup/page.test.tsx`: helper `openCreate()` clicks the header button and returns `within(getByRole('dialog'))`; the ts38 cases use the create button and Retry inside the dialog. New AC-20: status `disabled` → no "Create backup" button anywhere; `ready` → clicking it opens a dialog with the instance radio and the create control; creating → dialog closed and, once the list returns the job, a dialog with region "Backup job details" for it (note 2). New note 1 case: status `disabled` + `listBackupInstances` rejects → Restore tab shows "Unable to load backup instances."; Retry calls `listBackupInstances` again.
  - `apps/web/src/app/admin/backup/page.status.test.tsx`: the restore-heading assertion moves behind a click on the Restore tab; the create case opens the dialog first. New AC-19: initially the Backups tab is `aria-selected="true"`, the jobs table is present and no "Restore from a backup package" heading / restore radio is in the DOM; after clicking Restore, the jobs table is gone; switching back and forth shows step 1 fresh (note 3). AC-21: clicking a job → a dialog containing the region "Backup job details"; Download present only for a `backup` + `succeeded` + `download_eligible` job (add a second fixture), absent for the failed one.
  - Existing `job-list.test.tsx`, `job-detail.test.tsx`, `job-create-panel.test.tsx`, `instance-selector.test.tsx`, `src/App.test.tsx` pass unchanged.

### 10. Authorization page (R-A1..R-A5, R-G1, R-G3; AC-2 Approve part, AC-25..AC-28)
- `apps/web/src/app/admin/authorization/use-mcp-credentials.ts`: add `const dismiss = () => setSecret(null);` and return it. No request change.
- `apps/web/src/app/admin/authorization/page.tsx` (loading, redirect, insufficient-role branches, `confirm()` and `ConfirmRevoke` unchanged):
  - Header: h1 "Authorization", subtitle `text-base-content/60`, `Link` "Connect an app" to `/admin/mcp` (`btn btn-sm`; a link, not a heading).
  - Connected apps section: h2 text exactly "Connected apps"; the count badge sits next to the h2, not inside it (existing tests match the heading name exactly). Rows as `ul > li`: name; verification badge with icon (`BadgeCheck` / `ShieldQuestion`) + "verified by your admin" / "not verified"; `dl` with "Connected" and "Last used" side by side, each value in its own element (`—`, `Never`, `expired` as today). Actions: Approve / Remove approval (`isAdmin` only, `btn btn-ghost btn-sm`, aria-labels unchanged) on the left of the action area, and Revoke / Remove (`btn btn-error btn-outline btn-sm`, text unchanged) on the right, separated (`justify-between`). Empty state: "No apps are connected yet." + link "Connect an app" to `/admin/mcp`. Error alerts unchanged.
  - Fallback credentials: `<details>` without `open`; `summary` holds the h2 "Fallback credentials" and the hint `text-base-content/60`. Inside: existing explanation, "Issue MCP credential", error alert, reveal block, then a table (Status badge with text, Created, Expires, Revoke for active rows only).
  - Reveal (R-A4): `alert alert-warning` with label "MCP credential (shown once)", read-only input `id="mcp-secret"` (`type` toggles `password`/`text` via a Show/Hide button with `aria-label`), Copy button (`navigator.clipboard.writeText(secret)` as today), text "Copy it now — you won't be able to see it again.", and "I've copied it" → `dismiss()`.
  - `text-gray-500` → `text-base-content/60` (AC-4).
- Test `apps/web/src/app/admin/authorization/page.test.tsx`: existing cases kept; markup-only edits: credential rows are counted as `tbody tr` instead of `li`, and the "Created …" / "Expires …" checks look at the table cells. New:
  - AC-25: grants → each row shows name, verification text with an svg icon, connected and last-used values; none → empty state with a link to `/admin/mcp`.
  - AC-26 / AC-2: Administrator → `Approve Claude Desktop` has no `btn-error` class, Revoke has `btn-error`; Revoke → `alertdialog`, Cancel focused, DELETE only after confirming (existing case). Writer → no Approve / Remove approval button (existing case).
  - AC-27: details closed on load; credentials table shows text badges active / expired / revoked and exactly one Revoke (the active row).
  - AC-28: Issue → value shown with the warning; "I've copied it" → `document.body.innerHTML` no longer contains `mcp_id.secret`, no input has that value, and no control re-shows it; issuing again shows only the new value.

### 11. MCP connect page (R-M1..R-M4, R-G3; AC-29..AC-32)
File `apps/web/src/app/admin/mcp/page.tsx` (auth branches unchanged).
- Hero card `section` labelled by h2 "Connect an app" (existing test needs this heading): label "MCP server URL", read-only `input font-mono text-lg w-full` with `getApiUrl('/mcp')`, `btn btn-primary` Copy with `aria-label="Copy MCP server URL"`. Copy: `await navigator.clipboard.writeText(serverUrl)` → `toast.success('Copied')`; on rejection (or no `navigator.clipboard`) → `toast.error('Could not copy. Select the URL and copy it manually.')`.
- Steps: the existing `ol aria-label="Connect steps"` with the same three texts and the "Authorization" link, styled `grid grid-cols-1 lg:grid-cols-3 gap-4` with each `li` a card (stacked below `lg`).
- "View connected apps" `Link` to `/admin/authorization` (outside the steps list).
- Client setup: `role="tablist"` "Client setup" with tabs Claude Desktop, Claude Code, Cursor, Generic (roving `tabIndex`, ArrowLeft/ArrowRight/Home/End move selection and focus); one `role="tabpanel"`. Every snippet is a template string over `serverUrl`; no `example.com`. Wording per client: use the client-specific menu path / command / file path only if the implementer confirms it on that client's official documentation and records the URL for the PR description; otherwise the tab says "Open your app's MCP / connector settings and add a remote server with this URL: {serverUrl}". The note "Snippets are illustrative. Menu names and file paths can differ between app versions." is a plain `<p>` (the existing test forbids `role="note"`).
- Technical details: the existing `<details>` with production text, unchanged.
- `text-gray-500` → `text-base-content/60`.
- Test `apps/web/src/app/admin/mcp/page.test.tsx` (add `vi.mock('sonner', …)`): existing cases unchanged. New:
  - AC-29: input value equals `getApiUrl('/mcp')`; Copy → `writeText` called with it and `toast.success('Copied')`; `writeText` rejecting → `toast.error` called.
  - AC-30: three step items with production texts and the `/admin/authorization` link.
  - AC-31: for each of the four tabs, the panel contains the server URL and not `example.com`; ArrowRight from the first tab selects and focuses the second, ArrowLeft goes back.
  - AC-32: "View connected apps" link to `/admin/authorization`; Technical details contains `/.well-known/oauth-protected-resource/mcp` and the upgrade note.

### 12. Whole-change checks (AC-1, AC-3, AC-4, AC-24, AC-33; Review ACs)
Run the Proof commands below. Then prepare, for the Test / Deploy stages: the PR description section listing an official URL per client-specific MCP snippet (or "generic wording"), and the Review items AC-5, AC-6, AC-7 (axe), AC-8, AC-30 (layout), AC-31 (sources), AC-34 with screenshots in `emerald` and `dark` at 375px and 1280px.

### Parallel work
Step 1 goes first (Steps 3, 4, 5, 9 use `ModalDialog` and the jsdom polyfill). After it, four independent tracks can run in separate worktrees and merge in any order:
- A: Steps 3 → 4 → 5 → 6 (Users; Step 6's App test also renders the backup/authorization/mcp routes but only asserts guard texts that already exist).
- B: Steps 7 → 8 → 9 (Backup).
- C: Step 10 (Authorization).
- D: Step 11 (MCP).
Step 2 (shell) is independent of all. Step 12 runs last on the merged branch.

### AC → step map
| AC | Step | AC | Step | AC | Step |
|---|---|---|---|---|---|
| AC-1 | 6, 12 | AC-13 | 4 | AC-25 | 10 |
| AC-2 | 6, 10 | AC-14 | 3, 4, 5 | AC-26 | 10 |
| AC-3 | 12 | AC-15 | 3, 5 | AC-27 | 10 |
| AC-4 | 10, 11, 12 | AC-16 | 4, 5 | AC-28 | 10 |
| AC-5 | 12 (Review) | AC-17 | 4 | AC-29 | 11 |
| AC-6 | 2, 12 (Review) | AC-18 | 7 | AC-30 | 11, 12 |
| AC-7 | 1, 4, 5, 10, 12 | AC-19 | 9 | AC-31 | 11, 12 |
| AC-8 | 5, 9, 12 (Review) | AC-20 | 9 | AC-32 | 11 |
| AC-9 | 5 | AC-21 | 9 | AC-33 | 12 |
| AC-10 | 3, 5 | AC-22 | 8 | AC-34 | 12 (Review) |
| AC-11 | 6 | AC-23 | 8 | | |
| AC-12 | 4 | AC-24 | 9, 12 | | |

## Files touched

| File | Change | Step |
|---|---|---|
| `apps/web/src/test/setup.ts` | guarded `showModal` / `close` / Escape polyfill for jsdom | 1 |
| `apps/web/src/app/admin/components/modal-dialog.tsx` | new | 1 |
| `apps/web/src/app/admin/components/modal-dialog.test.tsx` | new | 1 |
| `apps/web/src/app/admin/components/top-bar.tsx` | sticky, full-bleed bottom border, divider removed | 2 |
| `apps/web/src/app/admin/components/left-menu.tsx` | `border-r border-base-300` | 2 |
| `apps/web/src/app/admin/layout.tsx` | only if the mobile sidebar sits under the sticky bar: `z-40` on `drawer-side` | 2 |
| `apps/web/src/app/admin/users/user-form.tsx` | drawer props, load-error callback, self ban lock, error summary, footer, FAB removed, Reset dialog on `ModalDialog` | 3 |
| `apps/web/src/app/admin/users/user-form.test.tsx` | new | 3 |
| `apps/web/src/app/admin/users/page.tsx` | stats, chips, search, count text, states, row menu, confirm on `ModalDialog`, `?user=` drawer | 4, 5 |
| `apps/web/src/app/admin/users/page.test.tsx` | new | 4, 5 |
| `apps/web/src/app/admin/users/user-drawer.tsx` | new | 5 |
| `apps/web/src/app/admin/users/create/page.tsx` | redirect | 6 |
| `apps/web/src/app/admin/users/edit/page.tsx` | redirect | 6 |
| `apps/web/src/App.admin-routes.test.tsx` | new | 6 |
| `apps/web/src/app/admin/backup/components/backup-summary.tsx` | new | 7 |
| `apps/web/src/app/admin/backup/components/backup-summary.test.tsx` | new | 7 |
| `apps/web/src/app/admin/backup/components/restore-panel.tsx` | stepper, `instancesState` / `onRetry` props | 8 |
| `apps/web/src/app/admin/backup/components/restore-panel.test.tsx` | markup-only edits + new cases | 8 |
| `apps/web/src/app/admin/backup/page.tsx` | header, summary, tabs, create dialog, job drawer, merged job-started handler | 9 |
| `apps/web/src/app/admin/backup/page.test.tsx` | markup-only edits + new cases | 9 |
| `apps/web/src/app/admin/backup/page.status.test.tsx` | markup-only edits + new cases | 9 |
| `apps/web/src/app/admin/authorization/use-mcp-credentials.ts` | `dismiss` | 10 |
| `apps/web/src/app/admin/authorization/page.tsx` | layout, reveal, table | 10 |
| `apps/web/src/app/admin/authorization/page.test.tsx` | markup-only edits + new cases | 10 |
| `apps/web/src/app/admin/mcp/page.tsx` | hero, steps grid, client tabs, link | 11 |
| `apps/web/src/app/admin/mcp/page.test.tsx` | `sonner` mock + new cases | 11 |

Not touched: `apps/web/src/App.tsx`, `apps/web/src/app/admin/layoutMain.tsx`, `apps/web/src/domains/*`, `apps/web/src/schemas/*`, `apps/api/**`, `apps/web/package.json`, `job-list.tsx`, `job-detail.tsx`, `job-create-panel.tsx`, `instance-selector.tsx`, `backup-status-banner.tsx`, `use-oauth-grants.ts`.

## Risks

**What could break**
- Restore safety (critical). The stepper wraps existing logic; a slip in `canStart`, `selectTarget` resets or the `startBackupRestore` payload would weaken a destructive guard. Mitigation: those lines are not edited (reviewer diffs them), the stepper only gates what is shown, `canStart` still gates Start inside step 4, and the existing guard tests keep running (AC-22/AC-23). The server re-checks preflight, confirmation and production regardless.
- Nested modal dialogs. Users delete confirm and Reset password over the user drawer must be native modals, or they render behind/inert under the drawer (or clipped by `modal-box`'s `scale`). Step 1's `ModalDialog` is used for all of them; tests cover confirm-over-drawer (AC-16).
- Test environment. jsdom has no `showModal`; the polyfill in `setup.ts` is guarded (only defines missing methods) and imitates the browser (open attribute, `close` event, Esc → `cancel` → close). If a future jsdom adds `showModal`, the polyfill steps aside. Browser behavior (focus trap, inert background, top layer) is checked in Review AC-7/AC-8, not by unit tests.
- StrictMode double effects calling `showModal()` twice would throw; guarded with `if (!dialog.open)`.
- Existing tests that encode old markup need edits: restore-panel (steps), backup page tests (create button now in a dialog, restore behind a tab), authorization (credentials table instead of `li`, Created/Expires in cells). Rule: only selectors and navigation change, never an asserted rule or text. Reviewer checks these diffs.
- Shell. Sticky top bar affects every admin page; removing the `divider` shifts content up by about 1rem on every admin page (AC-6 review accepts; alternative kept below). If the mobile sidebar renders under the bar, the `z-40` fallback in Step 2 fixes it.
- Users. Client-side filtering over the first 200 users is the same ceiling as today (spec Risks). The fetch-error state is a deliberate UX change (note 6): a failed load now shows "Could not load users." + Retry instead of "No users yet"; no backend state is added. Self-ban stays client-side only (spec critical risk, unchanged; needs human acceptance or a follow-up intent).
- `UserForm` props become required and the FAB is removed. Safe only because after Step 6 the drawer is its sole caller; Step 3 greps `UserForm` imports to confirm before removing.
- Backup tabs (note 3). Leaving the Restore tab discards restore progress; accepted as safer and required by AC-19.
- Job drawer auto-open (note 2). After a restore starts from the Restore tab, the job drawer opens over it; closing it shows the "Restore started" status still in place.
- MCP snippet wording for third-party apps can be wrong or go stale; Step 11 only uses client-specific paths it verified against official docs, otherwise generic wording.

**Riskiest step:** Step 8 (restore stepper), for the safety reason above. Second: Step 5 (URL-addressed native-modal drawer, focus return and nested confirm).

**Rejected options**
- Drawer-owned Save button using the `form` attribute: cannot see `isSubmitting`, so it could double-submit; the footer lives inside `UserForm` instead.
- Keeping `RestorePanel` mounted but hidden across tabs: would keep restore controls in the DOM (fails AC-19) and keep a half-done destructive flow alive invisibly.
- Moving `InstanceSelector` out of the create dialog to keep Retry reachable: would duplicate the selector in the page body against the mockup; passing `instancesState` / `onRetry` into restore step 1 is smaller and keeps Retry reachable when Create is hidden.
- Auto-advancing the stepper on upload / preflight pass, or relying on clamping alone: clamping with a stale `viewStep` would jump the view forward after a reset; explicit `setViewStep(2)` on file change prevents that.
- DaisyUI `modal-open` class dialogs (current pattern) for the drawers: no inert background, no native Esc/focus handling, and they cannot stack above a native modal.
- Keeping the `divider` under a sticky bar (double line) or leaving the border inside `px-6` (hairline stops short of the edges, note 7): replaced by one full-bleed `border-b`.
- Content-area restyle in `layoutMain.tsx` (tinted background, padding): out of scope per spec §1.
- A shared Tabs component for two tablists (backup 2 tabs, MCP 4 tabs): inline handlers are shorter.

## Proof

Run in `apps/web`:

| Command | Expected |
|---|---|
| `pnpm vitest run src/app/admin/components src/test` | Step 1–2 tests pass, incl. `modal-dialog.test.tsx`, `left-menu.test.tsx`, `admin-only-route.test.tsx` |
| `pnpm vitest run src/app/admin/users` | `user-form.test.tsx`, `page.test.tsx` pass (AC-7, AC-9, AC-10, AC-12..AC-17) |
| `pnpm vitest run src/App.test.tsx src/App.admin-routes.test.tsx` | pass (AC-2, AC-11, existing TS-35) |
| `pnpm vitest run src/app/admin/backup` | all backup tests pass, incl. `backup-summary.test.tsx`, `restore-panel.test.tsx`, `page.test.tsx`, `page.status.test.tsx`, unchanged `job-list.test.tsx`, `job-detail.test.tsx`, `backup-status-banner.test.tsx` (AC-18..AC-23) |
| `pnpm vitest run src/app/admin/authorization src/app/admin/mcp` | pass (AC-2 Approve part, AC-25..AC-32) |
| `pnpm test` | exit 0, no failed or skipped-new tests (AC-33) |
| `pnpm lint` | exit 0 (AC-33) |
| `pnpm build` | exit 0 (AC-33) |

Run at the repo root:

| Command | Expected |
|---|---|
| `git diff main -- apps/web/src/App.tsx` | empty (AC-1) |
| `git diff --stat main -- apps/api apps/web/src/domains apps/web/src/schemas` and `git diff --stat main \| grep -iE "migration\|schema"` | no output (AC-3) |
| `grep -rnE "(text\|bg\|border)-(gray\|slate\|green\|red\|blue)-[0-9]" apps/web/src/app/admin/{users,backup,authorization,mcp}` | no output (AC-4) |
| `git diff main -- apps/web/package.json` | empty (AC-4) |
| `grep -rn "Mockup only\|Preview banner state\|Preview jobs table state" apps/web/src` | no output (AC-24) |

Review items handed to Test (not provable by command): AC-5 action inventory on a local stack, AC-6 other pages unchanged apart from the shell chrome, AC-7 axe in both themes, AC-8 375px / 1280px, AC-30 layout, AC-31 PR source list, AC-34 side-by-side with `design/pages/admin-redesign/`.
