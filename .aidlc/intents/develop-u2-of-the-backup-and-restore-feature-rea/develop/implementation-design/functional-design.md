# Functional design — U2 real-data backup

## 1. Purpose and trace
- **Approved direction:** direct allowlisted PostgreSQL/Auth SQL; Storage bucket enumeration + list-v2 + per-object GET and SQL metadata/policies; coordinated fail-closed all-writer quiescence; unencrypted private local ZIP; versioned manifest; no restore.
- **Status:** Draft, implementation-design only. No live/disposable service capture or timing evidence exists in this stage.
- **Acceptance criteria covered:** AC-001 through AC-007. `AC-007` is satisfied by keeping restore execution/upload/preflight out of U2, not by implementing restore behavior.
- **Boundary:** until synthetic disposable proof and explicit security/privacy acceptance, real-data enablement stays false. Owner decision accepts `<30s` write outage; it does not prove feasibility.

## 2. Context
- **Actors:** configured-source administrator; backup worker; quiescence supervisor/watchdog; PostgreSQL, GoTrue/Auth and Storage; private filesystem package store; retention/audit sweeper; future restore consumer (contract only).
- **In scope:** all-or-none full backup of PostgreSQL My-CMS application data, GoTrue user/identity data, Storage objects/metadata/policies; job status; verified ZIP package; admin-only authorized retrieval; 30-day package and 365-day audit retention.
- **Out of scope:** restore, upload, preflight, target mutation, encryption, hosted Supabase, production deployment, package signature/authenticity, external package storage.
- **Existing components:** `apps/api/domain_backup` U1 job/store/audit/lifecycle and disabled download; `apps/api/domain_media/src/handlers/supabase_storage.rs` currently buffers body and offset-pages (not suitable for capture); `apps/api/domain_user/src/handlers/supabase_admin_client.rs` maps to a lossy UI model (not suitable); gateway remains composition root; admin page in `apps/web/src/app/admin/backup` requires success/download state. Preserve U1 operation guard.

## 3. Functional decomposition

### FN-001 Validate real-capture capability
- Traces to: AC-001, AC-005, AC-006
- Actor: gateway/runtime
- Preconditions: explicit config, private local package root, version pins, capability approval switch, finite byte/object/job limits and quiescence budget exist.
- Main flow: validate `BACKUP_REAL_DATA_ENABLED` (false by default), required configuration, package root, runtime readiness, exact supported versions and schema fingerprints. Return readiness only if all checks pass.
- Alternate/error: missing/invalid setting, non-private/reparse root, unexpected version/schema or absent approval switch leaves capability disabled with safe reason; do not abort the CMS or fall back to U1 unbounded defaults.
- Postconditions: server-side configured source only; no user-provided DSN/URL or secret.

### FN-002 Acquire, verify and release global write quiescence
- Traces to: AC-006, AC-002
- Actor: backup worker and independent supervisor
- Preconditions: disposable, authorized test instance; write inventory covers My-CMS API/background jobs, GoTrue, Storage API/config/object writers, direct PostgreSQL clients and volume writers; only reads needed for export remain available.
- Main flow: acquire job-scoped lease; synchronously drain/fence all inventoried writers; verify held state and pause timer; keep the fence for every component read and integrity check; release in reverse order; verify every writer resumed and measured outage is `<30s`.
- Alternate/error: any incomplete inventory, timeout, cancellation, writer restart, process crash, DB/control failure or partial release invalidates capture; no package is publishable. Ordinary failures attempt safe release; release failure marks runtime degraded and exposes safe operator recovery reference. The independent watchdog/recovery path must be proven before enablement.
- Postconditions: no point-in-time statement without verified full fence; no capture starts before fence proof.

### FN-003 Export PostgreSQL application data
- Traces to: AC-002, AC-003, AC-006
- Actor: PostgreSQL exporter
- Preconditions: FN-002 lease verified; Postgres 15 supported; reviewed static My-CMS-owned relation/dependency inventory and least-privilege read-only role.
- Main flow: validate relation/column/type/schema fingerprint; execute explicit allowlisted projections for data plus required schema objects in read-only snapshot; stream rows and evidence into component sink; count rows/bytes and hash members.
- Alternate/error: unsupported new/missing relation, insufficient grant, empty/partial/truncated query, deadline/size limit, or query failure marks component failed; reject entire job. Never dump Auth/Storage/platform schemas as application data.
- Postconditions: output identifies exact schema/relation inventory and observed counts; no secrets/credentials in metadata.

### FN-004 Export GoTrue/Auth identities with minimization
- Traces to: AC-002, AC-003, AC-005
- Actor: Auth exporter
- Preconditions: verified fence and one read-only `REPEATABLE READ` snapshot; pinned GoTrue v2.179.0 schema/grants; explicit field and JSON metadata allowlists.
- Main flow: read `auth.users` and `auth.identities` via explicit projections only; stream stable user/identity linkage and approved fields; record excluded password hashes, MFA factors/secrets, active sessions and tokens; add credential-continuity disclosure.
- Alternate/error: schema/grant/policy mismatch, forbidden field appearing in projection/output, unknown metadata key/value class, incomplete row scan, snapshot/transaction error or byte/deadline limit fails the Auth component and whole job.
- Postconditions: no password hash, MFA factor/secret, session, refresh token or one-time token in any Auth package member; no credential-continuity claim.

### FN-005 Capture all Supabase Storage objects, metadata and policies
- Traces to: AC-002, AC-003, AC-006
- Actor: Storage exporter
- Preconditions: verified fence; pinned Storage v1.60.2; authenticated read-only API access and SQL catalog permissions; bounded concurrency/caps.
- Main flow: enumerate every bucket; page through list-v2 cursors to exhaustion with duplicate/gap validation; GET each object using a streamed body; capture bucket/object metadata and applicable RLS policy definitions from SQL; reconcile object IDs/paths/count/bytes before marking component verified.
- Alternate/error: API/SQL disagreement, unvisited page, duplicate cursor/object, missing object, HTTP/auth failure, unsupported bucket/object metadata, policy query failure or budget exceeded invalidates entire Storage component and package.
- Postconditions: complete, reconciled inventories; no full-object buffering or raw paths used as filesystem/ZIP paths.

### FN-006 Assemble, verify and publish package
- Traces to: AC-002, AC-003, AC-005
- Actor: package assembler and filesystem store
- Preconditions: all component streams complete under one verified quiescence lease; private package staging root on same filesystem as published root.
- Main flow: stream ZIP members and manifest v1; use opaque ZIP member names; hash each member; reopen archive and verify exact inventory, sizes, hashes, manifest schema and archive safety; compute archive SHA-256; fsync and atomically rename to package root only after writer release has succeeded.
- Alternate/error: any missing/extra member, traversal/duplicate name, mismatch/corruption, disk-full, deadline, fsync/rename or release failure prevents publication and success; remove/quarantine staging and reconcile crash orphans.
- Postconditions: package inventory references only a fully verified published archive. Archive digest is external to manifest; checksum is corruption detection, not signature.

### FN-007 Orchestrate job and report component outcomes
- Traces to: AC-002, AC-003, AC-006
- Actor: durable worker
- Preconditions: accepted/audited job with `operation=backup_full`; U1 job type remains guarded.
- Main flow: execute readiness -> fence -> all three exports -> assembly/verification -> release -> atomic publication -> audited success/package inventory. Report actual component state and counts only; no invented percentages.
- Alternate/error: first failure cancels sibling work, attempts release, aborts package and terminates failed; audit/DB outage never creates a success. Crash recovery treats uncommitted package bytes as orphan, never resumes without re-verification.
- Postconditions: `succeeded` permitted only for `backup_full`; it remains impossible for synthetic `backup_db_slice`.

### FN-008 Authorize status and package retrieval
- Traces to: AC-001, AC-004, AC-005
- Actor: administrator
- Preconditions: existing server-side admin authorization and configured instance ownership checks.
- Main flow: return safe status; download only complete verified, unexpired package stream; audit metadata-only retrieval event.
- Alternate/error: unauthorized/foreign job -> non-disclosing refusal; incomplete/corrupt/expired or unavailable package -> safe refusal; never disclose local path, upstream body, object path or content through errors.
- Postconditions: browser has no storage path or direct service credentials; U1 synthetic downloads remain denied.

### FN-009 Enforce package and audit retention
- Traces to: AC-005, AC-006
- Actor: lifecycle sweeper and restricted retention function
- Preconditions: package inventory is durable; exact 30/365-day policy; DB and audit available.
- Main flow: after 30 days remove package file and update inventory/audit state; reconcile failures without offering expired package. Purge metadata-only audit rows only through fixed, restricted procedure after 365 days, preserving ordinary append-only protection and audit-first atomicity.
- Alternate/error: unavailable audit/store, unsafe filesystem state or deletion failure prevents false success; leave package unavailable and runtime visibly degraded. No direct delete bypass.
- Postconditions: no package beyond configured expiry is downloadable; U1 audit trigger remains effective for ordinary roles.

### FN-010 Keep diagnostics and UI data safe
- Traces to: AC-002, AC-005, AC-006
- Actor: runtime/UI
- Preconditions: all component errors pass through closed safe-code mapping.
- Main flow: show current component state, safe code, correlation/job reference, package digest/size after verification, credential discontinuity notice and operator action when pause release fails.
- Alternate/error: unknown component code falls back to safe generic failure; log/metric/audit contains no secret, email, row/object content, raw path or upstream body.
- Postconditions: credential canary tests detect no leakage; restore/upload/preflight controls remain absent/denied.

## 4. Data

- **Backup job:** existing durable job fields plus operation `backup_full`, `synthetic=false`, closed component states, safe reason, package ID/digest/size after success, and explicit download eligibility. No raw capture content or endpoint/secret.
- **Package inventory:** package/job ID, generated opaque key, state (`staging | verified | published | expired | quarantine | deleted`), manifest version, archive SHA-256, bytes, create/expiry timestamps, optimistic version. Unique job association. Paths are not exposed over API/audit.
- **Manifest v1:** source/version/schema fingerprints; created UTC; component names, verified status, record/object counts, bytes and per-file checksums; exact ordered member list; measured quiescence evidence; Auth exclusions and `credentialContinuity: not_preserved`; future format contract; `restoreExecutionIncluded:false`.
- **Retention:** package bytes 30 days, metadata-only audit 365 days. No assertion of physical secure erase on SSD/CoW/snapshot filesystems; unlink/removal is verified, residual storage-media recovery is a host-control risk.
- **Validation:** all required components present exactly once; manifest schema supported; member names relative, canonical and unique; all hashes/lengths match; no forbidden Auth fields; package source/version supported.

## 5. Interfaces and interaction

See `interfaces-and-contracts.md` for REST and Rust traits IF-001..IF-009, JSON shape, files, error codes, job sequence, config CFG-001..CFG-009, and retention privilege rules. Main flow: persist/audit job -> verify capability/version/root -> acquire and prove quiescence -> capture PostgreSQL/Auth/Storage -> assemble/read-back verify -> release and verify all writers -> atomic publish -> persist package and audited success -> admin-only stream retrieval.

## 6. State and dependencies

- **Job states:** `queued -> running -> succeeded | failed`; existing `incomplete` stays U1-only normal outcome. `backup_full` cannot succeed if any component is not `verified`, writers are not resumed, archive not published, or audit/DB commit fails. `backup_db_slice` never succeeds.
- **Quiescence:** `not_acquired -> acquiring -> held -> releasing -> released`; any uncertainty -> `failed/degraded`; no capture in any non-held state. Process crash requires independently tested watchdog/reconciliation.
- **Package:** `staging -> verified -> published -> expired -> deleted`; any error -> `quarantine`/cleanup. Only `published + verified + unexpired + successful job` is downloadable.
- **Dependencies:** WU-01 safety/quiescence -> WU-02 PostgreSQL/Auth, WU-03 Storage, WU-04 assembler (assembler also waits for WU-02/03 stream contracts) -> WU-05 job/API/UI -> WU-06 retention/final evidence. The detailed dependency graph is in `work-units.md` and `work-units.json`.
- **Hard stop:** if the proof dataset and capture process cannot satisfy strict `<30s`, or any writer cannot be fenced, no point-in-time package is offered and the owner must decide whether to change scope/accept a different consistency model. The approved direction does not permit silent skew.
