# Work units — U2 real-data backup

**Status:** Draft for implementation-design; six logical units at the project's default split threshold. Units describe planned scope only. No test or implementation is claimed complete. Work only on synthetic disposable data until the separate security/privacy approval for plaintext real-data packages and all required feasibility evidence exist.

## Dependency graph

```mermaid
flowchart TD
  WU01 --> WU02
  WU01 --> WU03
  WU01 --> WU04
  WU02 --> WU04
  WU03 --> WU04
  WU02 --> WU05
  WU03 --> WU05
  WU04 --> WU05
  WU05 --> WU06
```

Text fallback: WU-01 establishes common safety, config, quiescence and stream contracts. WU-02 and WU-03 consume those for PostgreSQL/Auth and Storage independently. WU-04 waits for both component stream contracts and the shared foundation. WU-05 integrates exporters and package into job/API/UI behavior. WU-06 adds retention/reconciliation and runs final fault, E2E and timing evidence.

## WU-01 — Capture safety foundation and quiescence
- **Stories:** US-001, US-002, US-004, US-005
- **Criteria:** AC-001, AC-002, AC-005, AC-006
- **Goal:** Introduce explicit fail-closed real-capture capability/configuration and a job-scoped writer-quiescence supervisor with observable proof, safe release and recovery contract.
- **Likely files:** `apps/api/domain_backup/src/domain/{config,status,error}.rs`; new `ports/quiescence.rs`, `ports/export.rs`, and matching `lifecycle`/`infra` modules; `service.rs`; gateway wiring/config in `apps/api/gateway/src/main.rs`; tests and disposable-stack support. Keep real capture disabled by default.
- **IDs:** FN-001, FN-002; IF-005, IF-006; CFG-001, CFG-002, CFG-003, CFG-004, CFG-005, CFG-006, CFG-007; TS-001, TS-002, TS-003.
- **Tests:** TS-001 config/version/root fail-closed; TS-002 writer inventory and write-fence proof while exporter reads remain available; TS-003 timeout/cancel/partial acquire/release/process crash/watchdog recovery matrix.
- **Depends on:** none.
- **Done when:** no real-data mode without explicit enablement; all finite bounds validated; pinned versions and source schema checks fail closed; writer inventory is documented and every writer is fenced in the isolated synthetic stack; safe release and crash recovery proven; the full measured write outage remains strictly `<30s` on the agreed representative synthetic profile. If any writer, required read path, or timing cannot be proved, stop and ask owner; do not substitute skewed capture.

## WU-02 — PostgreSQL application and GoTrue/Auth export
- **Stories:** US-002, US-003, US-004, US-005
- **Criteria:** AC-002, AC-003, AC-005, AC-006
- **Goal:** Stream only the reviewed My-CMS-owned application relations and allowed user/identity fields from the pinned PostgreSQL/GoTrue schema using a read-only coherent snapshot.
- **Likely files:** new backup-owned `capture/postgres*` and `capture/auth*` adapters, tested inventories/serializers and integration fixtures; migrations if package/job component evidence schema needs change. Do not reuse `domain_user`'s lossy `AppUserModel`.
- **IDs:** FN-003, FN-004; IF-004; TS-004, TS-005, TS-006, TS-007.
- **Tests:** exact relation and column allowlists; no platform schema in application stream; Auth projections and canary exclusion; read-only REPEATABLE READ snapshot; complete synthetic row reconciliation; role grant matrix and schema drift.
- **Depends on:** WU-01.
- **Done when:** pinned disposable Postgres 15/GoTrue v2.179.0 tests show complete synthetic application and user/identity rows under the reviewed least-privilege role; schema/grant mismatch fails closed; Auth password hash, token, MFA, session and refresh state never enters any output; no `SELECT *`, whole-database Auth dump, credentials in logs, or real data used.

## WU-03 — Supabase Storage object and metadata exporter
- **Stories:** US-002, US-003, US-004, US-005
- **Criteria:** AC-002, AC-003, AC-005, AC-006
- **Goal:** Capture all bucket/object bytes plus bucket/object metadata and applicable RLS policies through the approved Storage API + SQL hybrid path.
- **Likely files:** new backup-owned Storage client and exporter under `apps/api/domain_backup/src/{capture,infra}`; isolated wiremock and pinned Compose/testcontainer fixtures. Avoid changes that make existing media downloads buffer even more data.
- **IDs:** FN-005; IF-005; TS-008, TS-009, TS-010, TS-011.
- **Tests:** all-bucket enumeration; list-v2 cursor exhaustion/no gaps/duplicates; bounded concurrency and byte streaming; per-object GET integrity; SQL catalog/policy inventory; failure and mismatch injection.
- **Depends on:** WU-01.
- **Done when:** exact pinned Storage v1.60.2 disposable fixtures reconcile every bucket, API object, SQL metadata/policy and byte; HTTP body is streamed rather than collected as one `Vec`; any missing page/object/metadata/policy or limit failure invalidates Storage and the entire backup; no secrets/raw upstream bodies reach diagnostics.

## WU-04 — Versioned ZIP manifest and atomic local package store
- **Stories:** US-002, US-003, US-004, US-006
- **Criteria:** AC-002, AC-003, AC-005, AC-007
- **Goal:** Create a complete-only unencrypted ZIP package with a future-consumer manifest and integrity verification in a private local package store.
- **Likely files:** new `package/manifest.rs`, ZIP writer/verifier and `PackageStore` port/filesystem adapter under `domain_backup`; package inventory migration/entity if required; test-only temp roots.
- **IDs:** FN-006; IF-007; TS-012, TS-013, TS-014, TS-015.
- **Tests:** manifest v1 schema/exclusion disclosure; path traversal/absolute/duplicate/member attacks; per-entry and archive digest; corruption/read-back; crash/disk/fsync/rename failures; atomic publish and orphan reconcile.
- **Depends on:** WU-01, WU-02, WU-03.
- **Done when:** only exactly inventoried verified members can publish; member and archive hashes/sizes match; private same-filesystem staging uses generated names and restrictive modes; only atomic rename exposes a complete package; any failure leaves no retrievable package. Package is unencrypted and no signature/authenticity claim is made.

## WU-05 — Full-job orchestration, API/UI and authorized retrieval
- **Stories:** US-001, US-002, US-003, US-004, US-005, US-006
- **Criteria:** AC-001, AC-002, AC-003, AC-004, AC-005, AC-006, AC-007
- **Goal:** Integrate quiescence, three component exporters and verified package into the durable job lifecycle; add safe component status and admin-only download while retaining U1 guards.
- **Likely files:** `domain_backup/src/{lifecycle/worker.rs,ports/capture.rs,handlers/http.rs,handlers/job_response.rs,domain/state_machine.rs,service.rs,migrations/**}`; gateway composition if required; `apps/web/src/domains/backup.ts` and `/admin/backup` components/tests.
- **IDs:** FN-007, FN-008, FN-010; IF-001, IF-002, IF-003, IF-008; TS-016, TS-017, TS-018.
- **Tests:** strict job acceptance, all-component state transitions, U1 synthetic-status guard, complete verified download and safe denial matrix, audit atomicity, canary scan, UI truthful state and credential-discontinuity notice.
- **Depends on:** WU-02, WU-03, WU-04.
- **Done when:** `backup_full` reaches success/download only after all three verified, fence release, atomic publish and durable audit; every partial/error/cancel path fails and returns no bytes; `backup_db_slice` cannot succeed; package endpoint is admin/resource checked and returns only exact complete unexpired archive; restore/upload/preflight remain denied; no raw path/content/secret leaks.

## WU-06 — Retention, reconciliation and release-candidate evidence
- **Stories:** US-002, US-003, US-004, US-005
- **Criteria:** AC-002, AC-003, AC-004, AC-005, AC-006, AC-007
- **Goal:** Prove crash cleanup, 30-day package expiration, 365-day metadata-audit retention and complete E2E/fault/performance/regression behavior; update documentation.
- **Likely files:** `domain_backup` package inventory/reconciler/sweeper/retention migration and tests; `docs/features/backup-restore.md`, `docs/architecture/software-architecture.md`, and operator/config docs as required. Preserve U1 append-only guards.
- **IDs:** FN-009; IF-008; CFG-008, CFG-009; TS-019, TS-020, TS-021, TS-022, TS-023.
- **Tests:** expiry boundary and retry; restricted audit purge function permissions and atomicity; disposable stack full E2E; failure injection at each capture/publish/release/commit point; measured `<30s` outage; Rust normal+ignored and Admin baseline regression.
- **Depends on:** WU-05.
- **Done when:** expired packages are unavailable and cleanup/reconciliation is observable; audit purge can affect only eligible >365-day rows through the restricted fixed-purpose function, with direct mutation denied and atomic audit; any trigger/grant ambiguity parks the unit; E2E and every fault path are evidenced; exact timing and resource measurements reported without invented targets; no new regression; documentation explicitly states plaintext package and lost credential continuity; no restore/merge/deploy claim.

## Work-unit sizing note

Six units equal the default split threshold. The full intent crosses multiple high-risk components and the feasibility gates may be substantial; implementation-design should ask the owner to split the scope if WU-01, WU-02/03 or WU-05 cannot remain independently reviewable. No extra unit is created here. A failed feasibility gate is a stop/owner-decision, not justification to inflate this graph or silently relax consistency.
