# Spec: Plan implementing the backup-restore feature (docs/features/backup-restore.md); existing partial U1 implementation is not working

## Requirements

Sources: intent.md (Problem P1-P7 in the order listed, Outcome O1-O4), `docs/features/backup-restore.md` (US-01..US-06, BR-01..BR-09, sections 6, 7, 10), and the settled decisions D1-D5 from 2026-12-02.

| ID | Requirement | Traces to |
| --- | --- | --- |
| R1 | Backup can be enabled on localhost and in the docker-swarm deployment from documented keys and Docker secrets. The `NON_LOOPBACK_BIND` self-disable and the loopback-only `Host` check are replaced by three checks: administrator JWT (kept), a `Host` allowlist, and TLS. A non-loopback bind requires `X-Forwarded-Proto: https` set by the trusted proxy. `GET /backup/status` reports `enabled` with `disabled_reason: null`. | P5, O4, D1, signal 11 |
| R2 | Instances come only from a server-side allowlist file (a Docker secret). The file holds id, label, environment, DB URL, Storage URL, service-role key and app schemas. The browser sends only an instance id. A request body carrying any other connection field is rejected. | US-01, BR-01, BR-02, D1, D4 |
| R3 | A real backup captures Database + Auth from one serializable snapshot. The Storage object list comes from that same snapshot. Blob bytes are fetched per listed object and checked by size and SHA-256. Objects that change or disappear during capture are flagged in the manifest. Writes are not paused. The manifest states `consistency: "db-auth-snapshot; storage-listed-at-snapshot; not point-in-time"`. If any required component fails, the job fails. | P1, US-02, BR-03, D3, spec 6 |
| R4 | The package is one ZIP. It holds a plaintext `manifest.json`, a `manifest.tag`, one AES-256-GCM encrypted file per component, and `RESTORE.md`. Each package gets a fresh 256-bit data key, wrapped by the master key from Docker secret `backup_encryption_key`. The manifest carries only the key id and the wrapped key. The ZIP never holds keys, secrets or connection data. | US-02, BR-09, US-05 AC4, D5 |
| R5 | The job state machine and the DB guards allow `succeeded` and `recovery-required` for the new operations `backup` and `restore`. Legacy `backup_db_slice` rows keep their U1 guard. Each job records the current or failed `step`, which is shown to operators. | P2, US-06, BR-07 |
| R6 | `GET /backup/jobs/{id}/download` streams the ZIP only for a `succeeded` backup job whose package has not expired and whose stored SHA-256 still matches the file. Every other case is a denial and returns no bytes. | P3, US-02 AC5/AC6 |
| R7 | `POST /backup/packages` accepts a ZIP into private staging for a chosen target, with byte, time and entry limits. Structural ZIP safety runs before anything else. The upload never touches target data. | P4, US-03 AC1/AC3, BR-05, BR-06, spec 6 |
| R8 | `POST /backup/preflight` runs a read-only check: manifest tag, every component checksum and decryption, format version, and compatibility. Compatibility means the PG major version, the app migration heads, `auth.schema_migrations` and `storage.migrations` all match the target. There is no ID, URL or bucket remapping. The passing verdict shows source, target, environment, component scope, replacement impact (current vs incoming counts) and warnings. | US-03 AC2/AC4, US-04 AC1, BR-05, D4 |
| R9 | `POST /backup/restore` needs a passed preflight and a typed confirmation equal to the target id. The restore worker first takes a recovery point of the target, using the backup pipeline. It then applies the DB + Auth data in one transaction, applies Storage, and runs post-restore checks. If any step fails, it rolls back from the recovery point. If the rollback also fails, or the process crashes after the target was touched, the job ends `recovery-required`. A partial success is never reported. | P4, US-04, BR-04, BR-06, BR-07 |
| R10 | Each instance has at most one active job, backup or restore, enforced by the existing unique index. A repeated submit with the same `Idempotency-Key` returns the same job, for both create and restore. | BR-08 |
| R11 | All `/backup/**` routes are administrator-only on the server. Job and package access checks the resource on every read. Every backup, upload, preflight, restore, download and rollback writes an audit row first: actor, source, target, job, package, time, outcome and reason code. Credentials, tokens, passwords and data content never appear in audit rows, logs, responses, metrics or the web bundle. | US-05, BR-01, BR-02, BR-09, spec 10.1 |
| R12 | The admin UI at `/admin/backup` gains a download button on succeeded backup jobs. It gains a restore panel (target, upload, preflight verdict, typed confirmation, start). For failed and `recovery-required` jobs it shows the step, the reason and the rollback state. The synthetic preview UI and its copy are removed. | O1-O3, US-02, US-03, US-04, US-06, P3 |
| R13 | Created packages and recovery points expire after 30 days. Uploaded packages expire after 24 hours. Expired files are removed by the existing allocation cleaner, and their job rows stay. | BR-09, intent Out-of-scope (30-day expiry) |
| R14 | Restore into an instance with `environment: production` stays disabled in code: its capability is `restore: false` and the API answers `PRODUCTION_RESTORE_DISABLED`. Lifting this needs a separate change after the restore drill and spec section 7 pass. | D1, OQ-7, spec 7 |
| R15 | Scaffolding that no longer has a purpose is deleted: quiescence ports, harness and proof script (D3 drops the write pause), synthetic previews, the S3 CLI skeleton and `RealCaptureConfig`. The CLI keeps one offline command, `backup decrypt`, for disaster recovery and the drill. | P1, P6, D3 |
| R16 | Verification can run on localhost without a browser framework. The pieces are Rust unit tests, Docker-backed `#[ignore]` integration tests against the local Supabase stack, a Postman CLI round-trip, vitest component tests and a manual browser smoke. CI-green is not claimed for the ignored tests. | P7, OQ-9 |

Defaults assumed for the non-blocking open questions and for gaps the decisions leave open:

- **OQ-0:** every gap under Problem is in scope. Three likely root causes were found in the config and not run. (a) `HOST=0.0.0.0` in `deployments/docker-swarm/apps/.env.example:39` forces `NON_LOOPBACK_BIND`. (b) When the request comes through Traefik, the `Host` header is `localhost` or `cms-api…` with no `:8989`, so `host_allowed` in `domain/policy.rs` returns `HOST_NOT_ALLOWED`. (c) The Traefik `api-cors` middleware (`deployments/docker-swarm/traefik/dynamic/my-cms.yml:119-124`) does not allow the `Idempotency-Key` header that `createBackupJob` sends (`apps/web/src/domains/backup.ts:193`), so the browser preflight for job creation fails. R1 fixes all three.
- **OQ-6 (limits):** the package, component and recovery-point limit is 256 MiB. This reuses the existing DB ceiling `backup_allocations_bytes_check` (`bytes_reserved <= 268435456`). Entries per ZIP are capped at `BACKUP_MAX_STORAGE_OBJECTS` + 8, default 10,000 objects, the same value as `MAX_INVENTORY_ENTRIES`. Both limits get re-measured on a representative dataset before they are raised.
- **OQ-7:** production restore is disabled (R14). **OQ-8:** there is no RPO/RTO claim. **OQ-9:** see R16. **OQ-10:** the deploy and merge policy for the migrations is decided at the Deploy stage.
- **Auth scope:** `auth.users` (including `encrypted_password`, per D2) and `auth.identities` are backed up and restored. MFA factors and session or refresh tokens are not backed up, keeping that part of the 2026-11-29 decision. On restore they are truncated on the target, so every user must sign in again and re-enrol MFA. The preflight shows this as a warning.
- **Storage metadata compared after restore:** bucket id and config (public, size limit, MIME types), object name, content type, size and SHA-256. Owner and timestamps may differ, because the Storage API writes them on upload.
- **Audit retention** is unchanged: all rows are kept and append-only. The 365-day policy is not implemented here.
- **Key rotation:** there is one active master key in v1. A package whose `key_id` is unknown is rejected at preflight (`UNKNOWN_KEY_ID`).

## Design

### Shape

All feature logic stays in `apps/api/domain_backup`, following the modular-monolith rules (`docs/architecture/software-architecture.md`). The gateway changes only its composition and ingress layers. The pieces reused unchanged are: job persistence and CAS transitions (`ports/job_store.rs`, `infra/db_job_store.rs`), idempotency digests (`domain/idempotency.rs`), the one-active-per-instance index, the allocation ledger with its reconciler, cleaner and sweeper (`lifecycle/*`, `infra/db_allocation_store.rs`), the namespace lock and epoch, the audit sink (`infra/db_audit_sink.rs`), the safe error projection (`domain/response.rs`), the worker and scheduler drivers (`gateway/src/main.rs:514`), and the admin UI shell (`apps/web/src/app/admin/backup`).

### Configuration (`domain/config.rs`, `domain/instance.rs`)

- `BackupConfig::load(lookup, bind_host)` changes in four ways.
  - Remove the `NonLoopbackBind` branch and `DisabledReason::NonLoopbackBind`.
  - Add `transport: Transport`. `Loopback` (bind is 127.0.0.0/8 or ::1) keeps the current loopback `Host` list. `Proxied` (any other bind) requires a non-empty `BACKUP_ALLOWED_HOSTS` and the proxy's TLS marker; otherwise the config is `INVALID_CONFIG`.
  - Replace `BACKUP_INSTANCE_ID` and `BACKUP_INSTANCE_LABEL` with `BACKUP_INSTANCES_FILE`. Its default is `/run/secrets/backup_instances`; the file must be mode 0600 or 0400 on Unix and contain JSON (schema below).
  - Add `BACKUP_ENCRYPTION_KEY_FILE` (default `/run/secrets/backup_encryption_key`, base64 of 32 bytes) and `BACKUP_ENCRYPTION_KEY_ID`. Add `BACKUP_MAX_STORAGE_OBJECTS` and `BACKUP_UPLOAD_TIMEOUT_SECS`.
  - Any missing or invalid value gives `INVALID_CONFIG`, so the feature fails closed.
- `BACKUP_ALLOC_MAX_BYTES` and `BACKUP_TOTAL_MAX_BYTES` become settable within a finite range: `BACKUP_ALLOC_MAX_BYTES` from 1 MiB up to the 256 MiB DB ceiling, and `BACKUP_TOTAL_MAX_BYTES` at least as large as the allocation limit. Today only the exact default is accepted. With 30-day retention, the fixed 1 GiB total would be used up after four packages.
- Delete `RealCaptureConfig`, `RealCaptureConfigState` and `RealCaptureDisabledReason`. Nothing references them (verified by grep). `BACKUP_ENABLED` is the only switch.
- Instance file entry: `{ "id", "label", "environment": "local|staging|production", "db_url", "storage_url", "service_role_key", "app_schemas": ["public"] }`. A non-`local` environment requires `sslmode=require` or `verify-full` in `db_url` and an `https` `storage_url`. The secrets live only in a new non-`Serialize` struct `InstanceSecrets`, and `Debug` is redacted.
- `InstanceRegistry` holds a `Vec<BackupInstance>`. `operations` becomes `["backup", "restore"]`, `environment` comes from the file, and `capabilities` is all true except `restore`, which is false when `environment == "production"` (R14).

### Authorization (`domain/policy.rs`, `handlers/http.rs`)

- `authorize_operation(actor, headers, require_origin, transport, allowed_hosts, allowed_origins)` runs these checks in order: role check (kept), then the `Host` check (loopback list for `Loopback`, or `BACKUP_ALLOWED_HOSTS` for `Proxied`), then for `Proxied` only `X-Forwarded-Proto == "https"` (new reason `TLS_REQUIRED`), then the `Origin` check (kept).
- `BackupPolicy::authorize_resource` keeps working by instance id, now against many instances. Package reads also check that `package.instance_id` is in the registry. A job or package that is unknown, malformed or foreign gives the same 404.

### Data changes: new migration `src/migrations/m20261202_000003_backup_restore.rs` (registered in `migrations/mod.rs`, table `seaql_migrations_backup`)

- `backup_jobs`:
  - Replace the operation check with `operation IN ('backup_db_slice','backup','restore')`.
  - Keep `backup_jobs_u1_status_guard`; it only constrains `backup_db_slice`.
  - Replace the synthetic check with `synthetic = (operation = 'backup_db_slice')`.
  - Replace the terminal check with `(status IN ('incomplete','failed','succeeded','recovery-required')) = (finished_at IS NOT NULL)`.
  - Add `package_id uuid NULL REFERENCES backup_packages(id)`. A backup job points to its output; a restore job points to its input.
  - Add `step text NULL`, one of `capture | package | recovery_point | db_apply | storage_apply | verify | rollback`.
- Replace `backup_jobs_terminal_immutable_fn()`. Allowed transitions become: `queued → running|failed`, then `running → failed|incomplete` (incomplete only for `backup_db_slice`), then `running → succeeded|recovery-required` (only for `backup` and `restore`). All four terminal states are immutable, except that `step` and `updated_at` may change while the job is `running`.
- New table `backup_packages`: `id uuid PK`, `kind text CHECK IN ('created','uploaded','recovery_point')`, `instance_id text` (source for created, target for uploaded and recovery_point), `actor_sub text`, `job_id uuid NULL REFERENCES backup_jobs(id)`, `allocation_id uuid NOT NULL REFERENCES backup_allocations(id)`, `sha256 char(64)`, `bytes bigint`, `manifest jsonb` (the plaintext manifest, which holds no secrets), `preflight_status text CHECK IN ('pending','passed','rejected') NULL`, `preflight_target text NULL`, `preflight_reason text NULL`, `preflight_report jsonb NULL`, `created_at`, `expires_at timestamptz NOT NULL`. Indexes on `(instance_id, created_at DESC)` and `expires_at`.
- `backup_audit`: `ADD COLUMN source_instance_id text NULL, ADD COLUMN package_id uuid NULL`. The append-only trigger blocks row UPDATE, DELETE and TRUNCATE but not `ALTER TABLE`.
- The `down()` method keeps `refuse_unsafe_down`. There is no CLI rollback (RK-08, OQ-10).

### Domain and ports

- `domain/status.rs`: add `JobKind::Backup` and `JobKind::Restore`. `guard` refuses `Succeeded` and `RecoveryRequired` only for `BackupDbSlice`. Delete `BackupFull`, which nothing writes.
- `domain/state_machine.rs`: `is_allowed(kind, from, to)` mirrors the trigger. `Incomplete` is reachable only by `BackupDbSlice`.
- `ports/job_store.rs`:
  - `ReasonCode` gains `PreflightRequired`, `RollbackFailed`, `RestoreFailed`, `RolledBack`, `VerifyFailed`, `InterruptedAfterTargetChange`, `PackageExpired` and `ChecksumMismatch`.
  - `ComponentOutcome` gains `Captured`, `Flagged`, `Restored` and `Failed`.
  - `NewJob` gains `operation` and `package_id`. `JobRow` gains `step` and `package_id`. Add `set_step(id, expect_version, step)`.
- `ports/audit.rs`: `AuditEventKind` gains `JobSucceeded`, `JobRecoveryRequired`, `PackageUploaded`, `PreflightPassed`, `PreflightRejected`, `RestoreConfirmed`, `RecoveryPointCreated`, `RollbackApplied`, `RollbackFailed` and `DownloadGranted`. `CapabilityDenied` and `DownloadDenied` stay for refusals.
- `ports/fixture_storage.rs`: add `create_file(key) -> std::fs::File` (0600, `O_EXCL`) and `open_file(key) -> std::fs::File`. Keep `write`, `delete` and `inventory`. The `FixtureStorage` name stays to keep the diff small, and renaming it is optional.
- `ports/allocation_store.rs`: `mark_written(id, ver, actual_bytes)` shrinks `bytes_reserved` to the real size.
- `ports/capture.rs`: `CaptureOutcome` gains `package: PackageSummary { sha256, bytes, manifest }`. The real adapter replaces `FixtureCaptureAdapter` in `service.rs::build_worker`.
- New `ports/restore.rs`: trait `RestoreAdapter { async fn target_counts(&self, target) -> Counts; async fn apply(&self, package_file, target, progress) -> Result<(), RestoreError>; async fn verify(&self, package_file, target) -> Result<(), RestoreError> }`. It is a port because the worker tests inject faults through it, the same way the existing `ScriptedAdapter` works.

### New module `src/package/`, pure plus std I/O. New dependencies: `zip` (default features off, Stored entries only) and `ring = "0.17"` (already in `Cargo.lock` via rustls, providing `aead::AES_256_GCM`)

- `package/crypto.rs`:
  - `MasterKey` loads from the secret file. `DataKey::generate()`. `wrap` and `unwrap` use AES-256-GCM with AAD `package_id|key_id`.
  - `seal(entry_name, plaintext)` and `open(...)` use a random 96-bit nonce, store `nonce || ciphertext || tag`, and use AAD `package_id|entry_name|plain_sha256`.
  - `manifest.tag` is a GCM tag over an empty plaintext with the canonical manifest bytes as AAD.
  - Each component is sealed in one shot, which keeps it in memory up to the 256 MiB limit. Mark with `ponytail:` and move to chunked STREAM framing when a component outgrows memory.
- `package/manifest.rs`: `Manifest { format_version: 1, package_id, created_at, source {instance_id, label, environment}, versions {pg_major, pg_server_version, app_migrations: {table: last_version}, auth_schema_version, storage_migration}, consistency, encryption {alg, key_id, wrapped_key}, components [{name, entry, bytes, plain_sha256, cipher_sha256}], counts {tables: {name: rows}, auth_users, storage_buckets, storage_objects}, flagged_objects [{bucket, name, reason}] }`.
- `package/zip_safety.rs`: `inspect(file, limits) -> Result<Inventory, Reject>`. It rejects any of these: a non-Stored method (which removes zip-bomb risk), an absolute path, `..`, a backslash, a NUL, a symlink or special file mode, a duplicate or case-colliding name, a name not declared by the manifest (except `manifest.json`, `manifest.tag` and `RESTORE.md`), more entries than allowed, an entry or total size over the limit, an encrypted ZIP flag, or a missing manifest. Reason codes are `ZIP_CORRUPT`, `MANIFEST_MISSING`, `UNSAFE_PATH`, `LIMIT_EXCEEDED`, `UNSUPPORTED_FORMAT`, `CHECKSUM_MISMATCH`, `UNKNOWN_KEY_ID` and `INCOMPATIBLE_TARGET`.
- ZIP layout: `manifest.json`, `manifest.tag`, `RESTORE.md`, `database.dump.enc`, `auth.dump.enc`, `storage/buckets.json.enc`, `storage/objects.jsonl.enc`, and `storage/blobs/<index>.enc`. Blobs are named by index, never by object key, so object names cannot create path issues.
- `RESTORE.md` is fixed text compiled into the binary. It says to restore only through `/admin/backup` or `my-cms-api backup decrypt`, names the format version, warns that the master key is needed, and contains no secrets.

### New module `src/infra/supabase/`, the real adapters. System tools are pinned `pg_dump`, `pg_restore` and `psql` at major version 15, matching `supabase/postgres:15.14.1.132`

- `pg_capture.rs`, `PgStorageCaptureAdapter`, implements `CaptureAdapter`:
  1. Open a sqlx connection to the instance `db_url` and run `BEGIN ISOLATION LEVEL SERIALIZABLE, READ ONLY, DEFERRABLE` then `SELECT pg_export_snapshot()`.
  2. In that same transaction, read versions, per-table row counts for the in-scope tables, `storage.buckets`, and `storage.objects (bucket_id, name, metadata->>'size', metadata->>'mimetype', metadata->>'eTag')`.
  3. Run `pg_dump -Fc --snapshot=<id> --data-only` for the app schemas, excluding `backup_*` and `seaql_migrations*`. Run `pg_dump -Fc --snapshot=<id> --data-only -t auth.users -t auth.identities`.
  4. Commit after both dumps exit 0.
  5. For each listed object, `GET {storage_url}/object/authenticated/{bucket}/{name}` with the service-role key, streamed through SHA-256. A 404 or a size or eTag mismatch adds the object to `flagged_objects`, and the bytes are not included. Any other error fails the job (`STORAGE_UNAVAILABLE`).
  6. Seal each component and write ZIP entries into the allocation file. Then re-read the finished file to compute the package SHA-256 and verify every entry's cipher SHA-256. This is the "verified" in BR-03.
  7. Passwords go to child processes through the `PGPASSWORD` env, never through argv. Children use `kill_on_drop(true)`. Stderr is mapped to a reason code and never logged raw.
- `pg_restore.rs`, `SupabaseRestoreAdapter`, implements `RestoreAdapter`:
  - `apply` runs four steps:
    1. Decrypt the components into a 0700 temp dir under the staging root. It is registered in the ledger and deleted afterwards.
    2. Run `pg_restore --list`. If any TOC entry is not `TABLE DATA` or `SEQUENCE SET` in an allowlisted schema or table, reject (BR-06).
    3. Run one `psql -v ON_ERROR_STOP=1 --single-transaction` session. It runs `SET LOCAL session_replication_role = replica`, then `TRUNCATE` on the in-scope app tables plus `auth.users`, `auth.identities`, `auth.sessions`, `auth.refresh_tokens`, `auth.mfa_factors`, `auth.mfa_challenges`, `auth.mfa_amr_claims`, `auth.one_time_tokens` and `auth.flow_state` (no CASCADE, so an unexpected FK aborts), then the `pg_restore -f - --use-list=<filtered> --data-only` output of both dumps, then an in-transaction row-count check against `manifest.counts`, then `COMMIT`.
    4. Apply Storage through the Storage API: create or update buckets, upsert every object with its content type, delete target objects not in the package, then delete buckets not in the package once they are empty.
  - `verify` re-lists and re-downloads target objects, compares name, size and SHA-256, and re-counts the DB tables.
  - The restore connects with the instance `db_url`. That role must be able to TRUNCATE the auth tables and set `session_replication_role`, which needs superuser-equivalent rights such as `supabase_admin`. **Critical**, see Risks.

### Lifecycle (`lifecycle/worker.rs`, `lifecycle/reconciler.rs`)

- `Worker::execute` dispatches on `operation`.
  - `backup`:
    1. Register an allocation (reserving the alloc maximum) with a 30-day expiry.
    2. Run `set_step(capture)` and capture.
    3. `mark_written(actual_bytes)`.
    4. Insert `backup_packages(kind=created)`.
    5. Transition `running → succeeded` with components. Flagged objects are listed as `Flagged` and give a warning, not a failure (D3). A required component failure gives `failed`, and the allocation is released (existing `fail_with_allocation`).
  - `restore` (input package already `preflight_status = passed` for this target, re-checked at claim):
    1. `step=recovery_point`: capture the target into a `recovery_point` package through the same adapter. On failure the job ends `failed` and the target is untouched.
    2. `step=db_apply`, then `step=storage_apply`, then `step=verify`.
    3. On success, transition to `succeeded`.
    4. On failure in step 2: set `step=rollback` and run `apply` and `verify` with the recovery point. A separate rollback budget of `BACKUP_JOB_DEADLINE_SECS` starts here, so rollback is not limited by the expired job deadline. Rollback OK gives `failed` with `ROLLED_BACK` and audit `rollback.applied`. Rollback failure gives `recovery-required` with `ROLLBACK_FAILED` and the recovery-point package id in the job components.
- Reconciler, on restart, for an old-epoch `running` job: a `backup` job, or a `restore` job whose `step` is null or `recovery_point`, is fenced to `failed` (`INTERRUPTED_RESTART`, as today). A `restore` job at any later step goes to `recovery-required` (`INTERRUPTED_AFTER_TARGET_CHANGE`).
- Packages are tied to allocations, so the existing cleaner deletes expired package files. A sweeper step marks `backup_packages` rows past `expires_at` as unusable; download and restore check `expires_at`.

### HTTP (`handlers/`)

| Route | Change |
| --- | --- |
| `GET /backup/status` | Reasons `NOT_CONFIGURED` and `INVALID_CONFIG` stay; `NON_LOOPBACK_BIND` is removed. |
| `GET /backup/instances` | Lists every allowlisted instance with its capabilities. No secrets, no URLs. |
| `POST /backup/jobs` | Body `{instance_id}` (existing `create_job` handler). Operation becomes `backup`; `synthetic` is false. Unknown fields are rejected (BR-02). |
| `GET /backup/jobs`, `GET /backup/jobs/{id}` | Existing. The response adds `operation`, `step`, `package_id`, `warnings` (flagged count) and drops the synthetic copy. |
| `GET /backup/jobs/{id}/download` | Replaces `handlers/download_denied/` with `handlers/download/`. It checks for a succeeded backup job, an unexpired package, and a file SHA-256 equal to the stored value, then streams with `tokio_util::io::ReaderStream` (`tokio-util` is in `Cargo.lock`; add the tokio `fs` feature). The file is sent as `Content-Disposition: attachment; filename="backup-<instance>-<job>.zip"`. It writes audit `download.granted`, otherwise it denies with `DOWNLOAD_DENIED` / `PACKAGE_EXPIRED` / `CHECKSUM_MISMATCH`. |
| `POST /backup/packages?target=<id>` | Replaces `disabled_capability::upload`. The body is `application/zip`, streamed to a new allocation (24 h expiry) with a `BACKUP_ALLOC_MAX_BYTES` cap and a `BACKUP_UPLOAD_TIMEOUT_SECS` deadline. It runs `zip_safety::inspect` and inserts `backup_packages(kind=uploaded, preflight_status=pending)`. It returns `201 {package_id}`, or 422 with a reason, in which case the file is released. |
| `POST /backup/preflight` | Body `{package_id, target_instance_id}`. It runs synchronously and read-only: unwrap the key, verify the manifest tag, decrypt and verify every component (decrypted output is discarded), check compatibility against the target with SQL reads only, and read the target's current counts. It stores the verdict on the package and returns the verdict, impact and warnings. |
| `POST /backup/restore` | Body `{package_id, target_instance_id, confirm_target}` with `Idempotency-Key`. It requires `preflight_status=passed` for that target, an unexpired package, `confirm_target == target_instance_id`, the restore capability (R14), and an idle instance. It writes audit `restore.confirmed` and accepts the job (202) through the existing accept transaction. |
| `POST /backup/previews/*` | Deleted, together with `handlers/preview/`. |

The gateway's backup request-timeout layer (`compose_routers_with_limits`) skips `POST /backup/packages`, because that handler enforces its own deadline. Everything else stays as it is.

### CLI (`apps/api/gateway/src/backup_cli.rs`)

Replace the S3 skeleton with `my-cms-api backup decrypt <zip> <out-dir>`. It reads the master key from `BACKUP_ENCRYPTION_KEY_FILE`, runs the same `zip_safety` and `crypto` checks, and writes plaintext components plus the manifest to an output directory with 0700 permissions. It never contacts a database. Any other subcommand prints usage and exits non-zero.

### Web (`apps/web/src`)

- `domains/backup.ts`:
  - Remove the preview schemas and functions, `BACKUP_FIXTURE_IDS` and `NON_LOOPBACK_BIND`.
  - Job schema: add `operation`, `step`, `package_id`, `warnings`.
  - Add `uploadBackupPackage(token, targetId, file)`, `runBackupPreflight(token, packageId, targetId)`, `startBackupRestore(token, body, idempotencyKey)` and `downloadBackupPackage(token, jobId)`. The download is a fetch with a bearer token, turned into a Blob and saved through an object URL. Mark with `ponytail:` that the whole file is held in browser memory up to 256 MiB, and move to a short-lived download token if packages grow.
- `app/admin/backup/components/job-detail.tsx`: add a download button for `operation=backup && status=succeeded`. Show the step and reason for `failed`, and an explicit "Recovery required: target may be inconsistent; recovery point <id>" block for `recovery-required`. Remove the synthetic copy.
- New `components/restore-panel.tsx` (plus a test). It uses `InstanceSelector` for the target, a file input, an upload, a preflight verdict panel (source, target, environment, components, current vs incoming counts, warnings), a text field for typing the target id, and a start button that stays disabled until the text matches. The new job is shown through the existing `useBackupJobs`.
- `page.tsx`: replace `SyntheticPreviewPanel` with `RestorePanel`. Delete `synthetic-preview-panel.tsx` and its test. `backup-status-banner.tsx` drops the `NON_LOOPBACK_BIND` copy.

### Deployment (`deployments/docker-swarm/`, `apps/api/Dockerfile`)

- `apps/api/Dockerfile` (runtime stage) and `deployments/docker-swarm/apps/Dockerfile.fast` install `postgresql-client-15` from PGDG.
- `apps/docker-compose.yaml`, service `my-cms-api`:
  - Add the `BACKUP_*` env.
  - Add Docker secrets `backup_encryption_key` and `backup_instances`.
  - Add a named volume `backup_staging` mounted at `BACKUP_STORAGE_ROOT` (0700).
  - Run one replica: staging is node-local and the namespace lock is a file lock.
  - Bind the published port to loopback (`127.0.0.1:8989:8989`), or remove it, so `X-Forwarded-Proto` can only come from Traefik.
  - Update `apps/.env.example`.
- `traefik/dynamic/my-cms.yml`:
  - `api-cors`: add `Idempotency-Key` to the allowed headers and `accessControlExposeHeaders: [Content-Disposition]`.
  - Add router `api-backup` with rule `Host(api) && PathPrefix(/backup)` and middlewares `api-cors` and `security-headers`. It has no `api-buff`, so the 50 MB buffer does not cap uploads and the API enforces the limit.
  - Trust Cloudflare's IP ranges in `TRAEFIK_ENTRYPOINTS_WEB_FORWARDEDHEADERS_TRUSTEDIPS` so that `X-Forwarded-Proto: https` reaches the API.
- Documentation the builder updates: the `README.md` backup configuration table, `docs/features/backup-restore.md` section 14, the domain table and backup paragraph in `docs/architecture/software-architecture.md`, and a restore-drill runbook covering staging and the offline copy of the master key.

### Deletions (R15)

`ports/quiescence.rs`, `ports/quiescence_tests.rs`, `lifecycle/quiescence.rs`, `tests/quiescence_harness.rs`, `tests/pinned_compose_proof.sh`, `handlers/preview/`, `handlers/disabled_capability/` (move its `test_support` helpers wherever other tests still import them), `handlers/download_denied/`, and `RealCaptureConfig*`. `lifecycle/fixture_capture.rs` and `domain/fixtures.rs` move behind `#[cfg(test)]` if worker tests still use them; otherwise delete them.

### Test approach (R16)

- **Unit (CI):** state machine and trigger parity, crypto tamper cases, every `zip_safety` reject, manifest compatibility, config (allowlist, TLS rules, production restore off), policy (Host and proto), and worker fault injection through `ScriptedAdapter` and a scripted `RestoreAdapter`.
- **Docker integration (`#[ignore]`, run with `cargo test -p domain_backup -- --ignored`):** against the local `deployments/docker-swarm/supabase` stack. The tests are: round trip, mid-restore failure leading to rollback, rollback failure leading to `recovery-required`, a Storage outage during backup, and a target snapshot that stays unchanged after a rejected preflight.
- **Postman CLI:** a collection in `docs/postman_collection/` for the HTTP round trip on localhost.
- **vitest:** the UI components. A manual browser smoke runs on `http://localhost` through Traefik.

## Diagrams

Use case:

```mermaid
flowchart LR
    Admin(["System administrator"])
    Operator(["Operator"])
    Owner(["Owner"])
    UC1["Pick allowlisted instance"]
    UC2["Create backup"]
    UC3["Download verified ZIP"]
    UC4["Upload ZIP for target"]
    UC5["Run preflight"]
    UC6["Confirm restore by typing target id"]
    UC7["Follow job state and step"]
    UC8["Handle failed or recovery-required job"]
    UC9["Run restore drill on staging"]
    UC10["Keep offline master key copy"]
    Admin --> UC1
    Admin --> UC2
    Admin --> UC3
    Admin --> UC4
    Admin --> UC5
    Admin --> UC6
    Operator --> UC7
    Operator --> UC8
    Owner --> UC9
    Owner --> UC10
    UC2 -.includes.-> UC1
    UC6 -.requires.-> UC5
    UC5 -.requires.-> UC4
```

Components (same names as Design):

```mermaid
flowchart TB
    Web["apps/web admin/backup\nRestorePanel, JobDetail"] -->|"HTTPS via Traefik api-backup"| GW["gateway\ncompose_routers_with_limits"]
    GW --> HTTP["domain_backup handlers\ncreate_job, download, packages, preflight, restore"]
    HTTP --> Store["DbJobStore + DbAuditSink\nbackup_jobs, backup_packages, backup_audit"]
    HTTP --> Pkg["package\ncrypto, manifest, zip_safety"]
    Worker["lifecycle Worker"] --> Cap["PgStorageCaptureAdapter"]
    Worker --> Res["SupabaseRestoreAdapter"]
    Worker --> Store
    Cap --> Pkg
    Res --> Pkg
    Cap --> Staging["FsFixtureStorage\nallocation files"]
    Res --> Staging
    HTTP --> Staging
    Cap -->|"pg_dump snapshot"| PG[("Instance PostgreSQL")]
    Res -->|"psql single transaction"| PG
    Cap -->|"Storage API GET"| ST["Instance Storage API"]
    Res -->|"Storage API PUT/DELETE"| ST
    Secrets["Docker secrets\nbackup_instances, backup_encryption_key"] --> HTTP
    Secrets --> Worker
```

Backup flow:

```mermaid
sequenceDiagram
    actor Admin
    participant UI as RestorePanel/JobCreatePanel
    participant API as create_job handler
    participant DB as DbJobStore
    participant W as Worker
    participant C as PgStorageCaptureAdapter
    participant PG as Instance PostgreSQL
    participant ST as Instance Storage API
    participant FS as FsFixtureStorage
    Admin->>UI: pick instance, create backup
    UI->>API: POST /backup/jobs {instance_id} + Idempotency-Key
    API->>DB: accept(job backup queued) + audit job.accepted
    API-->>UI: 202 job id
    W->>DB: claim_next (queued to running)
    W->>FS: register allocation (30 day expiry)
    W->>C: capture(ctx)
    C->>PG: BEGIN SERIALIZABLE READ ONLY DEFERRABLE, pg_export_snapshot
    C->>PG: read versions, counts, buckets, objects list
    C->>PG: pg_dump --snapshot (app schemas, auth users and identities)
    loop each listed object
        C->>ST: GET object
        alt 404 or size/eTag mismatch
            C->>C: add to flagged_objects
        else bytes ok
            C->>FS: seal and write storage/blobs entry
        end
    end
    C->>FS: write manifest.json, manifest.tag, RESTORE.md, re-read and verify
    C-->>W: CaptureOutcome with PackageSummary
    alt every required component ok
        W->>DB: insert backup_packages(created), running to succeeded + audit job.succeeded
    else required component failed
        W->>FS: release allocation
        W->>DB: running to failed + audit job.failed
    end
    Admin->>UI: Download
    UI->>API: GET /backup/jobs/{id}/download
    API->>FS: check SHA-256 equals stored
    API-->>UI: 200 application/zip + audit download.granted
```

Upload and preflight flow:

```mermaid
sequenceDiagram
    actor Admin
    participant UI as RestorePanel
    participant API as packages and preflight handlers
    participant Z as zip_safety and crypto
    participant FS as FsFixtureStorage
    participant DB as backup_packages
    participant T as Target PostgreSQL (read only)
    Admin->>UI: choose target, choose ZIP
    UI->>API: POST /backup/packages?target=id (application/zip)
    API->>FS: stream to allocation, cap bytes and time
    API->>Z: inspect entries (Stored only, safe paths, limits)
    alt structural reject
        API->>FS: release allocation
        API-->>UI: 422 reason code + audit preflight.rejected
    else structure ok
        API->>DB: insert package(uploaded, pending) + audit package.uploaded
        API-->>UI: 201 package_id
    end
    UI->>API: POST /backup/preflight {package_id, target_instance_id}
    API->>Z: unwrap key, verify manifest.tag, decrypt and checksum each component
    API->>T: read pg version, migration heads, auth and storage migration, current counts
    alt any check fails
        API->>DB: preflight rejected + reason
        API-->>UI: verdict rejected, safe reason
    else all pass
        API->>DB: preflight passed for target + report
        API-->>UI: verdict passed, source, target, scope, impact, warnings
    end
```

Confirm and restore with rollback:

```mermaid
sequenceDiagram
    actor Admin
    participant UI as RestorePanel
    participant API as restore handler
    participant DB as DbJobStore
    participant W as Worker
    participant C as PgStorageCaptureAdapter
    participant R as SupabaseRestoreAdapter
    participant T as Target PostgreSQL and Storage
    Admin->>UI: type target id, start restore
    UI->>API: POST /backup/restore {package_id, target_instance_id, confirm_target} + Idempotency-Key
    API->>API: check preflight passed, not expired, confirm matches, not production, instance idle
    API->>DB: accept(job restore queued) + audit restore.confirmed
    API-->>UI: 202 job id
    W->>DB: claim_next, step recovery_point
    W->>C: capture target into recovery_point package
    alt recovery point failed
        W->>DB: running to failed (target untouched)
    else recovery point ok
        W->>DB: audit recovery_point.created, step db_apply
        W->>R: apply(package)
        R->>T: psql single transaction TRUNCATE + data + count check + COMMIT
        R->>T: Storage buckets, upsert objects, delete extras
        W->>DB: step verify
        W->>R: verify(package)
        alt apply and verify ok
            W->>DB: running to succeeded + audit job.succeeded
        else failure
            W->>DB: step rollback
            W->>R: apply(recovery point) then verify
            alt rollback ok
                W->>DB: running to failed ROLLED_BACK + audit rollback.applied
            else rollback failed
                W->>DB: running to recovery-required ROLLBACK_FAILED + audit rollback.failed
            end
        end
    end
```

Job state machine (changed):

```mermaid
stateDiagram-v2
    [*] --> queued
    queued --> running
    queued --> failed
    running --> succeeded: backup or restore only
    running --> failed
    running --> recovery_required: restore only
    running --> incomplete: backup_db_slice only (legacy)
    succeeded --> [*]
    failed --> [*]
    recovery_required --> [*]
    incomplete --> [*]
```

(The state shown as `recovery_required` is stored as `recovery-required`.)

Data model (changed):

```mermaid
erDiagram
    backup_jobs ||--o| backup_packages : "package_id (output or input)"
    backup_packages }o--|| backup_allocations : "allocation_id"
    backup_jobs ||--o{ backup_allocations : "job_id"
    backup_jobs ||--o{ backup_audit : "job_id"
    backup_jobs ||--o| backup_idempotency : "job_id"
    backup_jobs {
        uuid id PK
        text operation "backup_db_slice, backup, restore"
        text status
        text step "new"
        uuid package_id FK "new"
        text instance_id
    }
    backup_packages {
        uuid id PK
        text kind "created, uploaded, recovery_point"
        text instance_id
        uuid job_id FK
        uuid allocation_id FK
        char sha256
        bigint bytes
        jsonb manifest
        text preflight_status
        text preflight_target
        timestamptz expires_at
    }
    backup_audit {
        uuid id PK
        text instance_id
        text source_instance_id "new"
        uuid package_id "new"
        uuid job_id
        text event
        text outcome
    }
    backup_allocations {
        uuid id PK
        text storage_key
        bigint bytes_reserved
        timestamptz expires_at
    }
    backup_idempotency {
        uuid id PK
        text operation
        char key_digest
        uuid job_id FK
    }
```

Text fallback: Admin → Traefik `api-backup` (TLS at Cloudflare) → gateway (admin JWT, Host, proto) → `domain_backup` handlers → (a) `Worker` with `PgStorageCaptureAdapter` (pg_dump snapshot + Storage GET → encrypted ZIP in an allocation file → `backup_packages` → `succeeded`); (b) upload → `zip_safety` → preflight (decrypt + checksum + compat, read-only) → typed confirm → `Worker` with `SupabaseRestoreAdapter` (recovery point → DB transaction → Storage → verify → success, otherwise rollback, otherwise `recovery-required`).

## Acceptance criteria

Automated tests are named by layer: **U** is a CI unit test, **I** is a Docker `#[ignore]` integration test, **P** is a Postman CLI run, **C** is a vitest component test.

- **AC1 (R1):** Given `BACKUP_ENABLED=true`, `HOST=0.0.0.0`, `BACKUP_ALLOWED_HOSTS=cms-api.example`, valid instance and key secret files, When the gateway starts, Then `GET /backup/status` (admin, `Host: cms-api.example`, `X-Forwarded-Proto: https`) returns `enabled` with `disabled_reason: null` (U, gateway test). Given the same config and `X-Forwarded-Proto: http`, Then every `/backup/**` route returns 403 `TLS_REQUIRED`. Given `HOST=0.0.0.0` and no `BACKUP_ALLOWED_HOSTS`, Then status is `disabled` with `INVALID_CONFIG`. Given `HOST=127.0.0.1` and `Host: localhost:8989`, Then the request is allowed without the proto header.
- **AC2 (R1, OQ-0c):** Given the Traefik dynamic config, When `grep -n 'Idempotency-Key' deployments/docker-swarm/traefik/dynamic/my-cms.yml` runs, Then it matches in `api-cors`. Given the same file, Then the `api-backup` router does not list `api-buff`. Given the compose file, Then `my-cms-api` does not publish `8989` on all interfaces.
- **AC3 (R2, US-01 AC1, BR-01):** Given an instances file with `local` and `staging`, When an admin calls `GET /backup/instances`, Then exactly those ids, labels and environments return, and the body contains no `db_url`, `storage_url`, `service_role_key` or password substring (U).
- **AC4 (R2, US-01 AC2, US-05 AC1):** Given a non-admin JWT or no JWT, When each `/backup/**` route is called, Then it returns 401 or 403 with no instance data (U, existing http_api tests extended to the new routes).
- **AC5 (R2, US-01 AC3):** Given an instances file with an empty array or that is missing, When `/admin/backup` loads, Then the status is disabled `INVALID_CONFIG` and the create button is not rendered (U + C).
- **AC6 (R2, BR-02):** Given an admin, When `POST /backup/jobs` carries `{instance_id, db_url}`, or `POST /backup/restore` carries an extra `endpoint` field, Then the response is 400 with a validation reason and no job is created (U).
- **AC7 (R3, R4, R5, US-02 AC1/AC4, signal 2):** Given a seeded instance (rows in app tables, 3 auth users with passwords, 2 buckets with 5 objects), When an admin creates a backup, Then the job reaches `succeeded`, `GET …/download` returns 200 `application/zip`, and `my-cms-api backup decrypt <zip> <dir>` exits 0. The decrypted manifest lists database, auth and storage with SHA-256 values that match the bytes, `counts` match the seed, and `consistency` contains `not point-in-time` (I).
- **AC8 (R3, signal 3, US-02 AC3, BR-03):** Given the Storage API is unreachable, When a backup runs, Then the job ends `failed` with step `capture` and reason `STORAGE_UNAVAILABLE`, no `backup_packages` row exists, and download returns 403 `DOWNLOAD_DENIED` (I + U with ScriptedAdapter).
- **AC9 (R3, D3):** Given an object is deleted between the snapshot and its fetch (injected in the adapter test), When the backup finishes, Then the job is `succeeded` with `warnings: 1`, and the manifest `flagged_objects` names that object with reason `deleted_during_capture` (U).
- **AC10 (R4, BR-09):** Given a produced ZIP, When its entries are listed and scanned, Then the only plaintext entries are `manifest.json`, `manifest.tag` and `RESTORE.md`. The manifest contains `key_id` and `wrapped_key` but not the master key, not the data key in clear, and no seeded canary secret (db password, service-role key). No component plaintext appears in any entry (U on the packager + I).
- **AC11 (R4):** Given a ZIP with one ciphertext byte flipped, or a manifest field edited, When preflight runs, Then it is rejected with `CHECKSUM_MISMATCH` (U).
- **AC12 (R5):** Given migration `m20261202_000003` applied, When a `restore` job is moved `running → recovery-required` and a `backup` job `running → succeeded`, Then both succeed. A `backup_db_slice` row moving to `succeeded` is rejected by the trigger, and any update to a terminal row is rejected (I, migrations tests).
- **AC13 (R6, US-02 AC5):** Given a succeeded backup whose file was modified on disk, or whose package has expired, or a job that is `failed`, When download is called, Then the response is 403 (`CHECKSUM_MISMATCH`, `PACKAGE_EXPIRED` or `DOWNLOAD_DENIED`) with no body bytes, and a denial audit row is written (U).
- **AC14 (R7, R8, US-03 AC2/AC3, signal 4, BR-05, BR-06):** Given each of these packages: a corrupt ZIP, a missing manifest, a wrong checksum, `format_version: 99`, `../x`, `/abs`, a symlink entry, a Deflate entry, a duplicate name, more than the entry limit, more than the byte limit, or an unknown key id, When it is uploaded and preflighted, Then each is rejected with its reason code from the Design list, and the target's per-table row counts plus object list are identical before and after (U for each case; I for the unchanged snapshot).
- **AC15 (R8, D4):** Given a valid package from instance A whose `seaql_migrations` head or `auth.schema_migrations` version differs from target B, When preflight runs for B, Then the verdict is rejected with `INCOMPATIBLE_TARGET`, and the target is unchanged (U with stubbed version reads + I).
- **AC16 (R8, R9, US-03 AC4, US-04 AC1/AC2, signal 5):** Given a passed preflight, When the result shows, Then the panel lists source id and label, target id, environment, components, current vs incoming counts, and the warning "all users will be signed out and must re-enrol MFA". When `POST /backup/restore` is sent without `confirm_target`, with a wrong value, or without a passed preflight for that target, Then 4xx (`CONFIRMATION_REQUIRED` / `PREFLIGHT_REQUIRED`), no job row is created and target counts are unchanged (U + C).
- **AC17 (R9, US-04 AC3/AC4, signal 6):** Given backup ZIP of instance A, then A is changed (rows edited, a user added, an object replaced), When the ZIP is restored into A, Then the job is `succeeded`. Its components show `restored` for database, auth and storage. A `recovery_point` package row exists. DB rows and per-table counts match the backup, users can sign in with their old passwords, and object name, size, content type and SHA-256 match (I).
- **AC18 (R9, signal 7, BR-07):** Given a scripted `RestoreAdapter` that fails during `storage_apply`, When the restore runs, Then the job ends `failed` with `ROLLED_BACK`, and the target matches its pre-restore snapshot (U + I with the real adapter and a fault hook). Given the rollback apply also fails, Then the job ends `recovery-required` with `ROLLBACK_FAILED` and references the recovery-point package. In no case is it `succeeded`.
- **AC19 (R9):** Given a restore job at step `db_apply` when the process is killed, When the runtime restarts, Then the reconciler moves it to `recovery-required` (`INTERRUPTED_AFTER_TARGET_CHANGE`). A restore job at step `recovery_point` moves to `failed` (U, reconciler tests).
- **AC20 (R9, BR-06):** Given a package whose authenticated dump TOC contains a non-`TABLE DATA` entry (built in the test with the master key), When restore applies it, Then it is refused before `psql` starts, and no target change happens (U).
- **AC21 (R10, signal 8, BR-08):** Given a running restore on instance B, When a second restore or a backup for B is submitted, Then the response is 409 `INSTANCE_BUSY`. When the same restore request is repeated with the same `Idempotency-Key`, Then the same job id returns (U, existing job_store tests extended).
- **AC22 (R11, signal 9, US-05 AC3):** Given one backup, one upload, one preflight, one restore with rollback and one download, When `SELECT event, actor_sub, instance_id, source_instance_id, job_id, package_id, outcome FROM backup_audit` runs, Then each operation has rows with actor, target, source (for restore), job or package, timestamp and outcome (I).
- **AC23 (R11, signal 9):** Given canary values seeded into the instances file (password, service-role key), one auth user email and one object's content, When the integration suite finishes, Then `grep` for each canary across `backup_audit` rows, captured tracing logs, all API response bodies and `apps/web/dist` after `pnpm build` returns no match (I + script).
- **AC24 (R11, US-05 AC2):** Given a job or package id that is unknown, malformed, or belongs to an instance not in the allowlist, When an admin calls get, download, preflight or restore with it, Then 404 `JOB_NOT_FOUND` / `PACKAGE_NOT_FOUND` returns with no data (U).
- **AC25 (R12, signal 10, US-06):** Given jobs in `failed` (step `storage_apply`, `ROLLED_BACK`) and `recovery-required`, When `JobDetail` renders, Then it shows the step, the reason and the rollback or intervention text. A `succeeded` backup shows a Download button. No text contains "synthetic" (C). `pnpm --dir apps/web test` passes.
- **AC26 (R12):** Given `RestorePanel`, When the typed target id differs from the selected target, Then the Start restore button is disabled. When it matches and preflight passed, Then it is enabled (C).
- **AC27 (R13):** Given a created package with `expires_at` in the past, When the scheduler tick runs, Then its allocation file is deleted, and the job row remains with download answering `PACKAGE_EXPIRED`. An uploaded package expires 24 h after upload (U, cleaner/sweeper tests).
- **AC28 (R14):** Given an instance with `environment: production`, When `GET /backup/instances` runs, Then its `capabilities.restore` is false. When `POST /backup/restore` targets it, Then the response is 403 `PRODUCTION_RESTORE_DISABLED` and no job is created (U).
- **AC29 (R15):** When `rg -l 'WriteQuiescence|RealCaptureConfig|previews/preflight|SyntheticPreviewPanel|BACKUP_S3_ENDPOINT' apps` runs, Then there is no output. And `cargo test -p domain_backup && cargo test -p gateway` passes.
- **AC30 (R16):** When `cargo test -p domain_backup -- --ignored` runs on localhost with the Supabase stack up, Then AC7, AC8, AC14, AC15, AC17, AC18, AC22 and AC23 pass. And `postman collection run docs/postman_collection/<backup collection>` exits 0. A manual browser smoke on `http://localhost` (create, download, upload, preflight, restore) is recorded in the test report.

## Risks

- **Critical (security): restore role privileges.** Data-only restore with `session_replication_role = replica` and TRUNCATE on `auth.*` needs superuser-equivalent rights on the target DB (likely `supabase_admin` in `supabase/postgres:15.14.1.132`). This was not verified. That credential lives only in the `backup_instances` secret. A Build spike must confirm the minimum role on the pinned image before any real target.
- **Critical (security): TLS marker trust.** `X-Forwarded-Proto` is only trustworthy if the API is reachable solely through Traefik, and Traefik only trusts Cloudflare's ranges. Today the compose file publishes `8989:8989` on all interfaces (`deployments/docker-swarm/apps/docker-compose.yaml`), and Traefik serves only the plain `web` entrypoint. If that is left unchanged, the TLS check can be spoofed. The admin JWT is still required.
- **Regulated (personal data): password hashes included (D2).** Packages hold bcrypt hashes and user emails. They are protected by AES-256-GCM, admin-only download and 30-day expiry. A downloaded ZIP is outside the system's control once it leaves, so the owner accepts that, and owner sign-off is required.
- **Critical (data): master key loss or leak.** Losing `backup_encryption_key` makes every package unrecoverable. Leaking it exposes every downloaded package. An offline copy is mandatory (drill runbook). There is no rotation in v1, so a compromise means generating a new key and treating old packages as exposed.
- **Critical (data): restore replaces production-like data.** Even off production, a wrong target wipes staging data. Mitigations: a passed preflight, a typed target id, a recovery point taken first, and production disabled in code (R14).
- **Data: not point-in-time (D3).** DB + Auth are consistent with each other. Storage blobs may be newer than the snapshot. Objects deleted during capture are missing and flagged, so a restored DB row can reference a missing object. This is shown in the manifest and the job warnings.
- **Data: cross-store rollback is compensating, not atomic.** The DB step is one transaction. Storage is not transactional. A failure during the Storage step is undone from the recovery point, and if that fails the job goes to `recovery-required`. Operators then need the recovery-point package and the drill runbook.
- **Data: session and MFA impact.** Restore truncates sessions, refresh tokens and MFA tables (assumed default). Every user is signed out, and MFA users must re-enrol. The owner should confirm the MFA exclusion. Including `auth.mfa_factors` would be a small change.
- **Data: the auth table list is unverified against GoTrue v2.179.0.** An unexpected FK makes TRUNCATE fail, so the transaction rolls back and the job is `failed` with no change. That is safe but blocks restore. The spike confirms the list.
- **Data: restoring the instance that hosts the API's own DB.** The `backup_*` and `seaql_migrations*` tables are excluded from dump and restore so that job and audit state survives. TRUNCATE takes ACCESS EXCLUSIVE locks, so the CMS blocks for the restore's duration (shown as a warning).
- **Compatibility: tool versions.** `pg_dump` and `psql` at major 15 must match the server. A pg_dump 17 output emits `SET transaction_timeout`, which a PG15 server rejects. The local dev machine needs `postgresql@15` client tools when the API runs outside Docker. Preflight checks the client and server majors.
- **Compatibility: Storage API endpoints and eTag** for `storage-api:v1.60.2` (`/object/authenticated/...`, bucket create and update, `x-upsert`) are assumed and were not verified in this repo. The spike confirms them.
- **Compatibility: new dependencies.** `zip` is new to the workspace. `ring` becomes a direct dependency (it is already transitive). The versions are pinned at Build.
- **Compatibility: migrations.** `m20261202_000003` changes constraints and the trigger on live tables. `down()` refuses, and there is no CLI rollback (RK-08). The merge and deploy policy is decided at the Deploy stage (OQ-10).
- **Operational: limits.** 256 MiB per package and per recovery point (from the existing DB ceiling), and a single replica, because staging is node-local. A larger dataset fails with `ALLOCATION_LIMIT` until the limits are re-measured and the migration ceiling is raised (OQ-6). One-shot sealing and the browser download hold up to 256 MiB in memory (marked `ponytail:`).
- **Operational: upload path.** The Traefik `api-buff` 50 MB buffer and the 30 s backup request timeout would break uploads. Design moves `/backup` to its own router and lets the upload handler own its deadline. If either change is missed, uploads fail.
- **Quality: CI.** Docker-backed tests stay `#[ignore]` (RK-09). No CI-green claim covers AC7-AC23 until CI runs them.
- **Not verified in this design:** nothing was run. The OQ-0 root causes, the Supabase role privileges, the GoTrue auth table list and the Storage API paths are inferred from source and config only.

## Skills applied

- `ponytail:ponytail` (full mode, active through the session hook). Applied as the design constraints: reuse the existing job, ledger, audit and UI pieces; use the already-locked `ring` instead of a new crypto crate; use Stored-only ZIP entries instead of a decompression guard; build the recovery point with the backup pipeline; and delete the quiescence, preview and S3 scaffolding.
- No organization brand, security, compliance, UX or architecture skills are installed in this workspace. `.claude/skills` is empty, and `.dtech-aidlc/lessons.md` does not exist. The repository's `docs/architecture/software-architecture.md` rules were applied as the architecture constraint.
