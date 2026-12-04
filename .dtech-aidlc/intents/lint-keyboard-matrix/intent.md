## Problem

Parent intent `plan-fixes-for-backup-and-restore-featur` closed remaining restore work after a successful isolated restore on `local-test`: restore job `2fee15cd-7204-4f53-ab23-fab32a7044f9` Succeeded (verify; database, auth, storage Restored). Backup `dff8aae4-5a94-47a6-a9cf-fe9029a55f4e` Succeeded. Web tests passed (199) and `pnpm build` passed; `domain_backup` 238 passed, 226 ignored. Production was not used. ([maintain.md](../plan-fixes-for-backup-and-restore-featur/maintain.md); [test-report.md](../plan-fixes-for-backup-and-restore-featur/test-report.md))

Verification is still incomplete:

- `cd apps/web && pnpm lint` exits 1: 41 errors and 6 warnings. Backup-page issues include unused `ArchiveRestore`, `react-hooks/set-state-in-effect` at `page.tsx:40`, unused `useState` in `job-detail.tsx`, plus other app/test errors. Lint was recorded separately from restore defects and not waived because jobs succeeded. ([lessons.md](../../lessons.md))
- Keyboard-only authenticated backup/restore walkthrough was not done (Orca mouse/eval was used). Restore confirmation and radio `onChange` did not always fire from Orca mouse; in-page composed events were required.
- Required 375×812 and 1280 px matrix for idle, running, failed, preflight-passed, and preflight-rejected is incomplete. Ready/failed/restore-success screenshots exist; running, preflight-rejected, and a full 1280 px five-state set were not captured. Rejected-preflight screenshots are missing (UI kept Start restore disabled without dedicated evidence).
- Storage healthcheck IPv6 may report unhealthy while the service answers; classified local-only and optional in the parent next-intent seed.

Proposed by requester: lint keyboard matrix.

## Who

- Developers who cannot treat the web app as lint-clean while `pnpm lint` fails.
- Testers and administrators who need keyboard-only and viewport evidence that backup/restore states are usable without mouse-only tooling.

## Outcome

Web lint is clean, and the previously unchecked keyboard-only flow plus the 375×812 / 1280 px five-state matrix (including rejected preflight) are evidenced on the isolated local stack, without using production or weakening host, TLS, preflight, or confirmation safeguards.

## Signals of success

- `cd apps/web && pnpm lint` exits 0 (no remaining 41 errors / 6 warnings, including unused `ArchiveRestore`, `page.tsx:40` set-state-in-effect, unused `useState` in `job-detail.tsx`).
- `cd apps/web && pnpm test` still records 199 passed (or a documented successor count with exit 0); `pnpm build` still exits 0.
- A signed-in administrator completes backup/restore (or the documented blocked steps) using keyboard only on the authenticated Backup page; evidence names the method (no Orca mouse/eval as the only path).
- Screenshots exist for idle, running, failed, preflight-passed, and preflight-rejected at both 375×812 and 1280 px (10 cells), including dedicated rejected-preflight captures.
- Host/TLS/preflight/confirmation behavior is unchanged: Start restore remains disabled without typed target confirmation; production is unused.

## Out of scope

- Production access, production restore, production data mutation.
- Weakening host, TLS, authorization, preflight, confirmation, recovery, or isolation safeguards to make lint or UI tests pass.
- Treating 226 ignored `domain_backup` testcontainers tests as a product fail (parent: not in scope until Docker Postgres CI is).
- Storage IPv6 healthcheck false-unhealthy while the service answers: local-only; optional documentation or fix, not required to close lint/keyboard/matrix.
- Re-running a successful `local-test` restore unless needed to capture missing states.
- Open questions: Which of the 41/6 lint findings are in backup UI vs unrelated app/test files, and which must change in this intent? Can rejected-preflight be captured without a second restore? Is Storage healthcheck work deferred to a later intent?
