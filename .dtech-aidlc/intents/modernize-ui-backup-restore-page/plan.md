# Plan: modernize ui backup/restore page

## Steps
1. **Routine feedback for job creation and download.** Update create-job and download success/failure handling to use the approved Sonner copy, remove only their routine inline errors, and add the download icon. Update focused tests to assert toast copy while preserving the existing behavior and safe-code assertions. This step can run in parallel with Step 2 in separate worktrees because it touches different component and test files.
2. **Loading and responsive job/instance lists.** Add the shared table skeleton for initial job loading and selector skeleton rows, retain live-region announcements, and apply only the specified responsive table/row/button wrapping. Add the job-list skeleton test. This step can run in parallel with Step 1 in separate worktrees.
3. **Restore panel visual and feedback changes.** Apply the specified accessible form labels/hint, warning and verdict presentation, and responsive layout. Add routine upload/preflight toast behavior and restore start toasts while keeping high-risk outcomes inline. Keep `canStart`, `selectTarget` resets, in-flight guard, request payloads, and safety assertions unchanged; update/add focused tests and review the resulting diff for removed gate assertions.
4. **Backup page composition and integration.** Apply the specified header and three card treatments in the existing order, remove the redundant create-result inline state, and retain job selection/refresh behavior. Update page tests for the toast-backed created-job reference and verify the page states remain composed correctly.
5. **Acceptance verification.** Run the focused backup tests, verify protected test assertions were not weakened and that no API/domain files changed, then run the web lint and build. Check the required 375 px and 1280 px layouts for the five specified states, recording the screenshots for product-owner sign-off when a browser is available.

## Files touched
- `apps/web/src/app/admin/backup/page.tsx` — header/cards and create-result state removal.
- `apps/web/src/app/admin/backup/page.test.tsx` — create reference toast assertion and page integration coverage.
- `apps/web/src/app/admin/backup/components/job-create-panel.tsx` — routine creation toasts.
- `apps/web/src/app/admin/backup/components/job-create-panel.test.tsx` — creation success/failure toast coverage.
- `apps/web/src/app/admin/backup/components/job-detail.tsx` — download toasts/icon and persistent high-risk alerts.
- `apps/web/src/app/admin/backup/components/job-detail.test.tsx` — download toast assertions and preserved recovery/rollback assertions.
- `apps/web/src/app/admin/backup/components/job-list.tsx` — initial skeleton and responsive table/warning layout.
- `apps/web/src/app/admin/backup/components/job-list.test.tsx` — skeleton loading coverage.
- `apps/web/src/app/admin/backup/components/instance-selector.tsx` — loading skeleton and responsive instance rows.
- `apps/web/src/app/admin/backup/components/instance-selector.test.tsx` — selector loading and responsive coverage if needed for behavior assertions.
- `apps/web/src/app/admin/backup/components/restore-panel.tsx` — accessible responsive forms, verdict/warning presentation and toast/inline feedback split.
- `apps/web/src/app/admin/backup/components/restore-panel.test.tsx` — routine toast coverage and unchanged safety-gate assertions.

## Test approach
- Step 1: From `apps/web/`, run the focused Vitest files `src/app/admin/backup/components/job-create-panel.test.tsx` and `src/app/admin/backup/components/job-detail.test.tsx`; mock Sonner and assert fixed copy/safe reason codes. Preserve existing idempotency, double-submit, recovery-required and rollback checks.
- Step 2: Run `pnpm test -- src/app/admin/backup/components/job-list.test.tsx src/app/admin/backup/components/instance-selector.test.tsx`; verify the loading announcement remains available and the initial list skeleton renders.
- Step 3: Run `pnpm test -- src/app/admin/backup/components/restore-panel.test.tsx`; retain and verify typed-id/preflight gating, selection-reset, production-block, safe reason-code, escaping and payload assertions. Inspect `git diff` on protected test bodies to ensure no existing `expect` lines were removed.
- Step 4: Run `pnpm test -- src/app/admin/backup/page.test.tsx src/app/admin/backup/page.status.test.tsx`; verify section order, status integration, and created-job toast reference.
- Step 5: Run `pnpm test -- src/app/admin/backup src/domains/backup.test.ts`, then `pnpm lint` and `pnpm build` from `apps/web/`. Confirm `git diff --stat main...HEAD -- apps/api apps/web/src/domains` is empty. At 375 px and 1280 px inspect idle, running, failed, preflight-passed and preflight-rejected states for page overflow, clipped controls/text, internal-only table scrolling, and dark-theme readability; attach screenshots for product-owner sign-off. If browser/screenshot access is unavailable, report this acceptance evidence as blocked rather than claiming it passed.
