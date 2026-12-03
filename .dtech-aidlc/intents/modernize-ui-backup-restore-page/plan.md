# Plan: modernize ui backup/restore page

Intent id: `modernize-ui-backup-restore-page`. All paths are under `apps/web/src/app/admin/backup/` unless stated. Commands run from `apps/web/`. UI-only: no change to `apps/api/` or `apps/web/src/domains/`, no new component, hook or dependency. Commit once per step, message `modernize-ui-backup-restore-page step N: ...`.

## Steps

Steps 1 to 5 each touch one component and its own test file, so they can run in parallel in separate worktrees. Step 6 must come after step 1 (it removes the page's inline created alert that step 1 replaces with a toast). Steps 7 and 8 come last.

1. **JobCreatePanel to toasts (R3, AC3)** — Parallel. Test first: in `components/job-create-panel.test.tsx` add the `sonner` mock and change the failure test to assert `toast.error('Unable to create the backup job. Try again.')` with no `role="alert"`, and the created test to assert `toast.success` with the job id. Then in `components/job-create-panel.tsx` call `toast.success(\`Backup job created. Reference: ${job.id}\`)` on success and `toast.error(...)` on failure, drop the `failed` state and inline `alert-error`. Keep the `inFlight` ref, fresh `crypto.randomUUID()` key, disabled rules and spinner. The `ts52_*` tests stay as they are.

2. **JobDetail download toasts and inline high-risk alerts (R3, R4, AC4, AC7)** — Parallel. Test first in `components/job-detail.test.tsx`: add the `sonner` mock, move the download failure test to `toast.error` containing `CHECKSUM_MISMATCH`, add a download success test for `toast.success`, and add assertions that `recovery-required` is a `role="alert"` with `alert-warning`, that `ROLLED_BACK` renders an `alert` containing "rolled back", and that neither calls `toast`. Then in `components/job-detail.tsx`: toasts for download success and failure (same code mapping), remove `downloadError` and its inline alert, add the `Download` icon, wrap `recovery-required` in `alert alert-warning` `role="alert"` with an `AlertTriangle` icon, and make the `ROLLED_BACK` paragraph an `alert alert-warning` `role="status"` with the same text. `ts18_*` and `ts12a_*` stay unchanged.

3. **JobList skeleton and table style (R5, R8, AC8, AC9)** — Parallel. Test first: add a test in `components/job-list.test.tsx` that `phase: 'loading'` with no jobs renders `.skeleton` inside a `table` and `getByRole('status')` still has "Loading backup jobs.". Then in `components/job-list.tsx` render `<TableSkeleton rows={3} columns={4} />` (from `../../components/skeleton/table-skeleton`) in that state, add `sr-only` to the live region only while the skeleton shows, use `table table-sm table-zebra` in `overflow-x-auto rounded-lg border border-base-300` with a `bg-base-200/50` header row, and `flex flex-wrap` on the Refresh row. Existing `ts36_*`, `ts37_*`, `ts18_*` and alert tests stay unchanged.

4. **InstanceSelector skeleton and wrapping (R5, R8, AC8, AC9)** — Parallel. Test first in `components/instance-selector.test.tsx`: loading state has `getByRole('status', { name: /loading backup instances/i })` containing `.skeleton` and no `.loading-spinner`. Then in `components/instance-selector.tsx`: 2 rows of `skeleton h-6 w-64 max-w-full` inside the same `role="status"` element and `aria-label`, instance rows `flex flex-wrap items-center gap-3`, legend `label-text font-medium`. Error and empty states unchanged.

5. **RestorePanel markup, forms, feedback split (R3, R4, R6, R7, R8, AC5, AC6, AC10, AC12, AC14)** — Parallel, risky, so test first. In `components/restore-panel.test.tsx`: add the `sonner` mock. Add new tests for the label structure (`label.label > span.label-text`, input inside `.form-control`, `aria-describedby` text contains `local-1`), the "Overwrites all data on the selected target instance." text, the upload/preflight toasts, and the start toasts. Move only the upload rejection assertion (`ZIP_CORRUPT`) to `toast.error`. Do not edit any `expect` in `ac26_*`, `keeps start disabled when the verdict is rejected...`, `makes only restore-capable instances selectable...`, `shows the safe reason code when a request fails` (still inline `INSTANCE_BUSY` `role="alert"`, plus a `toast.error` assertion added), and `starts the restore with a fresh Idempotency-Key...`. Then in `components/restore-panel.tsx`: heading becomes the `card-title` row (`ArchiveRestore` icon in `bg-error/10 text-error`, description text), form-control/label/label-text pattern for the file and confirm fields with the `label-text-alt` hint linked by `aria-describedby` outside the `<label>`, `btn btn-sm btn-outline` Upload and Preflight in a `flex flex-wrap gap-2` row with `loading-spinner loading-xs`, `ShieldAlert` on Start restore, and `run(action, kind)` with `'routine'` (toast only) for upload and preflight and `'restore'` (inline alert plus toast) for start. VerdictPanel gets the `badge` with `ShieldCheck` or `ShieldAlert` and a visible label, a zebra bordered `overflow-x-auto` counts table, and warnings in an inline `alert alert-warning`. Do not touch `canStart`, `selectTarget` resets, the `inFlight` guard or the payloads. After the edit, run `git diff` on this file and confirm the logic lines are untouched.

6. **Page header, cards, created alert removal (R1, R2, R7, R8, AC1, AC2, AC12)** — After step 1. Test first in `page.test.tsx`: add the `sonner` mock, change the `findByText(/job-1/)` assertion to `toast.success` containing `job-1`, add tests that the `h1` parent has `flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4`, the three card class sets (`border-t-primary`, `border-t-error`, `shadow-sm`), and the `DatabaseBackup` icon in a `bg-primary/10` container. Then in `page.tsx`: flex header row, the three `card bg-base-100` wrappers with `card-title` rows and icons (`DatabaseBackup`, `ListChecks`), remove the `created` state and its `alert-success`, keep `handleCreated` selecting the job and refreshing jobs and status, keep section order. `page.status.test.tsx` is expected to pass unchanged.

7. **Whole-suite checks (R9, AC1, AC8, AC14, AC15)** — Sequential, after steps 1 to 6 are merged. Run `pnpm test -- src/app/admin/backup src/domains/backup.test.ts`, `pnpm lint`, `pnpm build`, `grep -rn "card bg-base-200" src/app/admin/backup/` (must print nothing), `git diff --stat main...HEAD -- apps/api apps/web/src/domains` (must print nothing), and a `git diff main...HEAD` scan of the test files to confirm no `expect` line was removed from the gate tests listed in AC14. Fix and re-commit if anything fails.

8. **Manual checks for the test stage (AC11, AC13)** — Sequential, human-assisted. These cannot be proven by unit tests, so they are not done in the build pass. Run `pnpm dev`, do the keyboard-only walkthrough (AC11), and check `scrollWidth <= innerWidth` at 375 x 812 with screenshots at 375 px and 1280 px for idle, running, failed, preflight-passed and preflight-rejected states, in light and dark themes (AC13). Record results for `test-report.md`. The `restore-panel.tsx` diff gets a human review before merge, per the spec's critical risk.

## Files touched

- `apps/web/src/app/admin/backup/page.tsx` — header row, three card wrappers, remove `created` state and alert (R1, R2, R7).
- `apps/web/src/app/admin/backup/page.test.tsx` — sonner mock, `job-1` assertion moves to toast, header and card class tests.
- `apps/web/src/app/admin/backup/components/job-create-panel.tsx` — success and failure toasts, drop `failed` state (R3).
- `apps/web/src/app/admin/backup/components/job-create-panel.test.tsx` — sonner mock, failure and created assertions move to toast.
- `apps/web/src/app/admin/backup/components/job-detail.tsx` — download toasts, recovery-required and `ROLLED_BACK` inline alerts, `Download` icon (R3, R4).
- `apps/web/src/app/admin/backup/components/job-detail.test.tsx` — sonner mock, download failure to toast, new alert and no-toast tests.
- `apps/web/src/app/admin/backup/components/job-list.tsx` — `TableSkeleton`, `sr-only` live region, table styling, wrapping Refresh row (R5, R8).
- `apps/web/src/app/admin/backup/components/job-list.test.tsx` — new skeleton loading test.
- `apps/web/src/app/admin/backup/components/instance-selector.tsx` — skeleton rows, wrapping rows, legend class (R5, R8).
- `apps/web/src/app/admin/backup/components/instance-selector.test.tsx` — loading state skeleton test.
- `apps/web/src/app/admin/backup/components/restore-panel.tsx` — card-title, form-control labels, buttons, `run(action, kind)`, VerdictPanel (R3, R4, R6, R7, R8).
- `apps/web/src/app/admin/backup/components/restore-panel.test.tsx` — sonner mock, new label, text and toast tests, `ZIP_CORRUPT` assertion moves to toast. Gate tests keep their assertions.
- `.dtech-aidlc/intents/modernize-ui-backup-restore-page/plan.md` — this plan, updated if the work deviates.
- Read only, not changed: `apps/web/src/app/admin/components/skeleton/table-skeleton.tsx`, `apps/web/src/App.tsx` (Toaster), `apps/web/design/my-cms-style-guide.html`, `components/backup-status-banner.tsx`, `components/job-status-badge.tsx`, `page.status.test.tsx`, `hooks/*`, `apps/web/src/domains/backup.ts`.

## Test approach

Runner is vitest with Testing Library. Narrow command per step: `pnpm test -- src/app/admin/backup/<path of the step's test file>`. Every step reads the output before the commit.

| Step | Requirement and AC | Test that proves it |
|---|---|---|
| 1 | R3, AC3 | `job-create-panel.test.tsx` toast assertions plus unchanged `ts52_*` tests |
| 2 | R3, R4, AC4, AC7 | `job-detail.test.tsx` download toasts, `recovery-required` and `ROLLED_BACK` alert tests with no toast |
| 3 | R5, R8, AC8, AC9 | `job-list.test.tsx` new skeleton test, existing `ts36_*` and alert tests unchanged |
| 4 | R5, R8, AC8, AC9 | `instance-selector.test.tsx` loading skeleton test, existing tests unchanged |
| 5 | R3, R4, R6, R7, AC5, AC6, AC10, AC12 | `restore-panel.test.tsx` new label, text, toast tests. Gate tests (`ac26_*`, rejected verdict, restore-capable instances, safe reason code) run unchanged. Test first because this is the destructive-action guard. |
| 6 | R1, R2, R7, AC1, AC2, AC12 | `page.test.tsx` header, card and icon class tests, `job-1` toast test. `page.status.test.tsx` passes unchanged (AC8). |
| 7 | R9, AC1, AC8, AC14, AC15 | Full backup suite plus `src/domains/backup.test.ts`, `pnpm lint`, `pnpm build`, the `grep` and `git diff --stat` commands, and a diff scan for removed `expect` lines |
| 8 | AC11, AC13 | Manual run on localhost with screenshots, recorded in `test-report.md` by the test stage. Not claimed as passed by the build pass. |

Test-weakening rule: an assertion that moves from inline text to a toast keeps the same text or code (`stringContaining`). No assertion is deleted. Step 7 checks this with `git diff`.
