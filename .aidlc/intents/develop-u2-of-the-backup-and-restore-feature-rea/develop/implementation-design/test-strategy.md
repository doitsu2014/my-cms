# Test strategy — U2 real-data backup

**Status:** Draft for implementation-design. Tests listed are planned, not run. No credentials or real user data are required; all component integration/E2E data is synthetic in a disposable pinned-version stack. Preserve current U1 regression and baseline distinctions.

## 1. Levels

### Unit
- **Applies:** yes. Rust unit tests in `apps/api/domain_backup` cover config fail-closed behavior, version/schema guards, closed component states/reason codes, Auth projections and JSON minimization, cursor/page state machine, opaque archive naming, manifest validation, digest/member verification, job transition constraints, and retention cutoff logic.
- **Tools:** built-in Rust test framework, fake clock, injected capture/supervisor/filesystem fault adapters, wiremock HTTP clients, ZIP reader/writer test helpers.

### Integration
- **Applies:** yes. Run against PostgreSQL 15 testcontainers for least-privilege grants, explicit relation inventory, read-only REPEATABLE READ snapshot, migration/state constraints, package metadata/audit transactions, and restricted audit-retention function. Use isolated Compose/testcontainers for exact GoTrue v2.179.0 and Storage v1.60.2 API/schema behavior with synthetic users/identities/buckets/objects. Never point tests at a developer's configured/local production data.
- **Tools:** existing `testcontainers` and `testcontainers-modules` in `domain_backup`; disposable Compose project or pinned container fixtures; `wiremock` for deterministic HTTP failures; temporary isolated package roots.

### End to end
- **Applies:** yes. Start disposable PostgreSQL + GoTrue + Storage + API worker and test-only private filesystem root. Create a job with synthetic rows, identities, object bytes, bucket/policy metadata; verify job state, exact package manifest/members/digests, Auth exclusions, admin-only download, and denied restore/upload/preflight. Cross-check downloaded ZIP against expected synthetic fixtures.
- **Tools:** Rust/Axum integration harness and testcontainers/Compose, `curl` or HTTP client tests only within the test fixture; browser UI component tests in Vitest. Browser E2E environment is not approved/required for this implementation design; don't claim browser E2E evidence unless an environment is selected.

### Performance / availability
- **Applies:** yes. Measure capture bytes, object count, component duration, peak RSS, temporary-disk high-water, and quiescence time on a reproducible synthetic representative dataset. Acceptance: the complete write-outage window is strictly `<30s`; any run at or above 30s fails and prevents capability enablement. No dataset size/deadline/throughput target is invented; finite caps must be selected from measurements and owner-approved. Keep benchmark separate from unit-test timing.

### Security
- **Applies:** yes, blocking. Test configured source allowlist, least-privilege role grants, Auth forbidden fields/tables and metadata filtering, secret canary absence in logs/errors/audit/traces/metrics/browser bundle, no data in telemetry, no paths/credentials in API, archive traversal/duplicate/symlink/bomb protections, filesystem private modes/ownership/symlink rejection, crash staging cleanup, admin-only exact-package retrieval, package expiry, and restricted audit purge grants. Explicitly inspect plaintext package controls and require written security/privacy acceptance before any real-data enablement.

## 2. Test inventory and criterion mapping

| Test | Criterion | Function | Level | Planned evidence |
|---|---|---|---|---|
| TS-001 | AC-001, AC-005, AC-006 | FN-001 | unit/integration | Missing/invalid capability config, unsupported pinned version/schema, unsafe root all leave real capture disabled; default false. |
| TS-002 | AC-006, AC-002 | FN-002 | integration | Every inventoried app/Auth/Storage/direct DB/volume writer is demonstrably fenced while export read paths remain available; a write probe cannot commit. |
| TS-003 | AC-006, AC-002 | FN-002 | integration/failure injection | Timeout, acquisition partial failure, cancellation, task abort/process death and recovery path release or visibly degrade; no package/result success. |
| TS-004 | AC-002, AC-003, AC-006 | FN-003 | unit/integration | Exact application relation/column allowlist and dependencies captured; platform schemas excluded; unknown/missing schema relation fails closed. |
| TS-005 | AC-002, AC-005 | FN-004 | unit/security | Exact Auth projections and vetted JSON filtering exclude password hashes, tokens, factors, sessions, refresh tokens and active session state; forbidden canary never appears. |
| TS-006 | AC-002, AC-006 | FN-003/FN-004 | integration | PostgreSQL + Auth exports use one read-only REPEATABLE READ snapshot; deterministic concurrent synthetic writes are fenced; counts equal source inventory. |
| TS-007 | AC-005, AC-006 | FN-003/FN-004 | integration/security | Disposable role has only reviewed SELECT access; unauthorized table/column/write attempts are denied; no superuser/service-role fallback. |
| TS-008 | AC-002, AC-003, AC-006 | FN-005 | unit/integration | All buckets and list-v2 cursor pages traversed exactly once; boundary/empty/last-page cases; duplicates, missing cursor and repeated cursor fail. |
| TS-009 | AC-002, AC-003, AC-005 | FN-005 | integration | Per-object authenticated GET streams bytes directly to sink; hash and length equal synthetic source; response failure/truncation cancels component; memory remains bounded. |
| TS-010 | AC-002, AC-003, AC-006 | FN-005 | integration | SQL bucket/object metadata and relevant RLS policies use pinned schema; every API object maps to one metadata row; mismatch/missing policy query fails. |
| TS-011 | AC-002, AC-003, AC-006 | FN-005 | failure injection | Any bucket/list/object/SQL/permission/deadline/object-count/byte-cap error marks Storage incomplete and prevents publication. |
| TS-012 | AC-002, AC-003, AC-005, AC-007 | FN-006 | unit | Manifest v1 schema, component inventories, source version, checksums, consistency evidence, Auth exclusion notice and restore=false validate; unknown versions reject. |
| TS-013 | AC-003, AC-005 | FN-006 | unit/security | ZIP member names are canonical relative names; traversal, absolute paths, duplicates, symlinks, unexpected extra members and unsafe object names reject. |
| TS-014 | AC-003 | FN-006 | unit/integration | Read-back validates every member size/hash and manifest inventory; altered/truncated/extra/corrupt ZIP fails; archive digest is separately calculated. |
| TS-015 | AC-002, AC-003, AC-006 | FN-006/FN-007 | integration/failure injection | Atomic same-filesystem publication only after full verification and safe writer release; disk-full/fsync/rename/crash/audit failure exposes no package; reconcile removes/quarantines orphan. |
| TS-016 | AC-002, AC-003, AC-006 | FN-007 | unit/integration | Only all three `verified` plus release/audit/publish can produce `backup_full:succeeded`; each missing/failed component leaves failed job and no downloadable package; U1 remains never-success. |
| TS-017 | AC-001, AC-004, AC-005, AC-007 | FN-008 | API integration | Admin retrieves exact package only for complete/unexpired job; unauthenticated/non-admin/foreign/incomplete/corrupt/expired requests are safely refused; restore routes remain 403; no local path. |
| TS-018 | AC-002, AC-005 | FN-010 | security | Canary search of capture logs, errors, audit, tracing, metrics and web bundle finds no service/database keys, passwords, token, forbidden Auth fields, raw rows or object bytes. |
| TS-019 | AC-005, AC-006 | FN-009 | integration | At 30-day cutoff package becomes unavailable and file is removed; transient cleanup failure is visible/retried and never leaves an expired retrievable package. |
| TS-020 | AC-005, AC-006 | FN-009 | integration/security | At 365 days only restricted retention function can purge eligible audit rows; ordinary role direct DELETE/UPDATE denied; fixed cutoff and audit event commit atomically; rollback on audit/DB error. |
| TS-021 | AC-001..AC-007 | FN-007/FN-008/FN-010 | E2E | Complete synthetic disposable-stack backup produces exact three-component verified package; authorized download matches source fixtures; no restore execution. |
| TS-022 | AC-006, AC-002 | FN-002/FN-007 | performance/integration | Representative synthetic full capture measures pause start through all writers resumed; strict `<30s`; overrun or unproven fence fails closed and produces no package. |
| TS-023 | AC-002..AC-006 | FN-001..FN-010 | regression | Existing Rust normal/ignored suites and Admin tests/build compared to baseline; no new failures. Record known pre-existing web lint/typecheck failures separately, without claiming them green. |

## 3. Work-unit ownership

| Work unit | Owned tests |
|---|---|
| WU-01 | TS-001, TS-002, TS-003 |
| WU-02 | TS-004, TS-005, TS-006, TS-007 |
| WU-03 | TS-008, TS-009, TS-010, TS-011 |
| WU-04 | TS-012, TS-013, TS-014, TS-015 |
| WU-05 | TS-016, TS-017, TS-018 |
| WU-06 | TS-019, TS-020, TS-021, TS-022, TS-023 |

## 4. Commands and baseline

Run from repository root unless noted.

- **Environment before first code-running stage:** `dtech-aidlc config prerequisite check`; `docker info`; check Rust/Cargo and pnpm availability listed in `PROJECT.md`. The currently declared `docker` prerequisite is needed for DB-backed work units.
- **Build:** `cargo check --manifest-path apps/api/Cargo.toml --workspace`.
- **Format:** `cargo fmt --manifest-path apps/api/Cargo.toml -- --check`.
- **Focused Rust:** `cargo test --manifest-path apps/api/Cargo.toml -p domain_backup <test-filter> --no-fail-fast`; run Docker-backed cases with `-- --ignored --test-threads=4` when test is intentionally ignored.
- **Rust normal full suite:** from `apps/api`, `cargo test --workspace --no-fail-fast`.
- **Rust Docker/ignored suite:** from `apps/api`, `cargo test --workspace --no-fail-fast -- --ignored --test-threads=4`.
- **Lint:** `cargo clippy --manifest-path apps/api/Cargo.toml --workspace --all-targets`.
- **Admin tests/build:** from `apps/web`, `pnpm test`, `pnpm build`; run `pnpm lint` and `pnpm exec tsc --noEmit` to compare touched files while separately tracking baseline failures.
- **Baseline:** at the first code stage, record current full-suite outcome once in the directive's baseline path. The U1 historical baseline in `_codebase-map.md` is not a U2/current-run baseline. Existing U1 final sweep reports 440 normal Rust tests, 219 ignored Rust tests, 183 web tests; these are historical reference only. Known pre-existing Admin `pnpm lint` ESLint-config failure and 23 TypeScript errors are documented in `PROJECT.md`; do not label them U2 regressions or passing checks. Run normal + ignored full Rust suites and Admin tests after final integration; record exact commands, environment, failures and baseline comparison in the required regression artifact.

## 5. Failure-injection matrix

Inject faults independently at: writer discovery/control, quiescence acquire/verify/release/watchdog; PostgreSQL/Auth version/grant/query/cursor/transaction; Storage bucket/list cursor/object GET/SQL policy query; cancellation and job deadline; component stream and byte/object caps; ZIP write/hash/read-back/fsync/rename; DB/audit commit; process kill at each staging/publish/job-commit boundary; package cleanup and audit purge; download authorization and package corruption. Assert that no error response/log/audit/metric contains secret/content/path/raw upstream detail; no failed path produces `succeeded` or downloadable bytes; release/recovery uncertainty degrades visibly; no hidden continuation or partial component is counted as complete.

## 6. Unverified and limits

All test IDs are planned. Exact representative synthetic size/object count, finite byte/deadline/concurrency settings, package root, writer inventory completeness, feasibility of read-while-write-fenced service operation, database role grants, pinned Storage metadata/policy schema and audit-purge migration remain to be established. No real data, secret, live service, or production stack is used. Failure to meet the `<30s` cap is a stop-and-owner-decision condition, not a reason to relax consistency silently.
