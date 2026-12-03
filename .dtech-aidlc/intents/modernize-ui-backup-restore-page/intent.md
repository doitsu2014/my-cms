# Intent: modernize ui backup/restore page

## Problem
Request, verbatim: "modernize ui backup/restore page". No ticket, screenshot or user feedback came with it.

What the page is today (`apps/web/src/app/admin/backup/`, added in commits 0021087, 8ceb568, ef7f714):
- One long page with a breadcrumb, an `h1` "Backup", a status banner, and three stacked cards: instance selector plus create button, "Backup jobs" table with an inline job detail, and the restore panel (upload, preflight diff table, type the target id, restore). Backup and restore share one scroll.
- It looks different from the other admin pages that follow `apps/web/design/my-cms-style-guide.html`:
  - Cards: backup uses `card bg-base-200` (3 times in `page.tsx`). Users, blogs and categories use `card bg-base-100 shadow-sm`.
  - Header: backup has a bare `h1` and subtitle. Users and blogs use a flex header row with the primary action button.
  - Feedback: nothing under `admin/backup/` imports `sonner`, but every other admin page and form does (15 files). Backup shows results as inline `alert` blocks only.
  - Loading: the job list shows the text "Loading backup jobs." and the selector shows a bare spinner. Three other list pages use `TableSkeleton`.
  - Forms: restore inputs use `label.block font-medium`, not the style guide's "form-control + label + label-text + input" pattern.
- The workflow is safety-critical. `docs/features/backup-restore.md` (US-04, BR-07, section 9) requires preflight before restore, typing the target id to confirm, and safe error codes, and it forbids reporting partial success. The UI has to keep all of that.

## Who
- Affected: CMS administrators. The page and its menu entry are shown only when `isAdministrator` (`left-menu.tsx:68`).
- Asked by: repository owner (Duc Tran Huu), through this intent.
- Decides: repository owner, who acts as product owner.

## Outcome
- The backup/restore page looks and behaves like the other admin pages, following the style guide's patterns for cards, headers, forms, feedback and loading.
- Backup tasks and restore tasks are easy to tell apart, so an admin always knows which instance a restore will overwrite and what state it is in.
- Every current capability, safety check and API contract works exactly as it does today.

## Signals of success
1. A side-by-side review of the backup page against the style guide's sections "Cards", "Forms", "Badges & alerts" and "Toasts (sonner), loaders, progress" finds no deviation the product owner has not accepted.
2. Each of these actions gives success and failure feedback through the same mechanism other admin pages use: create backup, download, upload, preflight, restore.
3. On first load, the job list's loading state looks the same as the loading state on the users, blogs and categories list pages.
4. Every existing test under `apps/web/src/app/admin/backup/` and in `src/domains/backup.test.ts` passes, apart from changes to visual assertions only. No test that covers the target-id confirmation, the preflight gate or safe error text is deleted or weakened.
5. On localhost, an admin completes the full path (choose instance, create backup, download, upload, preflight, confirm, restore) with only the keyboard, and every control has a visible label.
6. No backend file (`apps/api/`) and no API contract changes in the diff.
7. The product owner signs off on before and after screenshots of the page in its idle, running, failed, preflight-passed and preflight-rejected states.

## Out of scope
- Backend changes, new backup or restore features, scheduling or retention, or changes to the safety contract in `docs/features/backup-restore.md`.
- Redesigning other admin pages or the style guide itself.
- New UI libraries (the stack stays Tailwind 4, daisyUI 5, lucide and sonner).

Open questions for the product owner:
- Does "modernize" mean only visual consistency with the rest of the admin, or also restructuring the flow (for example separating backup and restore into distinct views or steps)?
- Is there specific pain behind the request (a confusing step, a mistake made, a screen that looks broken), or examples of a target look?
- Are mobile and narrow-screen layouts in scope, or desktop only?
- Should the inline success and error alerts stay next to toasts for long-running or high-risk results (restore, rollback, recovery-required), or be replaced?
