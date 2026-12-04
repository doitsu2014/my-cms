# Spec: modernize ui backup/restore page

## Requirements

Settled scope (product owner, 2026-12-02): this is a visual-consistency change only. The page keeps one scroll with the same sections in the same order, and the flow does not change (no tabs, steps or split views). Mobile and narrow screens are in scope. Routine results use sonner toasts. High-risk outcomes (restore started or failed, rollback, recovery-required) keep their inline alerts. Stack stays Tailwind 4, daisyUI 5, lucide-react 0.476, sonner 2. No backend or API change. The safety contract in `docs/features/backup-restore.md` (US-04, BR-07, section 9) is unchanged.

- **R1 Cards (Problem: cards; Outcome 1).** All three page cards use the style guide's `card bg-base-100` patterns instead of `card bg-base-200`. The "Create a backup" and "Restore from a backup package" sections are colored-stripe cards. The "Backup jobs" section is a plain `shadow-sm` card.
- **R2 Header (Problem: header; Outcome 1).** The page header uses the same flex header row as users and categories: `flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4`, with the `h1` "Backup" and its subtitle.
- **R3 Toasts for routine results (Problem: feedback; Outcome 1; Signal 2).** Create backup, download, upload and preflight report success and failure through `toast` from `sonner`. Failure toasts show the same fixed copy and safe reason codes the page shows today, and never raw server text.
- **R4 Inline alerts for high-risk outcomes (Outcome 3; settled decision).** Restore started, restore request failed, rolled back (`ROLLED_BACK`) and recovery-required stay as persistent inline daisyUI alerts. Restore start also sends a toast so that every action in Signal 2 uses the shared mechanism. Persistent page states that have their own recovery button (instance load error with Retry, job refresh warning, polling exhausted with Refresh, status banner) stay inline. They are states, not action results.
- **R5 Loading (Problem: loading; Signal 3).** On first load the job list shows the shared `TableSkeleton` the way the users, blogs and categories pages do. The instance selector shows skeleton rows instead of a bare spinner. Screen-reader announcements stay the same.
- **R6 Forms (Problem: forms; Signal 5).** Restore inputs follow the style guide's "form-control + label + label-text + input" pattern. Every control has a visible label, and the whole path works with the keyboard alone.
- **R7 Backup and restore are easy to tell apart (Outcome 2).** Each section has a `card-title` heading with a lucide icon in a tinted icon container. Backup uses the primary color and restore uses the error color. The restore card says in plain text that it overwrites the selected target, and the confirmation field shows which target id to type.
- **R8 Responsive (settled decision).** At a 375 px viewport the page has no horizontal page scroll. Tables scroll inside their own `overflow-x-auto` wrapper. Header rows, button rows and instance rows wrap or stack.
- **R9 Behaviour and safety unchanged (Outcome 3; Signals 4 and 6).** Preflight gate, typed target-id confirmation, idempotency keys, double-submit guards, safe reason codes, no partial-success reporting, the production restore block, and every API call and payload stay exactly as they are. No file under `apps/api/` and nothing in `apps/web/src/domains/backup.ts` changes.

## Design

All changes are presentational and stay inside `apps/web/src/app/admin/backup/`. Reuse only what exists: `TableSkeleton` (`apps/web/src/app/admin/components/skeleton/table-skeleton.tsx`), `Breadcrumbs`, `toast` from `sonner` (the `Toaster` is already mounted by `ToastProvider` in `apps/web/src/App.tsx`, `position="top-right"`, `richColors`, `closeButton`), and lucide icons that ship in the installed version (`DatabaseBackup`, `ListChecks`, `ArchiveRestore`, `Upload`, `ShieldCheck`, `ShieldAlert` are all present). The design adds no new component, hook, dependency or shared helper. The style guide reference is `apps/web/design/my-cms-style-guide.html`, sections 04 Spacing, 07 Forms, 08 Cards, 09 Badges & alerts, 10 Data display, and "Toasts (sonner), loaders, progress".

### Files and changes

| File | Change |
|---|---|
| `backup/page.tsx` | Header becomes the flex header row (R2). The three `card bg-base-200` wrappers become: (a) "Create a backup": `card bg-base-100 shadow-lg border-t-4 border-t-primary` with a `card-title` row (`DatabaseBackup` icon in `p-3 rounded-xl bg-primary/10 text-primary`, title, `text-sm opacity-60` description). The `InstanceSelector` and `JobCreatePanel` stay inside it in the same order. (b) "Backup jobs": `card bg-base-100 shadow-sm` with a `card-title` and `ListChecks` icon. (c) Restore: `card bg-base-100 shadow-lg border-t-4 border-t-error`. Remove the `created` state and its inline `alert-success`, because `JobCreatePanel` now sends the success toast. `handleCreated` keeps selecting the job and refreshing the jobs and status. Section order is unchanged. |
| `backup/components/job-create-panel.tsx` | On success call `toast.success(\`Backup job created. Reference: ${job.id}\`)`. On failure call `toast.error('Unable to create the backup job. Try again.')` and drop the inline `alert-error` and the `failed` state. The `inFlight` ref guard, the fresh `crypto.randomUUID()` key, the disabled rules and the spinner stay. Props are unchanged. |
| `backup/components/job-detail.tsx` | Download: on success `toast.success('Backup package download started.')`; on failure `toast.error(\`Unable to download the package. Reason: ${code}\`)` using the same code mapping as today. Drop the inline download alert and its `downloadError` state. Add a `Download` icon to the button. Keep the `recovery-required` block as an inline `alert alert-warning` with `role="alert"`, and add an `AlertTriangle` icon. The `ROLLED_BACK` paragraph becomes an inline `alert alert-warning` with `role="status"`, same text. Keep the "Backup job details" heading text and the `dl` grid, which already stacks below `sm`. |
| `backup/components/job-list.tsx` | When `phase === 'loading' && jobs.length === 0`, render `<TableSkeleton rows={3} columns={4} />`. The existing `role="status"` live region stays in the DOM with the same text and gets `sr-only` only while the skeleton is visible. Table: `table table-sm table-zebra` inside `overflow-x-auto rounded-lg border border-base-300`, with a `bg-base-200/50` header row as in style guide section 10. The warning and exhausted alerts are unchanged, except that the Refresh button row uses `flex flex-wrap`. |
| `backup/components/instance-selector.tsx` | Loading becomes 2 rows of `skeleton h-6 w-64 max-w-full` inside the same `role="status"` element with `aria-label="Loading backup instances"`. Each instance row uses `flex flex-wrap items-center gap-3` so the badge and reason wrap on narrow screens. Legend becomes `label-text font-medium`. Error and empty states are unchanged (both are persistent states). |
| `backup/components/restore-panel.tsx` | The `<h2 id="backup-restore-heading">` keeps its text and becomes the `card-title` row with an `ArchiveRestore` icon in `bg-error/10 text-error`, plus the description "Overwrites all data on the selected target instance." File field: `div.form-control w-full sm:max-w-md`, then `label.label[htmlFor=restore-package-file] > span.label-text font-medium` "Backup package (.zip)", then `file-input file-input-bordered w-full`. Confirm field: same pattern with label "Type the target id to confirm", input `input input-bordered w-full sm:max-w-md focus:input-primary`, and after it a `div.label > span.label-text-alt` hint "Type {targetId} to confirm." (only when a target is chosen) linked by `aria-describedby`. The hint sits outside the `<label>` so the accessible names stay exact. Upload and Preflight buttons become `btn btn-sm btn-outline` in a `flex flex-wrap gap-2` row, with a `loading-spinner loading-xs` while `busy`. Start restore stays `btn btn-error` and gains a `ShieldAlert` icon. The "Package uploaded. Reference: …" line stays visible text. Feedback: `run()` gets a second argument, `kind: 'routine' \| 'restore'`. For upload and preflight (`routine`), a failure calls `toast.error(\`The request failed. Reason: ${code}\`)` and does not set the inline error. Upload success calls `toast.success(\`Package uploaded. Reference: ${pkg.id}\`)`. A preflight result calls `toast.success('Preflight passed.')` or `toast.error(\`Preflight rejected. Reason: ${reason_code}\`)`. For start (`restore`), a failure keeps the inline `role="alert" alert-error` and also calls `toast.error`. Success keeps the inline `role="status" alert-success` "Restore started. Reference: …" and also calls `toast.success`. VerdictPanel: the heading text stays "Preflight passed" / "Preflight rejected (CODE)", preceded by a `badge badge-success` (`ShieldCheck`) or `badge badge-error` (`ShieldAlert`) that has a visible label. The counts table uses the zebra table inside a bordered `overflow-x-auto` wrapper. Warnings render inside an inline `alert alert-warning` list (they are part of the confirmation evidence in US-04). `canStart`, `selectTarget` resets, the `inFlight` guard and the payloads stay byte-for-byte the same in logic. |
| `backup/components/backup-status-banner.tsx`, `job-status-badge.tsx` | No change. They already follow the badge and alert patterns. |
| Tests under `backup/` | Add `vi.mock('sonner', () => ({ toast: { success: vi.fn(), error: vi.fn() } }))` where a test now checks a routine result. Replace inline-text assertions for create failure, download failure, upload rejection (`ZIP_CORRUPT`) and the created-job reference (`page.test.tsx` `findByText(/job-1/)`) with `expect(toast.error\|success).toHaveBeenCalledWith(expect.stringContaining(...))` on the same text or code. Every test of the preflight gate, typed confirmation, idempotency key, double submit, safe reason code on restore (`INSTANCE_BUSY` inline alert), escaping (TS-18) and production block keeps its current assertions. Add one test for the skeleton loading state in `job-list.test.tsx`. |

### Interfaces and data

- No prop, type or exported signature changes. The one internal change is the private `run(action, kind)` helper in `restore-panel.tsx`.
- No change to `apps/web/src/domains/backup.ts`, the API, the database or the stored data.
- Toast text uses only fixed copy, job and package ids, and the closed set of safe reason codes the page already displays. Server labels are not put into toasts. Sonner renders string messages as React text, so the TS-18 escaping guarantee holds.

### Deliberately not done

- The "Create backup" button stays in the "Create a backup" card next to the instance selector and is not moved into the page header. Moving it would put the action before its input in tab order, which is a flow change, and that is out of scope.
- The polling and status states are not turned into toasts. They carry recovery buttons and must stay visible.

## Diagrams

Use case. The actors and goals do not change. Only how results are shown changes.

```mermaid
flowchart LR
  Admin([CMS administrator])
  Admin --> UC1[Choose instance and create backup]
  Admin --> UC2[Watch backup jobs and open job details]
  Admin --> UC3[Download a succeeded backup package]
  Admin --> UC4[Upload package and run preflight for a restore target]
  Admin --> UC5[Type target id and start restore]
  UC1 -. toast .-> T((sonner Toaster))
  UC3 -. toast .-> T
  UC4 -. toast .-> T
  UC5 -. toast + inline alert .-> A[[Inline alert in RestorePanel]]
  UC2 -. inline alert: rolled back / recovery-required .-> D[[Inline alert in JobDetail]]
```

Changed flow: create backup (`page.tsx`, `JobCreatePanel`).

```mermaid
sequenceDiagram
  actor Admin
  participant Page as AdminBackupPage (page.tsx)
  participant Create as JobCreatePanel
  participant Domain as domains/backup.ts
  participant Toast as sonner toast
  Admin->>Create: click "Create backup"
  Create->>Create: inFlight guard, fresh Idempotency-Key
  Create->>Domain: createBackupJob(token, instanceId, key)
  alt success
    Domain-->>Create: { job, replayed }
    Create->>Toast: toast.success("Backup job created. Reference: id")
    Create->>Page: onCreated(job)
    Page->>Page: select job, refresh jobs and status
  else failure
    Domain-->>Create: throws
    Create->>Toast: toast.error("Unable to create the backup job. Try again.")
  end
```

Changed flow: download (`JobDetail`).

```mermaid
sequenceDiagram
  actor Admin
  participant Detail as JobDetail
  participant Domain as domains/backup.ts
  participant Toast as sonner toast
  Admin->>Detail: click "Download" (succeeded backup only)
  Detail->>Domain: downloadBackupPackage(token, job.id)
  alt success
    Domain-->>Detail: resolved (browser saves file)
    Detail->>Toast: toast.success("Backup package download started.")
  else failure
    Domain-->>Detail: BackupApiError(reasonCode)
    Detail->>Toast: toast.error("Unable to download the package. Reason: CODE")
  end
```

Changed flow: upload, preflight, restore (`RestorePanel`). The gate logic is unchanged.

```mermaid
sequenceDiagram
  actor Admin
  participant Restore as RestorePanel
  participant Domain as domains/backup.ts
  participant Toast as sonner toast
  participant Inline as Inline alert (RestorePanel)
  Admin->>Restore: choose target, choose .zip, click "Upload"
  Restore->>Domain: uploadBackupPackage(token, targetId, file)
  alt ok
    Restore->>Toast: toast.success("Package uploaded. Reference: id")
  else error
    Restore->>Toast: toast.error("The request failed. Reason: CODE")
  end
  Admin->>Restore: click "Preflight"
  Restore->>Domain: runBackupPreflight(token, pkg.id, targetId)
  Domain-->>Restore: verdict + report
  Restore->>Restore: render VerdictPanel inline (badge, report, counts, warnings)
  Restore->>Toast: toast.success("Preflight passed.") or toast.error("Preflight rejected. Reason: CODE")
  Admin->>Restore: type target id (canStart = passed && text === targetId)
  Admin->>Restore: click "Start restore"
  Restore->>Domain: startBackupRestore(token, {package_id, target_instance_id, confirm_target}, key)
  alt started
    Restore->>Inline: alert-success "Restore started. Reference: id" (role=status)
    Restore->>Toast: toast.success(same text)
  else error
    Restore->>Inline: alert-error "The request failed. Reason: CODE" (role=alert)
    Restore->>Toast: toast.error(same text)
  end
```

No class, ER or state diagram: the design changes no types, data or job states.

## Acceptance criteria

Commands run from `apps/web/`.

- **AC1 (R1):** `grep -rn "card bg-base-200" src/app/admin/backup/` returns nothing. Given the page renders, then the "Create a backup" and restore cards carry `card bg-base-100` with `border-t-4` (`border-t-primary` and `border-t-error`), and the "Backup jobs" card carries `card bg-base-100 shadow-sm`.
- **AC2 (R2):** Given the page renders, when inspected, then the `h1` "Backup" and its subtitle sit in an element with the classes `flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4`, and `page.test.tsx` still finds `heading level 1 /backup/i`.
- **AC3 (R3):** Given `sonner` is mocked, when create backup succeeds, then `toast.success` is called with a string containing the job id. When it fails, then `toast.error` is called with "Unable to create the backup job. Try again." and no inline alert is rendered.
- **AC4 (R3):** Given a succeeded backup job in `JobDetail`, when download resolves, then `toast.success` is called. When download rejects with `BackupApiError` reason `CHECKSUM_MISMATCH`, then `toast.error` is called with a string containing `CHECKSUM_MISMATCH`.
- **AC5 (R3):** Given `RestorePanel` with a target and a file, when upload rejects with `ZIP_CORRUPT`, then `toast.error` is called with a string containing `ZIP_CORRUPT`. When upload succeeds, then `toast.success` contains the package id. When preflight returns `passed`, then `toast.success` is called. When it returns `rejected` with `INCOMPATIBLE_TARGET`, then `toast.error` contains `INCOMPATIBLE_TARGET`, and in both cases the inline "Preflight verdict" region still renders.
- **AC6 (R4):** Given a passed preflight and a matching typed id, when restore start rejects with `INSTANCE_BUSY`, then a `role="alert"` element contains `INSTANCE_BUSY` and stays rendered, and `toast.error` is also called. When start succeeds, then a `role="status"` element shows "Restore started" with the job id and `toast.success` is called.
- **AC7 (R4):** Given `JobDetail` with `status: 'recovery-required'`, then a `role="alert"` element with class `alert-warning` shows "Recovery required" and the recovery point id. Given `status: 'failed', reason_code: 'ROLLED_BACK'`, then an inline `alert` shows "rolled back". Neither case calls `toast`.
- **AC8 (R4):** Given the instance list fails, the job refresh fails, or polling is exhausted, then the existing inline alerts with Retry or Refresh still render (existing tests in `page.test.tsx`, `job-list.test.tsx` and `instance-selector.test.tsx` pass unchanged).
- **AC9 (R5):** Given `JobList` with `phase: 'loading'` and no jobs, then the rendered output contains `.skeleton` elements inside a `table` (the `TableSkeleton` markup), and `getByRole('status')` still has the text "Loading backup jobs.". Given `InstanceSelector` with `state: 'loading'`, then `getByRole('status', { name: /loading backup instances/i })` contains `.skeleton` elements and no `.loading-spinner`.
- **AC10 (R6):** Given `RestorePanel`, then `getByLabelText('Backup package (.zip)')` and `getByLabelText(/type the target id/i)` resolve (exact names unchanged), each label element has the class `label` and contains `span.label-text`, and each input sits inside a `.form-control`. Given a selected target `local-1`, then the confirm input's `aria-describedby` points to text containing `local-1`.
- **AC11 (R6, Signal 5):** On localhost (`pnpm dev`), signed in as an administrator, using only Tab, Shift+Tab, Space, Enter and typing, the reviewer completes choose instance, create backup, open the job, download, choose restore target, choose file, upload, preflight, type the id and start restore. Every focused control shows a visible focus ring and a visible label. Result recorded in the test report.
- **AC12 (R7):** Given the page renders, then the "Create a backup" card title has a `DatabaseBackup` icon in a `bg-primary/10` container, the restore card title has an `ArchiveRestore` icon in a `bg-error/10` container, and the restore card shows the text "Overwrites all data on the selected target instance.".
- **AC13 (R8):** On localhost with the browser viewport at 375 x 812, for each of the idle, running, failed, preflight-passed and preflight-rejected states, `document.documentElement.scrollWidth <= window.innerWidth` is true. Wide tables scroll only inside their `overflow-x-auto` wrapper, and no button or text is clipped. Screenshots at 375 px and at 1280 px for each state are attached for product owner sign-off (Signal 7).
- **AC14 (R9):** `pnpm test -- src/app/admin/backup src/domains/backup.test.ts` passes. The tests `ac26_start_is_disabled_until_the_typed_id_matches_and_preflight_passed`, `keeps start disabled when the verdict is rejected and shows the reason`, `ts52_*`, `ts18_*`, `ts36_*`, `makes only restore-capable instances selectable and explains production` and `shows the safe reason code when a request fails` are present with their gate assertions unchanged (`git diff` on those test bodies shows no removed `expect` lines, only added ones).
- **AC15 (R9):** `git diff --stat main...HEAD -- apps/api apps/web/src/domains` prints nothing. `pnpm lint` and `pnpm build` succeed.

## Risks

- **critical: Safety gate regression.** The restore panel is the only UI guard in front of a destructive overwrite. Reworking its markup could weaken `canStart`, the typed-id check or the `selectTarget` resets. Mitigation: logic stays byte-for-byte the same, only markup and the private `run` feedback branch change, the gate tests in AC14 are kept, and a human reviews the `restore-panel.tsx` diff before merge. The server re-checks preflight, confirmation and production regardless (section 9).
- **critical: High-risk result only in a vanishing toast.** If a restore failure, rollback or recovery-required result were shown only as a toast, an admin could miss it after the 4 s timeout, which goes against US-04, US-06 and BR-07. Mitigation: R4 keeps them inline and persistent, and AC6 and AC7 check this.
- **Security: information disclosure in toasts.** Toasts must not show raw server messages. Mitigation: only fixed copy, ids and the existing safe reason codes go into toasts, as plain strings that sonner renders as text (TS-18 holds). No auth, token or API handling changes.
- **Test weakening.** Moving routine results to toasts changes some assertions (create failure, download failure, `ZIP_CORRUPT`, the `job-1` reference). Mitigation: each assertion moves to `toast.*` with the same text or code, it is not deleted, and AC14 checks the diff.
- **Accessibility.** Sonner's live region replaces some inline `role="alert"` announcements, and the `sr-only` change to the job list's live region must not remove it. Mitigation: the live region stays in the DOM (AC9), and the keyboard-only walkthrough is in AC11.
- **Compatibility.** No API, data or dependency change, and all icons exist in lucide-react 0.476. Narrow-screen work touches only Tailwind utility classes. Dark theme is stock daisyUI, so the tinted `/10` containers must stay readable there. This is checked during the screenshot review (AC13).
- **Data.** None: the change is UI-only and no stored data, package or job record is touched.

## Skills applied

- dtech-aidlc-design (stage process: output path, template headings and gate, read-only. The designer does not run the gate.)
- ponytail (full: reuse `TableSkeleton`, `sonner`, existing lucide icons and daisyUI classes. No new components, hooks or dependencies.)
- No organization brand, security, compliance, UX or architecture skill is installed for this repo (`.claude/skills/` is empty). The repository style guide `apps/web/design/my-cms-style-guide.html` and the safety contract in `docs/features/backup-restore.md` were applied as the governing constraints instead.
