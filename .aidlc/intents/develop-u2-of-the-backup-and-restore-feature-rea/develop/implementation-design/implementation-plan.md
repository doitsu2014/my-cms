# Implementation plan — U2 real-data backup

**Status:** Draft for Develop / implementation-design; pending stage verification and handoff. This is a plan, not evidence that export paths, quiescence, timing, or package lifecycle work.

## 1. Purpose, provenance, and boundary

Translate the approved U2 direction into six bounded implementation slices and verifiable interfaces. Sources: current intent acceptance criteria/user stories; Ideate `recommended-direction.md`, `decision-record.md`, `scope-boundary.md`, `architecture-design.md`, and `threat-model.md`; existing U1 knowledge record; `PROJECT.md`; source code under `apps/api/domain_backup`, `domain_media`, `domain_user`, and `gateway`.

**Approved direction:** all three components are mandatory: PostgreSQL application data, GoTrue/Auth users and identities, and Supabase Storage objects plus metadata/policies. Auth uses explicit allowlisted SQL against `auth.users` and `auth.identities`, pinned to GoTrue v2.179.0. Storage uses bucket enumeration, cursor-paged list-v2, and per-object GET plus SQL metadata/policy capture. Capture is fail-closed under coordinated all-writer quiescence. The accepted write-outage ceiling is strictly less than 30 seconds. Packages are unencrypted ZIPs in a private local filesystem directory; include a versioned future-restore manifest. Exclude password hashes, MFA factors/secrets and active sessions/tokens; disclose lost credential continuity and required password reset/MFA re-enrollment. No restore execution in U2.

**Safety boundary inherited from the approved Ideate artifacts:** feasibility evidence must come from an isolated disposable pinned-version stack and synthetic fixtures. No live/production pause, real-user data, credentials, real-data package persistence, merge, or deployment is authorized by this plan. The private plaintext package risk requires explicit security/privacy acceptance before enabling real-data capture. `BACKUP_REAL_DATA_ENABLED` therefore defaults false and is a fail-closed release control; tests use synthetic fixtures and injected dependencies. A later written approval and successful evidence are required before any real-data capture is enabled.

**Not assumed:** that the current writer inventory is complete; that GoTrue/Auth grants, Storage pagination, or object GETs work under the required roles; that the supervisor can pause every writer and recover after process death; that the full capture fits under 30 seconds; or that any package is restorable. Source research is not runtime proof.

## 2. Existing code and bounded implementation strategy

U1 is in `apps/api/domain_backup`: `CaptureAdapter` currently has only `FixtureCaptureAdapter`; the worker always finishes `incomplete`; U1 job schema marks jobs synthetic and protects the `backup_db_slice` operation from success; the download route always denies. Build on its durable job/audit/lifecycle patterns, but do not weaken U1's guards. Add a distinct `backup_full` operation and preserve the U1 `backup_db_slice` invariants in code, DB constraints, and wire projection.

Existing `domain_media/src/handlers/supabase_storage.rs` buffers downloads into `Vec<u8>` and uses offset pagination; existing `domain_user/src/handlers/supabase_admin_client.rs` returns a lossy UI user model. Do not reuse those methods as the capture path. Add backup-owned streaming adapters using the pinned Storage v1.60.2 and GoTrue v2.179.0 contracts, with injected test clients and no credentials in adapter diagnostics. Gateway stays a composition root. The admin UI can reuse U1 job/status patterns, but its new download action calls only the authorized package endpoint.

The exact My-CMS relation/object inventory must be reviewed against the current migrations/entities before export code is written. Exclude Supabase-managed schemas from the application export; capture Auth and Storage only through their component-specific adapters. Record the supported PostgreSQL 15 version, GoTrue v2.179.0, and Storage v1.60.2 boundary; schema/version mismatch fails closed. Do not use a whole-database dump or `SELECT *` for Auth/Storage.

## 3. Logical work-unit breakdown

The Develop graph permits at most six units before the default split threshold. The following six are logical vertical slices, not a commitment that current technical unknowns are solved. Several are substantial; if the detailed source inventory or the verification gate makes any slice independently too large, stop and ask the owner to split/rework before implementation rather than adding units silently.

1. **WU-01 — Capture safety foundation and quiescence.** Add fail-closed U2 configuration, explicit capture/package contracts and service-version guard, reviewed writer/relation inventory, and a `WriteQuiescence` supervisor interface/adapter. Prove on a disposable synthetic stack that every relevant My-CMS, GoTrue, Storage, direct DB and filesystem writer is fenced while read paths required for export remain available. Prove release on success, error, timeout, cancellation and supervisor/process crash, and measure the complete write-outage window. Do not capture real data. If a writer cannot be inventoried/fenced, or the dataset capture cannot meet the strict <30-second ceiling, stop and return to the owner; never fall back to skewed capture.
2. **WU-02 — PostgreSQL application and GoTrue/Auth exporters.** Add a reviewed allowlist for My-CMS-owned public relations and required schema objects. Add the pinned GoTrue v2.179.0 read-only `REPEATABLE READ` Auth exporter with explicit column projections for `auth.users` and `auth.identities`, vetted metadata JSON, and denied access to excluded secrets/tables. Capture app and Auth rows from a coherent read-only database snapshot. Validate least-privilege grants, exact schema, row completeness, and exclusion canaries on the disposable stack. This unit does not widen the DB export to platform schemas.
3. **WU-03 — Supabase Storage object and metadata exporter.** Add backup-owned bucket enumeration, complete list-v2 cursor traversal, per-object streaming GET, and a SQL snapshot of required bucket/object metadata and RLS policy definitions (`pg_policies` plus the pinned Storage catalog inventory). Reconcile API paths/object IDs/counts/bytes against SQL metadata. Fail the whole component on a page gap/duplicate, inaccessible object, policy/schema mismatch, or byte mismatch. Do not buffer complete objects or package contents in memory.
4. **WU-04 — ZIP package, manifest, and atomic local store.** Stream component records into a private package staging area and ZIP. Define the v1 manifest, file/member inventory, SHA-256 checksums, source-version/schema inventory, verified consistency evidence, and Auth credential-exclusion/continuity disclosure. Reject unsafe/duplicate archive member names. Reopen and verify every member and final archive before atomically publishing within the same filesystem; only complete artifacts can enter the published package namespace. Use restrictive directory/file modes and opaque generated filenames; packages remain plaintext by owner decision.
5. **WU-05 — Real-job orchestration, API/UI and authorized retrieval.** Add `backup_full` job transitions while preserving U1 synthetic-only invariants. Coordinate the supervisor and all three exporters; do not publish or report `succeeded` until every component, manifest, archive verification, quiescence release and required audit commit pass. Add component progress/outcomes, safe errors, admin-only download of only a complete verified unexpired package, and the corresponding admin UI state/action. Keep upload, preflight and restore denied. If a component or release/audit step fails, fail the job and expose no package.
6. **WU-06 — Retention, reconciliation, failure matrix, and release evidence.** Add durable package inventory, crash/orphan cleanup, 30-day package expiry, and metadata-only 365-day audit expiry without weakening ordinary append-only audit protections. The proposed audit-purge contract is a tightly scoped database function owned by a non-login retention role; the trigger continues to reject direct UPDATE/DELETE, and the function can purge only rows older than the approved cutoff after writing its audit event in the same transaction. Validate grants and trigger behavior; if this cannot be proven safely, park for owner/design review rather than bypassing the trigger. Run full disposable-stack E2E, fault injection, representative synthetic benchmark against the strict <30-second outage ceiling, baseline/regression suites, and update feature/architecture/operator docs. No real-data or production release claim.

### Dependency graph

```text
WU-01 ──┬──> WU-02 ──┐
        ├──> WU-03 ──┼──> WU-04 ──┐
        └────────────> WU-04       ├──> WU-05 ──> WU-06
                    WU-02/03 ──────┘
```

Precise edges in `work-units.json`: WU-02, WU-03, WU-04 depend on WU-01; WU-04 also depends on WU-02 and WU-03 because it consumes their stream/file contracts; WU-05 depends on WU-02, WU-03, and WU-04; WU-06 depends on WU-05. No parallel work is assumed by this plan. Quiescence and exporters cannot be independently released into the running job without the shared contract from WU-01.

## 4. Estimates

Planning estimates only, in person-days for one experienced Rust/backend engineer plus focused security/operations review; uncertainty is high because the writer inventory and all-writer pause are unproven. They exclude restore, production deployment, migration of non-U2 services, and time waiting for human decisions.

| Category | Estimate | Basis / uncertainty |
|---|---:|---|
| Capture contracts, configuration, writer inventory, quiescence supervisor | 6–10 days | Highest uncertainty; Compose/service control and crash-safe release mechanism are not evidenced. |
| PostgreSQL application + Auth export | 4–7 days | Explicit schema/grant compatibility, row serializers, canaries and disposable pinned GoTrue validation. |
| Storage enumeration, SQL metadata/policies, streaming object transfer | 5–8 days | Per-object API throughput, cursor correctness and cross-reconciliation dominate uncertainty. |
| ZIP, manifest, checksums, safe filesystem publication | 4–7 days | Streaming ZIP and fsync/rename/reconcile behavior; plaintext file controls. |
| Job orchestration, REST/UI, authorization and status | 5–8 days | U1 reuse reduces base work; new job operation, success/download contract and state/migration compatibility remain. |
| Retention/audit purge, fault injection, E2E, benchmark and docs | 7–12 days | Audit trigger compatibility, crash cases and proving <30 seconds are major unknowns. |
| **Total** | **31–52 days** | Conditional estimate; if WU-01 proves quiescence or timing infeasible, stop early and re-scope rather than spend remaining estimate. |

No package size, object-count, job-duration, or concurrency target is invented. Those must be finite, explicit configuration values derived from synthetic representative benchmarks and owner-approved before the real-data capability can be enabled. The sub-30-second write-outage ceiling is the only numeric availability bound approved here.

## 5. Gates, risks, and rollback posture

- **Before real-data enablement:** disposable pinned-version proof for every component; complete writer inventory; successful quiescence/release fault matrix; measured representative capture <30 seconds; bounded streaming/memory/disk tests; local package access and plaintext-risk controls; package and audit retention proof; explicit security/privacy acceptance of unencrypted local packages. Keep `BACKUP_REAL_DATA_ENABLED=false` unless all evidence and approval are recorded.
- **All-or-none invariant:** on every failure the package is not marked available or downloadable. A temporary archive left by crash is untrusted/quarantined and reconciled; only a verified final package referenced by an audited successful job is retrievable.
- **Consistency invariant:** no package says point-in-time unless the verified supervisor held the complete all-writer fence across the capture interval. If any writer reopens unexpectedly, invalidate the job/package.
- **Rollback:** feature remains off by default; revert code/migration on the feature branch only after disabling admissions and preserving audit/package inventory. Never delete or reset backup records as a rollback shortcut. No merge/deploy is authorized by this plan.
- **Known unresolved feasibility:** current U1 audit trigger rejects deletion; current Storage adapter buffers object bodies and offset-pages; U1 public schema/status guards intentionally prohibit success for synthetic jobs; no all-writer supervisor or measured <30-second full export exists. These are explicit plan tasks, not completed controls.
