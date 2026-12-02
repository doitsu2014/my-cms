# Intent: Plan implementing the backup-restore feature (docs/features/backup-restore.md); existing partial U1 implementation is not working

## Problem

Requester: "@docs/features/backup-restore.md => plan implement this feature. I see a part of that is implemented but not work".

The spec (`docs/features/backup-restore.md` sections 1-8) asks for this: an admin picks an instance, creates a backup, and downloads a verified ZIP with Database + GoTrue/Auth + Storage. The admin can later upload that ZIP, run preflight, confirm, and restore it with rollback and audit. What is in the repo is the U1 slice. It is synthetic-only and fails closed by design (spec section 14: "localhost, dữ liệu synthetic-only, chỉ administrator, database slice, không restore"). So none of the user-facing outcomes work today. Verified from source (not run):

- **No real backup.** The only production `CaptureAdapter` is `FixtureCaptureAdapter` (`apps/api/domain_backup/src/lifecycle/fixture_capture.rs:44`). `RealCaptureDisabledReason` / `REAL_CAPTURE_DISABLED` exist only in `domain/config.rs` and nothing else references them. The code has no ZIP dependency or writer: `zip` shows up only in tests.
- **Jobs can never succeed.** The state machine allows only `queued->running->incomplete|failed` (`domain/state_machine.rs:12`). The DB constraint `backup_jobs_u1_status_guard` and a trigger forbid `succeeded`/`recovery-required` (`migrations/m20261122_000001_backup_core.rs:35`, `m20261122_000002_backup_terminal_guards.rs`).
- **No download.** `GET /backup/jobs/{id}/download` always returns 403 `DOWNLOAD_DENIED` (`handlers/download_denied/mod.rs`). The UI says "Download is not available. This job is synthetic…" (`apps/web/src/app/admin/backup/components/job-detail.tsx:64`).
- **No upload, preflight or restore.** `POST /backup/packages`, `/backup/preflight` and `/backup/restore` always return 403 `CAPABILITY_DISABLED` "regardless of `BACKUP_ENABLED`" (`handlers/http.rs:205-207`, `handlers/disabled_capability/mod.rs`). Only the synthetic previews respond. The CLI restore always refuses (`apps/api/gateway/src/backup_cli.rs:100`).
- **Off by default, and off in the Compose stack.** The feature needs `BACKUP_ENABLED=true` plus several required `BACKUP_*` keys. No `.env` example in the repo carries them. It also forces itself off (`NON_LOOPBACK_BIND`) when the gateway binds a non-loopback host. README line 171 says "the Compose stack sets `HOST=0.0.0.0`, so it stays disabled there". The likely result: an admin opening `/admin/backup` on the normal stack sees a disabled banner.
- **U2 (real backup) is blocked.** Commit `ba9499a` added fail-closed capture config and a quiescence harness. It states: "WU-01 remains blocked: the isolated pinned Compose stack fails at PostgreSQL startup … Real capture remains disabled". The `.aidlc/` records holding the U1/U2 evidence were deleted from the working tree in `f21764f`. They exist only in git history.
- **Browser check blocked (E2E-ENV-01).** The UI at `localhost:3002` calls the API cross-origin, and no browser test approach has been chosen. The web app has only `vitest` component tests (`apps/web/package.json`).

Not verified: I did not run the API or UI. Which symptom the requester actually hit is unknown (disabled banner, jobs ending `incomplete`, no download button, or a cross-origin error). This is open question OQ-0.

The requester proposes "implement the remaining feature". No solution is chosen here.

## Who

- **Requester:** the project owner (the user input above). They also own the decisions in spec sections 7 and 8.
- **System administrators:** choose instances, create and download backups, upload ZIPs, review preflight, confirm restores (spec 1.2).
- **Operators:** follow job progress, handle failures and recovery-required states (spec 1.2).
- **CMS end users:** their data and accounts are what gets protected or replaced. They never use the feature directly.
- **Decides:** the product owner / BA confirms spec section 8. The owner approves release conditions (spec section 7), including any production restore approval.

## Outcome

- From `/admin/backup`, an administrator can pick a server-configured instance, create a backup, and download a ZIP. The ZIP contains the agreed Database, GoTrue/Auth and Storage data plus a manifest, checksums and restore instructions/tool (US-01, US-02, BR-03).
- An administrator can upload that ZIP for a chosen target and get a preflight verdict. Neither step changes target data (US-03, BR-05, BR-06). After an explicit confirmation naming the target, the restore replaces the in-scope data. It ends either verified-successful, rolled back, or visibly `recovery-required`, never partly successful (US-04, BR-04, BR-07).
- Every operation is administrator-only on the server side and audited without secrets (US-05, BR-01, BR-02, BR-09). Every job shows a state and reference id an operator can act on (US-06).
- The feature runs in the environment the owner names (OQ-1) without hand-editing undocumented env keys.

## Signals of success

1. **US-01 / BR-01 / BR-02:** As admin, `GET /backup/instances` lists only server-configured instances with labels. As non-admin, every `/backup/**` route returns 401/403 with no instance data. A request carrying a connection string, endpoint or key in the body is rejected (API test).
2. **US-02 happy path:** Create a backup of a seeded representative instance (DB rows + auth users + storage objects). The job reaches `succeeded`, and `GET /backup/jobs/{id}/download` returns 200 with a ZIP. The ZIP contains a manifest, a checksum per component and restore instructions/tool, and every checksum matches its bytes (automated test).
3. **US-02 / BR-03 failure path:** Kill or block one required component (e.g. Storage unreachable). The job ends `failed`, and download returns a denial, not a ZIP (automated test).
4. **US-03 rejection:** Each of these is rejected at preflight with a safe reason code: a corrupted ZIP, missing manifest, wrong checksum, unsupported format version, path traversal / absolute path / symlink entry, or an over-limit size or entry count. A row-count and object-count snapshot of the target is unchanged afterwards (automated test).
5. **US-03 / US-04 confirmation:** A preflight that passes shows source, target name/environment, component scope and replacement impact. Without explicit confirmation no restore job is created, and the target snapshot is unchanged.
6. **US-04 round trip:** Back up instance A, change A, restore the ZIP into A. DB rows, the agreed auth user fields and storage object bytes/metadata match the backup. Post-restore checks are recorded and the job is `succeeded`.
7. **US-04 / BR-07 failure:** Inject a failure mid-restore. The job ends rolled back with the target matching its pre-restore snapshot, or ends `recovery-required`. It is never `succeeded`.
8. **BR-08:** A second restore on the same target while one is active is rejected. A repeated submit with the same idempotency key returns the same job.
9. **US-05 / BR-09 audit:** Each backup and restore writes an audit row with actor, source/target, job/package, time and outcome. A secret-canary scan of audit rows, logs, API responses and the web bundle finds no credentials, tokens, passwords or object/DB content.
10. **US-06:** A failed job shows the failed component/step and its rollback or intervention state in the UI (component test, plus a browser check once E2E-ENV-01 is resolved).
11. **Runs where intended:** In the environment chosen under OQ-1, `GET /backup/status` reports enabled with `disabled_reason: null` using the documented configuration.

## Out of scope

- **Not in this intent:** solution design (that is the Design stage); production restore enablement before the spec section 7 release conditions are met; backing up project settings, secrets, login-provider config, edge functions or deployment config (spec 2.2); scheduled backups; cross-store point-in-time claims unless proven (spec section 6); RPO/RTO guarantees; merging partial data on restore (BR-04).
- **Already confirmed for U2 (2026-11-29, recorded in the `ba9499a` gate recommendation; still needs re-confirming because this intent adds restore):** pinned self-hosted Supabase (`supabase/postgres:15.14.1.132`, `gotrue:v2.179.0`, `storage-api:v1.60.2`); PostgreSQL + Auth + Storage all required; application-owned DB data only; write quiescence during capture; private local ZIP; envelope encryption; 30-day package expiry; 365-day metadata-only audit retention; password hashes, MFA and session secrets excluded.

Open questions. **[blocks]** = must be answered before Design. **[default]** = can proceed on the stated default.

- **OQ-0 [default]:** Which "doesn't work" symptom did the requester see? Default: treat all the gaps listed under Problem as in scope.
- **OQ-1 [blocks]:** Where must it work? Localhost only (current U1 rule), or the docker-swarm deployment where `HOST=0.0.0.0` forces it off? (Spec 8.1, U1 scope.)
- **OQ-2 [blocks] (spec 8.3, Q-04/Q-15):** Auth restore method. If password hashes are excluded, restored users cannot log in with their old passwords. Is that acceptable, and is there a supported GoTrue export/import for the pinned version?
- **OQ-3 [blocks] (spec 8.4, Q-10):** Consistency. Write quiescence across PG/GoTrue/Storage is unproven (WU-01 blocked at PostgreSQL startup). If it proves infeasible, which fallback consistency level is acceptable?
- **OQ-4 [blocks] (spec 8.5):** Can the restore target differ from the source? Does it need ID/URL/bucket mapping?
- **OQ-5 [blocks for real data] (Q-11):** Encryption KMS/provider and key lifecycle. Default for a synthetic/local first slice: no real bytes persisted.
- **OQ-6 [default] (spec 8.6, Q-18):** ZIP size and entry limits. Default: measure a representative dataset first, then set the limits.
- **OQ-7 [default] (spec 8.7, Q-07):** Who may restore to production, and is second-person approval needed? Default: production restore stays disabled in this intent.
- **OQ-8 [default] (spec 8.8, Q-06):** RPO/RTO and drill frequency. Default: no RPO/RTO claim.
- **OQ-9 [default] (E2E-ENV-01, Q-12, RK-09):** How to test the browser flow cross-origin, and whether CI runs Docker/`--ignored` tests (212 `#[ignore]` markers in `domain_backup`). Default: Design picks an approach. Until then, no "CI green" claim.
- **OQ-10 [default] (RK-08, RK-16):** No CLI rollback exists for the backup migrations, and U1 must not be merged to `main`. Default: the deploy policy is decided at the Deploy stage.
