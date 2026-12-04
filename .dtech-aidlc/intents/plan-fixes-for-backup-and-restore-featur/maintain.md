# Maintain: plan-fixes-for-backup-and-restore-featur

Local disposable stack only (`http://localhost:3002`, instance id `local-test`). Production was not used. `review.md` (not-ready / no restore) is stale versus later restore evidence in `test-report.md`.

## Observed

Success signals from `intent.md` checked against `test-report.md` (updated 2026-12-04) and `manual-evidence/`.

1. **Issue dispositions (in band for classification; residual setup/lint gaps).** Source: `test-report.md` AC1. `HOST_NOT_ALLOWED` / `TLS_REQUIRED` are intended when the API binds `HOST=0.0.0.0` without trusted `Host` + `X-Forwarded-Proto: https`; overlay nginx/Traefik plus `BACKUP_ALLOWED_HOSTS=localhost` fixed the local path without removing safeguards. No CORS on backup routes: empty `PUBLIC_BACKUP_API_URL` + nginx `/backup` same-origin proxy. `STORAGE_UNAVAILABLE` on job `30152a17-482f-4ae8-aa7d-3ff805b31f06` because Storage at `:5000` does not serve `/storage/v1`; local secret `storage_url=http://supabase-storage:5000` unblocked backup. Pooler CRLF, empty compose `.env`, Kong OOM, Storage IPv6 healthcheck, empty frontend anon key = local setup. Remaining: `pnpm lint` 41 errors / 6 warnings; `cargo test -p domain_backup` 226 ignored (Docker/PostgreSQL testcontainers). Owner: next intent.

2. **Enabled Backup page (in band).** Source: `test-report.md` AC3. Signed-in admin at `http://localhost:3002/admin/backup`; status “Backup is ready.”; instance Local Disposable Test (`local-test`). Screenshots: `manual-evidence/backup-ready-desktop.png`, `manual-evidence/backup-ready-mobile.png`.

3. **Backup, upload, preflight, restore (in band on local-test).** Source: `test-report.md` Results and AC4–AC5. Backup `dff8aae4-5a94-47a6-a9cf-fe9029a55f4e` Succeeded (package; database/auth/storage Captured); ZIP `backup-local-test-dff8aae4.zip` (16037 bytes). Upload package `6b32002a-236b-4f47-aacc-7973ed0f971f`. Preflight Passed (source and target `local-test`); upload/preflight did not start restore. Start restore stayed disabled until typed `local-test`. Restore `2fee15cd-7204-4f53-ab23-fab32a7044f9` Succeeded (operation restore, step verify); recovery_point Captured; database, auth, storage Restored; finished `2026-12-04T09:04:11.614565+00:00`. Evidence: `restore-local-test-2fee15cd-succeeded.png`, `restore-local-test-2fee15cd-job-details.png`. Rejected-preflight path not re-screenshot in this session.

4. **Isolation (in band).** Source: `test-report.md` Commands run and AC5. Target `local-test` only; production not used; no database wipe.

5. **Lint/tests/build (lint out of band; tests/build in band).** Source: `test-report.md` Commands run. `pnpm lint` exit 1 — 41 errors, 6 warnings; recorded, not waived as a restore defect. `pnpm test` 199 passed; `pnpm build` passed. `cargo test -p domain_backup` 238 passed, 0 failed, 226 ignored.

6. **Keyboard / responsive matrix (out of band / partial).** Source: `test-report.md` AC8–AC9. Keyboard-only authenticated walkthrough not done (Orca mouse/eval used). Responsive: desktop/mobile ready, failed, and restore success captured; not the full 375×812 / 1280 px five-state matrix (idle, running, failed, preflight-passed, preflight-rejected).

## Diagnosis

`review.md` judged not-ready because restore had not yet run; later local restore succeeded on `local-test`. Host/TLS errors were policy working as designed, not product bugs. Backup failure `STORAGE_UNAVAILABLE` was local URL routing (Kong strip vs direct Storage), not a restore-safeguard defect. Lint, ignored Docker tests, Storage IPv6 healthcheck, incomplete keyboard/responsive coverage, and missing rejected-preflight screenshots remain; they did not block the isolated restore path.

## Action

Do not change production. Proposed (human-authorized): (1) fix remaining web ESLint 41/6 without relaxing restore policy; (2) complete keyboard-only walkthrough and the 10-cell responsive matrix including preflight-rejected; (3) document or fix Storage healthcheck IPv6 vs actual HTTP on `:5000`; (4) keep overlay pattern (empty `PUBLIC_BACKUP_API_URL`, `/backup` proxy, `storage_url` to Storage origin, Traefik/nginx Host+HTTPS headers) in local test compose; (5) do not treat ignored 226 testcontainers tests as a product fail until Docker Postgres CI is in scope.

## Lessons

- 2026-12-04: When API binds `0.0.0.0`, `HOST_NOT_ALLOWED`/`TLS_REQUIRED` are intended unless the proxy sets `Host` and `X-Forwarded-Proto: https`; do not remove host/TLS policy to unblock local UI.
- 2026-12-04: Backup HTTP API has no CORS; local web must use empty `PUBLIC_BACKUP_API_URL` and same-origin nginx `/backup` proxy.
- 2026-12-04: Direct Storage on `:5000` does not serve `/storage/v1`; instance `storage_url` must be `http://supabase-storage:5000` (or Kong-prefixed URL), not a stripped `/storage/v1` origin.
- 2026-12-04: Treat pooler CRLF, empty compose `.env`, Kong OOM, Storage IPv6 healthcheck, and empty frontend anon key as local-setup until reproduced on a clean documented stack.
- 2026-12-04: Record lint failures separately from restore defects; do not waive `pnpm lint` because backup/restore jobs succeeded.
- 2026-12-04: A deploy `review.md` of not-ready is stale once later isolated restore evidence exists; maintain against the latest `test-report.md`.

## Next intent

Close remaining verification and local-ops gaps after the successful `local-test` restore: make `apps/web` `pnpm lint` pass (41 errors, 6 warnings, including unused `ArchiveRestore`, `set-state-in-effect` on `page.tsx:40`, unused `useState` in `job-detail.tsx`); complete keyboard-only authenticated backup/restore and the 375×812 plus 1280 px matrix for idle, running, failed, preflight-passed, and preflight-rejected; capture rejected-preflight evidence; fix or document Storage healthcheck IPv6 false-unhealthy while the service answers; keep production out of scope and do not weaken host/TLS/preflight/confirmation safeguards.
