# Architecture design

**Status:** Direction-selection gate (Ideate); approved by owner decision on scope reduction. This design reflects the owner's approval to drop envelope encryption and accept <30 seconds maximum write-outage bound. Feasibility of all three mandatory components (PostgreSQL, Auth, Storage) and all-writer quiescence remains to be proven in Develop.

## 1. Introduction and goals

**Purpose:** Real-data backup (U2) for My-CMS and self-hosted Supabase, capturing application data, user/identity records, and media objects into a local private package for operator retrieval and future restore capability.

**Quality goals:**
- **Three-component completeness:** Every backup package must contain PostgreSQL application data, GoTrue/Auth user/identity records, and Supabase Storage objects/metadata, or fail without offering a package.
- **Data minimization:** Exclude password hashes, MFA secrets/factors, active sessions and tokens. Disclose lost credential continuity.
- **Availability:** Backup failure does not abort the application; failed jobs report failure reason and do not leave stranded state.
- **Consistency:** Writes are quiesced during capture across all three components to avoid cross-component skew (see quality-requirements.md, Consistency section).
- **Local privacy:** Packages are stored unencrypted on a private local filesystem (owner decision 2026-11-29) with 30-day retention, then deleted. No remote staging or upload.
- **Future restore readiness:** Packages include versioned metadata and manifest to support a future restore intent; U2 does not execute restore.
- **Bounded operation:** Maximum write-outage is <30 seconds during capture (owner decision 2026-11-29); job deadline is to be determined from representative synthetic benchmarks.

**Stakeholders:** My-CMS operations team (admin-initiated backups), security/privacy reviewers (credential exclusion enforcement), future restore intent (manifest contract consumer).

## 2. Constraints

**Technical:**
- Self-hosted Supabase deployment, initially pinned to PostgreSQL 15.14.1.132, GoTrue v2.179.0, Storage v1.60.2 (later versions require re-verification).
- Local Compose stack only; no cloud provider integration initially.
- Real-time write quiescence across three independent services (PostgreSQL, GoTrue, Storage) with no built-in cross-service snapshot primitive.
- No encryption-at-rest (owner scope reduction 2026-11-29); packages on disk must be protected by filesystem permissions and host security policy.
- U1 synthetic bounds (256 MiB/allocation, 1 GiB total, 10 min job deadline) do not transfer to real data; real-data bounds are TBD after measurement.
- PostgreSQL application-data boundary is My-CMS-owned `public` schema only; platform-managed schemas (`auth.*`, `storage.*`, etc.) are captured via their own component mechanisms, not raw database export.

**Organizational:**
- U2 stays on a feature branch; no merge to `main` or production deployment until Launch gate.
- Real-data handling (even on a local compose stack) requires security review and owner sign-off at each gate.
- No production deployment or live write pause authorized in U2.

**Convention:**
- RED-GREEN-REFACTOR delivery (docs/development/agent-team.md).
- Fail-closed for missing components: a package is not offered unless all three components pass validation.
- Audit event: metadata-only (no captured content), 365-day retention (pending purge mechanism design).

## 3. Context and scope

**System context:**
- **Gateway:** Initiates backup jobs via admin API (`POST /backup`), manages job lifecycle, reports status.
- **Domain_Backup:** Job orchestrator, staging manager, cleaner, reconciler (U1 baseline extended for real data).
- **Domain_User:** Provides GoTrue service-role credentials for Auth API or direct database access.
- **Domain_Media:** Uses Storage API to enumerate buckets, objects, and retrieve bytes.
- **PostgreSQL:** Application database for My-CMS data and Auth/Storage schema access.
- **GoTrue:** Self-hosted identity service; exports user/identity records (not password hashes/MFA/sessions).
- **Storage:** Self-hosted object storage; exports objects, metadata and bucket policies.
- **Local filesystem:** Private directory for package storage (filesystem permissions enforced by host), not mounted or remote.

**External systems (out of scope for U2):**
- Cloud KMS, Vault, or other remote key services (no envelope encryption per owner decision).
- S3, GCS or other remote object storage (private local only).
- CI/CD pipeline execution (no Docker-backed tests in CI; local-only verification).
- Production/non-localhost deployment or use.

**Out of scope:**
- Restore execution (future intent).
- Encryption-at-rest (owner scope reduction).
- Scheduled backups (admin-initiated only).
- RPO/RTO targets (undecided).
- E2E browser testing (component tests only, E2E-ENV-01 open).

## 4. Solution strategy

**Chosen approach (Option 2 from option-generation with owner scope reduction):**
1. **Auth export:** Direct allowlisted SQL reads of `auth.users` and `auth.identities` in a single read-only `REPEATABLE READ` transaction, excluding password hashes, MFA factors, sessions and tokens.
2. **Storage export:** Hybrid approach combining Storage API (bucket enumeration, `list-v2` pagination, individual object GET) for bytes/metadata, plus direct PostgreSQL reads of `storage.buckets` and policies for complete metadata/policy capture.
3. **PostgreSQL export:** Application-owned data only (My-CMS `public` schema), captured via `pg_dump` with strict allowlist or SQL `COPY` projections, excluding platform-managed schemas.
4. **Write quiescence:** Coordinated fail-closed sequence: drain incoming requests, stop application writer tasks, acquire PostgreSQL relation locks on required My-CMS tables, pause GoTrue service writes, pause Storage service writes, capture data, release all locks/pauses in reverse order, monitor for safe release on every exit (timeout, error, cancellation, process crash).
5. **Package assembly:** ZIP archive in private local filesystem (owner scope reduction: unencrypted), versioned manifest/checksum, 30-day retention with automatic file deletion.
6. **Audit:** Metadata-only events (job ID, actor, timestamp, outcome), 365-day retention, immutability compatible with current append-only audit trigger.

**Rejected alternatives:**
- Raw `pg_dump` for Auth: cannot omit password hashes and secret columns per Q-11 exclusion requirement.
- API-only Auth export without identity enumeration: does not meet three-component completeness if bulk identity export is not proven.
- Uncoordinated snapshots: violates owner's write-quiescence policy (Q-10) and does not prevent cross-component skew.
- Partial components (omit Auth or Storage): violates acceptance criteria AC-002 (three-component requirement).

## 5. Building block view

### Containers
```
┌──────────────────────────────────────────┐
│            Gateway (REST API)            │  
│   POST /backup (create job)              │
│   GET /backup/{id} (poll status)         │
└─────────────┬──────────────────────────┘
              │ 
      ┌───────┴────────┐
      │                │
┌─────▼────────────┐  ┌─────▼─────────────┐
│  Domain_Backup   │  │  Job Lifecycle    │
│  Orchestrator    │  │  State Machine    │
│  - Capture       │  │  - red-tests      │
│  - Assembly      │  │  - build-verify   │
│  - Cleanup       │  │  - release        │
└─────┬────────────┘  └─────┬─────────────┘
      │                     │
      ├─────────────────────┤
      │                     │
┌─────▼────────┐  ┌────────▼────────┐
│ PostgreSQL   │  │  GoTrue/Auth    │
│ Exporter     │  │  Exporter (SQL  │
│ (SQL COPY /  │  │  or Admin API)  │
│ pg_dump)     │  │                 │
└─────┬────────┘  └────────┬────────┘
      │                    │
┌─────▼────────────────────▼────────┐
│      Storage API Exporter         │
│  - Bucket enumeration             │
│  - Object list-v2 (paginated)     │
│  - Per-object GET + SQL metadata  │
└─────┬─────────────────────────────┘
      │
┌─────▼────────────────────────────┐
│   Package Assembly                │
│   - ZIP archive (unencrypted)     │
│   - Manifest/checksum             │
│   - Local filesystem (30-day)     │
└──────────────────────────────────┘
```

### Components (within Domain_Backup)

| Component | Responsibility | Interface |
|-----------|---|---|
| **Write Quiescence Supervisor** | Coordinate pause/resume across PostgreSQL/GoTrue/Storage; enforce timeout; safe release on all exit paths (success, error, cancel, crash) | `quiesce(duration) → locked/timeout/failed`; `release(reason) → released/warning` |
| **PostgreSQL Exporter** | Stream My-CMS application data via allowlisted SQL COPY or pg_dump; fail closed if schema/version mismatch | `export_postgres(allowlist, snapshot_level) → cursor/bytes` |
| **GoTrue Exporter** | Enumerate users via Admin API or SQL, retrieve identities, enforce Auth field allowlist (no hashes/MFA/tokens) | `export_auth(allowlist, page_size) → stream/users+identities` |
| **Storage Exporter** | Enumerate buckets, list objects with cursor pagination, download per-object bytes, capture SQL metadata/policies | `export_storage(bucket_filter, include_policies) → stream/bytes+metadata` |
| **Package Assembler** | Combine three export streams into versioned ZIP, write checksum/manifest, publish only if all components complete | `assemble(postgres_stream, auth_stream, storage_stream) → package_path/checksum` |
| **Cleaner** | Delete staging on success, reconcile orphans on crash, enforce 30-day package expiry | `cleanup(job_id, reason) → success/warning` |
| **Reconciler** | On startup, detect stranded staging/incomplete packages, quarantine or resume based on safety rules | `reconcile() → recovered_jobs/orphans_quarantined` |

### Responsibilities summary
- **Fail-closed on any component:** If Auth export incomplete or Storage enumeration fails, the package is not offered.
- **All-writer quiescence:** Coordinated pause across PostgreSQL writes (relation locks), GoTrue service pause, Storage service pause.
- **Bounded staging:** Real-data staging bounds to be measured and approved before Develop (Q-18); U1 synthetic bounds do not apply.
- **Credential safety:** Credentials reach exporter code only; no package/audit/log leakage (verified by canary test extension of U1 approach).
- **Fault tolerance:** Crash during capture, assembly, or cleanup is detected and reconciled; no job left non-terminal.

## 6. Runtime view

### Main scenario: Successful backup

```
1. User requests backup via admin API
   → Gateway validates authorization, creates job record
   
2. Domain_Backup.Orchestrator starts job
   → Activate quiescence supervisor (target <30s downtime)
   
3. Quiescence supervisor acquires locks
   → Pause My-CMS application writes (relation locks on required tables)
   → Pause GoTrue service (stop / health check until released)
   → Pause Storage service (stop / health check until released)
   → Confirm all writes paused (canary writes fail safely)
   
4. Parallel/serial exporters run under lock
   → PostgreSQL exporter: SELECT from allowlisted tables, stream bytes
   → GoTrue exporter: SQL select from auth.users/identities or Admin API pages
   → Storage exporter: Bucket enum → list-v2 → per-object GET + SQL metadata
   
5. Exporters complete, streams closed
   → Domain_Backup.Assembler combines streams
   → Assembler writes versioned ZIP, checksum, manifest
   → Publishes package (atomic move to final location) only if all 3 components present
   
6. Quiescence supervisor releases locks
   → Release Storage service (start)
   → Release GoTrue service (start)
   → Release My-CMS application write pause
   → Confirm writers resumed (canary writes succeed)
   
7. Cleaner removes staging
   → Delete temporary capture files
   → Update job status: completed
   
8. User retrieves package via admin API
   → Gateway enforces authorization (admin-only)
   → Returns package path, checksum, metadata
```

### Failure scenario: Storage enumeration fails

```
1. Write quiescence acquired
2. PostgreSQL and Auth export complete successfully
3. Storage exporter hits error (e.g., API timeout, permissions failure)
   → Exporter returns error
4. Assembler detects missing Storage stream
   → Rejects package (incomplete; three-component requirement)
   → Returns error to job state machine
5. Quiescence supervisor releases locks (safe release on error)
6. Cleaner quarantines staging (may preserve for diagnostics)
7. Job status: failed
   → User sees reason: "Storage export incomplete; check Storage service"
8. No package offered
```

## 7. Deployment view

**Environments:**
- **Local development:** Docker Compose stack (PostgreSQL 15.14.1.132, GoTrue v2.179.0, Storage v1.60.2). Localhost binding only.
- **Production (future):** Self-hosted Kubernetes or VMs, same pinned versions. Not deployed in U2.

**Runtime nodes:**
- **Gateway Pod/Process:** Runs admin API, job creation/status, package retrieval.
- **PostgreSQL instance:** Shared with application; supports backup exporter role (read-only on required tables) and quiescence coordinator (relation lock acquire/release).
- **GoTrue container:** Self-hosted service, configured to respond to external pause/resume signals (service control, health checks).
- **Storage container:** Self-hosted service, configured to respond to external pause/resume signals.
- **Local storage node:** Filesystem with private permissions (mode 0700 or equivalent) for package archive.
- **Audit log store:** Append-only database table (U1 trigger-based) or immutable log file.

**Deployment constraints:**
- Backup exporter processes must colocate with PostgreSQL, GoTrue, Storage for low-latency pause coordination and direct database/API access.
- Local package storage requires sufficient disk capacity for real-data size + 30-day retention (bounds TBD).
- Quiescence supervisor must have sufficient privilege (PostgreSQL LOCK permissions, service control, file system access) but not superuser.

## 8. Cross-cutting concepts

### Security
See threat-model.md. Key points:
- Credential handling: secrets never leak into logs, errors, audit events, or packages (enforced via canary test extension of U1).
- Access control: backup operations are admin-only; package retrieval is authorized-admin-only.
- Filesystem permissions: local package storage uses owner-only mode (0700) on host.
- Write quiescence: coordinated pause prevents unauthorized writes during capture.

### Data
- **Captured:** PostgreSQL application-owned `public` schema; Auth user/identity records (excluding hashes/MFA/tokens); Storage objects, metadata, bucket policies.
- **Excluded:** Password hashes, MFA factors/secrets, active sessions/refresh tokens, platform-managed database schemas (Auth/Storage schema management remains a service responsibility).
- **Privacy disclosure:** Package metadata explicitly states that password hashes, MFA enrollment, and active sessions are not preserved; password recovery/reset and MFA re-enrollment will be required after future restore.

### Observability
- **Metrics:** Per-component capture duration, total job duration, bytes per component, staging utilization, write-outage actual duration, package size, object count.
- **Audit:** Metadata-only events: job ID, actor (admin user ID), timestamp, operation (create, complete, fail), reason code, package digest (no captured content, no secrets).
- **Logs:** Job state transitions, component error reasons, quiescence entry/exit, staging cleanup outcome (never credentials or package paths in logs).
- **Alerting:** Job failure, staging full, write-outage timeout, reconciliation detected stranded state.

### Configuration
- `BACKUP_STORAGE_ROOT`: Local filesystem path for package archive (private directory).
- `BACKUP_PACKAGE_RETENTION_DAYS`: 30 (owner decision 2026-11-29).
- `BACKUP_AUDIT_RETENTION_DAYS`: 365 (owner decision 2026-11-29).
- `BACKUP_QUIESCENCE_TIMEOUT_SECONDS`: <30 (owner decision 2026-11-29); exact value TBD after real-data benchmark.
- `BACKUP_JOB_DEADLINE_SECONDS`: TBD after real-data measurement.
- `BACKUP_STAGING_MAX_BYTES`: TBD after real-data measurement (Q-18).
- `BACKUP_COMPONENTS_REQUIRED`: ["postgres", "auth", "storage"] (fail-closed if any missing).
- Configuration is explicit and fail-closed; no silent defaults. Missing required keys cause job startup failure.

## 9. Architecture decisions

- **AD-001 — Write quiescence across three services** — *Accepted* — Coordinated pause (PostgreSQL relation locks, GoTrue/Storage service stop) rather than uncoordinated snapshots. See decision-record.md.
- **AD-002 — Auth export via allowlisted SQL** — *Accepted* — Direct database reads (`auth.users`, `auth.identities`) with explicit column projections to enforce credential exclusions, rather than raw `pg_dump` or API-only pagination. See decision-record.md.
- **AD-003 — Storage export via hybrid API + SQL** — *Accepted* — Combine Storage API (bucket enum, list-v2, object GET) with direct SQL reads of policies and metadata for completeness. See decision-record.md.
- **AD-004 — Unencrypted local package storage** — *Accepted* — Owner scope reduction 2026-11-29 (drop envelope encryption); packages on private local filesystem with 30-day retention and file deletion. See decision-record.md.
- **AD-005 — Fail-closed on missing components** — *Accepted* — Package is not offered unless all three components (PostgreSQL, Auth, Storage) are complete; partial backups are rejected. See decision-record.md.
- **AD-006 — Metadata-only audit with 365-day retention** — *Accepted* — Audit logs capture job metadata only (no content), with separate 30-day package byte retention. See decision-record.md.

## 10. Quality requirements

See quality-requirements.md. Summary:
- **Performance:** Job deadline and per-component capture durations TBD; representative dataset measurement required (Q-18).
- **Availability:** Backup failure does not abort the application; failed jobs report failure safely.
- **Privacy:** Zero-leakage of credentials/secrets into logs/audit/bundles; excluded credential disclosure in package metadata.
- **Consistency:** Cross-component write quiescence enforced; no claim of point-in-time without proof.
- **Operability:** Fail-closed configuration; observable job/component state; safe reason codes.

## 11. Risks and technical debt

### Risks specific to this direction
- **Write quiescence all-service completion:** No single pause mechanism covers all writers across PostgreSQL (application + system), GoTrue, and Storage simultaneously. Partial pause or skipped writers violate the design and must fail closed.
- **Storage enumeration completeness:** No benchmark of list-v2 pagination speed or cursor stability on representative object counts.
- **Package retention deletion:** File system deletion alone may be insufficient for sensitive data compliance; purge recovery must be tested.
- **Future restore semantics:** Auth row re-insertion may conflict with GoTrue migrations/service expectations; restore contract must be defined in U2 but tested in a separate restore intent.

### Residual risks from Analyze (carried forward)
- **Q-04/Q-15:** Auth export mechanism feasibility unproven on live pinned GoTrue.
- **Q-16:** Storage completeness and metadata/policy capture unproven at representative scale.
- **Q-10:** All-writer quiescence safe release on all exit paths (timeout, cancel, crash) not yet tested.
- **Q-11:** Audit purge mechanism incompatible with current append-only trigger; design and test required.
- **Q-18:** Representative dataset size and performance targets not measured.

### Technical debt
- U1's audit append-only trigger must be revisited for 365-day purge behavior (may require schema change or separate audit archive).
- CI does not run Docker-backed or web tests (RK-09 carry-forward); local verification only until CI is extended.
- E2E browser testing coverage not yet chosen (E2E-ENV-01).

## 12. Glossary

| Term | Definition |
|------|-----------|
| **Write quiescence** | Coordinated state in which all relevant application, Auth, and Storage writers are paused, permitting a point-in-time capture across all three components. |
| **Fail-closed** | Design principle: missing or incomplete component → package not offered; never partial backup. |
| **Three-component requirement** | Mandatory capture of PostgreSQL application data, Auth user/identity records, and Storage objects/metadata; absence of any component means no package. |
| **Allowlist** | Explicit list of database columns, tables, and fields permitted in an export; default deny for sensitive columns (hashes, tokens, MFA). |
| **Metadata-only audit** | Audit events record job ID, actor, timestamp, operation, outcome reason; not captured content, not secrets. |
| **Package manifest** | Versioned metadata included in a U2 package documenting export scope, schema version, component inventories, checksums, and future-restore contract. |
