# Interfaces and contracts — U2 real-data backup

**Status:** Draft for implementation-design; no implementation evidence. The direction is the approved local unencrypted ZIP, all three components mandatory, coordinated all-writer quiescence, <30-second maximum write outage, no restore. Uses Analyze `AC-001..AC-007` and `US-001..US-007`; Develop identifiers are registered in `ids.json`.

## 1. REST interface

Existing `/backup/**` routes are administrator-ingress mounted. Preserve gateway auth, loopback restriction, configured-instance allowlist, request timeout/header-size middleware, safe response envelope convention already fixed by the U1 backup contract, and non-disclosing resource behavior. Browser requests never carry endpoints, DSNs, database credentials, service-role keys, object paths as filesystem paths, or target instances.

| ID | Method/path | Contract | Success / errors |
|---|---|---|---|
| IF-001 | `POST /backup/jobs` | Strict JSON `{ "instance_id": "configured-id", "operation": "backup_full" }`; operation may be omitted only for the existing U1 synthetic operation to preserve compatibility. No unknown fields. `backup_full` is refused unless server configuration, capability readiness, pinned versions, and approval enablement are valid. | 202 `{job}` after durable audit/job commit. Errors: 400 `MALFORMED_REQUEST` / `INSTANCE_NOT_ALLOWED`; 401/403 authorization; 409 `CONCURRENCY_LIMIT`; 413/415 request validation; 503 `REAL_CAPTURE_DISABLED`, `BACKUP_NOT_READY`, `STORE_UNAVAILABLE`, `AUDIT_UNAVAILABLE`. Never returns source credentials or component contents. |
| IF-002 | `GET /backup/jobs`, `GET /backup/jobs/{id}` | Existing job list/detail; `backup_full` reports `synthetic:false`, explicit component states, safe reason code, package size/digest metadata only after verified publish, creation/finish timestamps, and `download_eligible`. No local path, SQL, raw upstream response, email, object content, or secret. | 200. Unknown/foreign IDs are indistinguishable 404 `JOB_NOT_FOUND`; otherwise same safe availability errors as U1. |
| IF-003 | `GET /backup/jobs/{id}/download` | Administrator-only. Stream bytes only if operation is `backup_full`, status is `succeeded`, package inventory says complete+verified, digest matches, and retention has not expired. Server-generated safe attachment name; never a filesystem path or redirect. U1 synthetic jobs remain denied. | 200 ZIP with `Content-Type: application/zip`, `Content-Disposition: attachment`; 401/403; non-disclosing 404; 409 `PACKAGE_NOT_READY` / `PACKAGE_EXPIRED`; 503 `PACKAGE_STORAGE_UNAVAILABLE`. Audit download attempt according to approved audit policy without recording content/path. |
| IF-004 | `GET /backup/status` | Extend status with real-capture readiness and a closed disabled reason; false by default. Report whether version checks, private package store, writer supervisor, and retention are ready. Never claim a capability from configuration alone if prerequisite checks failed. | 200 for authorized administrator using U1 response rules; safe disabled/degraded state. |

Upload, package import, preflight and restore routes remain permanently denied in U2. The UI does not add restore controls.

## 2. Internal interfaces

Rust trait signatures are indicative; reuse existing crate error conventions. Every error crossing a domain boundary is a stable safe code, never raw upstream or filesystem text.

```rust
#[async_trait]
pub trait WriteQuiescence: Send + Sync {
    async fn acquire(&self, job_id: Uuid, budget: Duration) -> Result<QuiescenceLease, QuiescenceError>;
    async fn verify_held(&self, lease: &QuiescenceLease) -> Result<(), QuiescenceError>;
    async fn release(&self, lease: QuiescenceLease) -> Result<ReleaseEvidence, QuiescenceError>;
}

#[async_trait]
pub trait ComponentExporter: Send + Sync {
    async fn export(&self, ctx: &ExportContext, sink: &mut dyn ComponentSink)
        -> Result<ComponentEvidence, ExportError>;
}

#[async_trait]
pub trait ComponentSink: Send {
    async fn begin_component(&mut self, component: ComponentName, schema: &str) -> Result<(), PackageError>;
    async fn write_entry(&mut self, safe_name: &str, reader: Pin<Box<dyn AsyncRead + Send>>,
                         declared_size: Option<u64>) -> Result<EntryEvidence, PackageError>;
    async fn finish_component(&mut self, evidence: ComponentEvidence) -> Result<(), PackageError>;
}

#[async_trait]
pub trait PackageStore: Send + Sync {
    async fn begin(&self, job_id: Uuid) -> Result<StagingPackage, PackageError>;
    async fn verify_and_publish(&self, staging: StagingPackage, manifest: ManifestV1)
        -> Result<PublishedPackage, PackageError>;
    async fn open_verified(&self, package_id: Uuid) -> Result<PackageReader, PackageError>;
    async fn quarantine_or_remove(&self, staging: StagingPackage) -> Result<(), PackageError>;
}

#[async_trait]
pub trait RetentionStore: Send + Sync {
    async fn list_expired_packages(&self, now: DateTime<Utc>) -> Result<Vec<PackageId>, StoreError>;
    async fn mark_package_deleted(&self, id: PackageId, expected_version: i64) -> Result<(), StoreError>;
    async fn purge_audit_before(&self, cutoff: DateTime<Utc>) -> Result<PurgeReport, StoreError>;
}
```

`QuiescenceLease` is opaque, scoped to one job/process epoch, cannot be supplied by an HTTP caller, and records only safe resource identifiers. `ReleaseEvidence` must confirm every registered writer is resumed; partial release is an operator-visible degraded condition, never successful capture. The export context contains configured instance/version identity and a scoped cancellation/deadline, not credentials or raw paths. Secrets are resolved only inside trusted adapters and are redacted in `Debug`.

### Export-specific behavior

- **PostgreSQL application:** use a reviewed static inventory of My-CMS-owned `public` relations and necessary dependent schema objects. Validate schema fingerprint, relation owner, columns, dependencies and grant set before reading. Use explicit projections/`COPY` from the reviewed allowlist in a read-only transaction. Exclude platform-managed schemas. Fail closed on new/missing/changed relation or unsupported data type; do not treat an empty result as proof of completeness.
- **GoTrue/Auth:** pin `auth.users`/`auth.identities` projections to v2.179.0 and read in one read-only `REPEATABLE READ` transaction. Project only reviewed user and identity IDs, audience/role, contact/confirmation/lifecycle fields and vetted metadata. Do not query `encrypted_password`, one-time tokens, factor/MFA tables, sessions, refresh tokens or active session state. Metadata JSON is content-filtered; it is not automatically trusted. Record excluded categories and `credentialContinuity: "not_preserved"` in the manifest. Password reset/recovery and MFA re-enrollment are needed after any future restore.
- **Storage:** enumerate every bucket; consume every list-v2 cursor page with duplicate/gap checks; stream each authenticated object GET into the package sink. Separately read pinned SQL metadata for every bucket/object and relevant RLS policies (catalog view `pg_policies` plus verified Storage schema inventory). Reconcile byte counts, object IDs/paths and object counts before component completion. A missing bucket/page/object, API/SQL mismatch, policy query error or version/schema mismatch fails Storage and the entire job. Reuse neither current offset-based listing nor `.bytes()` full-body buffering in `domain_media`.

## 3. Job/data state and all-or-none rules

- Add `backup_full` as a distinct operation; do not relax the U1 `backup_db_slice` status, synthetic, or download guards. `backup_full` may reach `succeeded` only after all three components are complete and verified, manifest/member checks pass, quiescence release is confirmed, final package is atomically published, and the success/audit metadata commits.
- Component status is closed-set: `pending | capturing | verified | failed`. No free-text component errors. A job failure has a safe reason code and correlation/job reference. A failed or interrupted job never has `download_eligible:true`.
- Job/order: persist accepted job and audit; check config/source versions and disk availability; acquire/verify quiescence; capture components under the held fence; assemble and verify staging ZIP; verify/release all writers; publish by same-filesystem atomic rename; commit package inventory and successful job/audit; otherwise fail and remove/quarantine staging. No HTTP request sees an uncommitted package. If a crash occurs after filesystem publication but before DB success, the package is not retrievable and startup reconciliation removes/quarantines the orphan.
- If any component fails, abort package publication. If release fails, do not publish even if bytes are staged; report a safe failure and keep runtime degraded with an operator action reference. If audit/DB is unavailable, do not report acceptance/completion. Restore/upload/preflight remain denied.
- Package inventory is a new durable record keyed by package/job UUID with format version, safe generated filename/key, byte length, SHA-256 archive digest, manifest version, verified flag, creation/expiry times, and state. It does not store user content or raw object path in audit. U1 allocation records and their synthetic fixed-byte limits are not reused as real package capacity.

## 4. Versioned package format

ZIP container, UTF-8 names, no encryption. v1 contains:

- `manifest.json` — strict schema version, creation UTC, configured source identifier, PostgreSQL major and pinned GoTrue/Storage versions, My-CMS migration/schema fingerprints, consistency mode and measured pause interval, three component inventories/counts/bytes/checksums, ordered file/member inventory, Auth excluded-category and credential-continuity disclosure, package format version, and explicit `restoreExecutionIncluded: false`.
- `postgres/schema.sql` plus explicit allowlisted relation data files under `postgres/data/` with an accompanying relation/column/type inventory. No platform-managed schema dump.
- `auth/users.*` and `auth/identities.*` using the allowlisted projections only; no token/factor/session files.
- `storage/buckets.*`, `storage/objects-metadata.*`, `storage/policies.*`, and object byte files under opaque generated member names. The manifest maps each opaque member to its bucket and logical object key; logical names are data, never ZIP filesystem paths.

Each non-manifest member records normalized relative path, uncompressed byte length and SHA-256 in the manifest. Verify the manifest/member set in both directions, every size/hash, ZIP safety constraints, and final archive SHA-256 before success. The archive's digest is stored outside the manifest (self-hash is not meaningful). SHA-256 detects accidental corruption; it is not a signature or authenticity proof. Exact relation serialization and v1 manifest JSON schema are finalized with WU-01/WU-04 tests, and any incompatible change increments the manifest schema version.

## 5. Safe failure codes and configuration

Closed safe error/reason vocabulary: `REAL_CAPTURE_DISABLED`, `BACKUP_NOT_READY`, `SOURCE_VERSION_UNSUPPORTED`, `SCHEMA_MISMATCH`, `QUIESCENCE_UNAVAILABLE`, `QUIESCENCE_TIMEOUT`, `QUIESCENCE_RELEASE_FAILED`, `DATABASE_EXPORT_FAILED`, `AUTH_EXPORT_FAILED`, `AUTH_FIELD_POLICY_FAILED`, `STORAGE_ENUMERATION_FAILED`, `STORAGE_OBJECT_READ_FAILED`, `STORAGE_METADATA_MISMATCH`, `COMPONENT_INCOMPLETE`, `PACKAGE_LIMIT_EXCEEDED`, `PACKAGE_ASSEMBLY_FAILED`, `PACKAGE_INTEGRITY_FAILED`, `PACKAGE_NOT_READY`, `PACKAGE_EXPIRED`, `PACKAGE_STORAGE_UNAVAILABLE`, `PACKAGE_RETENTION_FAILED`, `AUDIT_UNAVAILABLE`, `STORE_UNAVAILABLE`. Response messages are fixed safe text; do not include SQL, path, bucket/object names, response bodies, credential, identity values, or archive bytes.

New configuration IDs/keys (all values are explicit and validated; no unbounded fallback):

| ID | Key | Contract |
|---|---|---|
| CFG-001 | `BACKUP_REAL_DATA_ENABLED` | Default `false`; only enable after disposable evidence and explicit security/privacy acceptance of plaintext packages. |
| CFG-002 | `BACKUP_PACKAGE_ROOT` | Required absolute private package directory, separate from U1 staging and web/static roots; fail closed on unsafe ownership/mode/symlink. |
| CFG-003 | `BACKUP_MAX_CAPTURE_BYTES` | Required finite positive package cap, set from representative synthetic benchmark; no U1 1-GiB cap assumed. |
| CFG-004 | `BACKUP_MAX_STORAGE_OBJECTS` | Required finite positive inventory cap from benchmark; exceeding it means fail, not truncate/success. |
| CFG-005 | `BACKUP_JOB_DEADLINE_SECS` | Required finite deadline; derived from benchmark, no invented default. |
| CFG-006 | `BACKUP_STORAGE_DOWNLOAD_CONCURRENCY` | Required finite positive bound; derived from benchmark, never unbounded. |
| CFG-007 | `BACKUP_QUIESCENCE_BUDGET_SECS` | Required positive whole seconds and strictly `<30`; fail closed when absent/invalid. The `<30s` ceiling is owner-approved; the particular operational setting must be chosen from evidence. |
| CFG-008 | `BACKUP_PACKAGE_RETENTION_DAYS` | Fixed owner-approved `30`; reject other values until owner re-approves. |
| CFG-009 | `BACKUP_AUDIT_RETENTION_DAYS` | Fixed owner-approved `365`; reject other values until owner re-approves. |

## 6. Compatibility and open technical checks

- Keep snake_case backup wire names and U1 reason-code conventions unless an owner-approved contract change is made. Add compatibility tests for pre-existing synthetic clients/routes.
- Keep append-only audit triggers for ordinary application roles. The only planned purge is a restricted `SECURITY DEFINER` function owned by a non-login role with fixed `search_path`, strict 365-day cutoff, no caller-controlled table/filter, and a purge audit event committed atomically. Ordinary roles receive no table DELETE/UPDATE or function-owner membership. Prove trigger and grant behavior with a permission matrix; if it cannot be proven, fail/park retention work.
- Exact Postgres relation allowlist, dependent objects, large objects, extension dependencies, Auth SQL grants/columns, Storage v1.60.2 catalog shape, write-path inventory, watchdog/recovery mechanism, representative synthetic size/object counts, and package filesystem base path are not evidenced yet. WU-01/WU-02/WU-03 must report evidence, not assume success.
- No restore command/tool or restore-readiness claim is delivered. Future restore must validate manifest compatibility, schema versions, ordered component application, and the explicit Auth credential discontinuity.
