# Test report: Plan fixes for backup and restore feature problems

## Commands run

- `cd apps/web && pnpm lint` — exit code 1. ESLint loaded successfully but reported 41 errors and 6 warnings (47 problems); backup page errors include unused `ArchiveRestore` and `react-hooks/set-state-in-effect` (`page.tsx:40`), and `job-detail.tsx` has an unused `useState`. Other application/test errors also remain.
- `cd apps/web && pnpm test` — exit code 0. Vitest: 33 test files passed, 199 tests passed.
- `cd apps/web && pnpm build` — exit code 0. Rsbuild completed; one CSS optimizer warning (`@property` unknown at-rule) and outdated Browserslist data notice.
- `cd apps/api && cargo test -p domain_backup` — exit code 0 on rerun after correcting the Windows ZIP fixture to mark the central-directory creator OS as Unix. Result: 238 passed, 0 failed, 226 ignored. Ignored tests require Docker/PostgreSQL testcontainers.
- `cd apps/api && cargo test -p domain_backup symlink_and_special_modes_are_rejected -- --nocapture` — exit code 0; targeted regression test passed.
- `cd apps/api && cargo test -p domain_backup policy` — exit code 0. 6 passed, 1 ignored; policy tests include admin/loopback/origin checks, allowlisted host and HTTPS marker, and registered-instance policy recheck.
- Local Docker stack (manual, isolated): apps compose overlay `deployments/docker-swarm/apps/docker-compose.manual-test.yaml` with frontend `http://localhost:3002`, API proxied same-origin at `/backup`, instance id `local-test` (Local Disposable Test). Production was not used. No database wipe.

## Results

- Web automated tests passed (199/199); web production build passed.
- Web lint failed: 41 errors and 6 warnings. The lint configuration parsed, but the requested lint-clean outcome is not met. Decision: record as remaining blocker; do not treat as a restore-safeguard defect.
- The `domain_backup` suite passed on rerun: 238 passed, 0 failed, 226 ignored. The targeted ZIP mode regression test passed; the isolated policy subset passed (6 passed, 1 ignored).
- Signed-in local administrator reached an enabled Backup page (“Backup is ready.”) and selected instance `local-test`.
- Backup job `dff8aae4-5a94-47a6-a9cf-fe9029a55f4e` **Succeeded** (package step; database/auth/storage Captured). Prior job `30152a17-482f-4ae8-aa7d-3ff805b31f06` **Failed** with `STORAGE_UNAVAILABLE` before `storage_url` was pointed at `http://supabase-storage:5000`.
- Package uploaded as `6b32002a-236b-4f47-aacc-7973ed0f971f`. Preflight **Passed** (source and target both `local-test`). Start restore stayed disabled until confirmation text `local-test`.
- Restore job `2fee15cd-7204-4f53-ab23-fab32a7044f9` **Succeeded** (operation restore, step verify). Components: recovery_point Captured; database, auth, storage Restored. Finished `2026-12-04T09:04:11.614565+00:00`.
- Evidence (no secrets): `manual-evidence/backup-ready-desktop.png`, `backup-ready-mobile.png`, `backup-failed-desktop.png`, `backup-failed-details-desktop.png`, `backup-failed-mobile.png`, `backup-succeeded-desktop.png`, `backup-local-test-dff8aae4.zip`, `restore-local-test-2fee15cd-succeeded.png`, `restore-local-test-2fee15cd-job-details.png`.

## Acceptance criteria check

- **AC1 — partial.** Local-only dispositions: `HOST_NOT_ALLOWED`/`TLS_REQUIRED` are intended safeguards when the API binds `0.0.0.0` without trusted `Host` + `X-Forwarded-Proto: https`; overlay Traefik/nginx headers and `BACKUP_ALLOWED_HOSTS=localhost` resolved them. Empty `PUBLIC_BACKUP_API_URL` plus nginx `/backup` proxy is required because backup routes have no CORS. Storage 404 on `/storage/v1/bucket` was local routing (Kong strip vs direct Storage); local secret `storage_url=http://supabase-storage:5000` unblocked backup. Pooler CRLF, empty compose `.env`, Kong OOM, Storage IPv6 healthcheck, and frontend empty anon key were local-setup issues, not product defects. Remaining: web lint (41/6) and 226 ignored Docker tests; owner: maintain/next intent.
- **AC2 — pass (policy subset).** `cargo test -p domain_backup policy`: 6 passed, 1 ignored. Invalid config still fail-closed (`INVALID_CONFIG`). Host/TLS denials observed then corrected via overlay, not by removing safeguards.
- **AC3 — pass (local-test only).** Signed-in admin at `http://localhost:3002/admin/backup`; status Backup is ready; instance Local Disposable Test (`local-test`).
- **AC4 — pass (local-test only).** Backup succeeded (`dff8aae4-…`), ZIP downloaded (16037 bytes), upload + preflight passed; upload/preflight did not start restore. Target was `local-test` only.
- **AC5 — pass (local-test only).** Start restore disabled until typed id `local-test`. Restore `2fee15cd-…` succeeded; job details show Restored components. Rejected-preflight path was not re-exercised in this session (gap). Production not used.
- **AC6 — partial.** Full `domain_backup` 238 passed / 226 ignored. Controlled rollback/lock isolation beyond this successful restore was not separately re-run.
- **AC7 — fail (lint).** `pnpm lint` exit 1; tests and build pass; API suite pass with ignored Docker tests. Lint blocker recorded, not waived as a product restore defect.
- **AC8 — not checked.** Keyboard-only authenticated workflow was not completed; Orca mouse/eval was used.
- **AC9 — partial.** Desktop and mobile screenshots exist for idle/ready and failed backup; restore success captured on the live page. Running, preflight-rejected, and a full 1280 px matrix of all five states were not all captured.

## Gaps

- Web lint still fails (41 errors, 6 warnings).
- 226 `domain_backup` tests remain ignored (Docker/PostgreSQL testcontainers).
- Keyboard-only walkthrough not done.
- Preflight-rejected and missing-confirmation denials were enforced in UI (`Start restore` disabled) but not captured as dedicated rejected-preflight screenshots.
- Storage container healthcheck may still report unhealthy on IPv6 while the service answers; local-only.
- Restore confirmation and radio `onChange` did not always fire from Orca mouse; in-page composed events were required. Product change not made in this run.
