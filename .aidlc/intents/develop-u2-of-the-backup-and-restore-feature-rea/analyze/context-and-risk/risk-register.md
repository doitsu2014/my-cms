# Risk register

**Status:** Draft — Analyze / context-and-risk gate artifact for U2.

**Risk assessment basis:** Observed codebase at commit `00c6696`, feature specification, U1 delivered scope and recorded open items, user-provided U2 scope decisions (real backup only, self-hosted only, three components required).

Each risk names the threat, its likelihood and impact, potential consequence, and the mitigation or decision needed. Likelihood and impact are relative to this intent's scope, not to production deployment (which is unauthorized).

## R-01: GoTrue/Auth bulk export mechanism does not exist or is insufficient

- **Threat:** The user-provided scope requires GoTrue/Auth user and identity records as one of three mandatory components. No bulk export mechanism is implemented in `domain_user`; the Admin API (`/auth/v1/admin/users`) may not expose a complete bulk export of the permitted fields.
- **Likelihood:** High. The existing adapter reads/modifies individual users; no bulk export path is observed. The owner explicitly excludes password hashes, MFA secrets/factors and active sessions, reducing but not eliminating sensitivity and export-feasibility risk.
- **Impact:** Critical. Without an evidenced supported export of permitted Auth records on the pinned version, no U2 package can meet the all-three-components criterion (AC-002). Jobs must fail closed; never silently omit Auth or include excluded credentials to manufacture completion.
- **Consequence:** U2 cannot offer a complete package unless the allowed Auth data can be exported and a future restore can consume it; otherwise return to the owner for an explicit scope change.
- **Mitigation:** Ideate must investigate the pinned GoTrue Admin API, approved direct-database access or supported self-hosted tooling for user/identity records excluding hashes/MFA/session secrets. Record exactly which fields are available, omitted, and how a future restore handles password reset/re-enrollment; test against a disposable local instance only. Open Q-04/Q-15.

## R-02: Supabase Storage bulk object enumeration and download at scale is unverified

- **Threat:** The user-provided scope requires Supabase Storage objects and metadata. `domain_media` lists objects and downloads them one at a time via the Storage API, but enumerating thousands or millions of objects across all buckets and downloading their bytes within bounded time/memory/staging limits is unverified.
- **Likelihood:** Medium. The Storage API has list and download endpoints already in use. The risk is scale (how many objects, how large, how fast) and consistency (capturing object metadata and bytes at a point in time while writes continue).
- **Impact:** High. A U2 job that cannot complete Storage capture within the approved deadline (U1 default 10 min is likely too short for real data) or that runs out of staging space fails, and no package is offered.
- **Consequence:** U2 delivers backups for only small, low-write datasets. Production or high-traffic staging instances cannot be backed up.
- **Mitigation:** Ideate solution-direction chooses a Storage capture design (stream object bytes to staging, batch enumerate all buckets, capture bucket policies), and Develop implementation-design sets bounded storage and duration targets based on a representative dataset. If the representative dataset exceeds staging capacity or deadline, the owner must approve larger bounds or a streaming/chunked design. Open questions Q-16 and Q-18.

## R-03: Cross-component write quiescence may be infeasible or operationally unsafe

- **Threat:** The feature specification explicitly forbids calling a backup "point-in-time" without proven cross-store consistency (§6 NFR), but PostgreSQL, GoTrue and Storage have no built-in snapshot coordination. Capturing them serially introduces cross-component skew (database at T0, Auth at T1, Storage at T2).
- **Likelihood:** High. No coordination mechanism exists, and the platform provides no cross-service transaction or snapshot primitive.
- **Impact:** Medium to High. The package contains data from different points in time. A user created between database and Auth capture appears in one but not the other. A media object deleted between database and Storage capture is in one but not the other. Restoring such a package may produce an inconsistent state.
- **Consequence:** U2 packages are not point-in-time consistent. The owner selected write quiescence during capture (2026-11-29). Feasibility remains unverified: the pause/fence must cover PostgreSQL/My-CMS writes, GoTrue and Storage, be observable before capture, and be released safely after failures. Until demonstrated, no point-in-time consistency claim may be made; if any writer cannot be quiesced, return to the owner rather than silently capture with skew.
- **Mitigation:** The owner selected write quiescence (Q-10, 2026-11-29). Ideate must propose a verifiable pause/fence covering My-CMS/PostgreSQL, GoTrue and Storage, prove the pause before capture, and define safe release/recovery on timeout, cancellation, process crash and partial service failure. Measure the quiescence window and user-visible impact for owner acceptance. If any write path cannot be paused/fenced, stop for a written owner decision; do not fall back to serial capture and call it consistent.

## R-04: Real-data staging exceeds U1's synthetic bounds and cleanup is unproven at scale

- **Threat:** U1's fixed bounds (256 MiB per allocation, 1 GiB total, 24 h expiry) were set for synthetic fixtures, not real data. A production database dump may be hundreds of MiB or GiB, and thousands of Storage objects may exceed 1 GiB. U1's cleanup and reconciliation were tested on small synthetic data; they are unproven at the scale of real staging.
- **Likelihood:** Medium. Depends on actual dataset size, but the risk that one production backup exceeds U1 bounds is real. The U1 reliability design (§10.2) explicitly states real-data staging is disabled until cleanup/reconciliation after crash is proven.
- **Impact:** High. A job that exceeds staging bounds fails. Orphan cleanup that cannot recover from a crash at scale leaves staging full and blocks future backups.
- **Consequence:** U2 delivers backups only for datasets smaller than U1's fixture bounds, or the owner approves larger bounds and the cleanup mechanism is verified at that scale. Production may be unbacked-up.
- **Mitigation:** Develop implementation-design measures or estimates a representative dataset size, sets bounded staging capacity with owner approval, and verifies cleanup/reconciliation under failure injection at that scale (crash during capture, crash during package assembly, crash during cleanup). If the representative dataset exceeds staging capacity, a streaming or chunked design is needed. Open questions Q-18 and performance targets P-01..P-05.

## R-05: Selected envelope encryption and retention policies lack implementation detail and verification

- **Threat:** Real backup packages contain sensitive user data and objects. The owner selected envelope encryption, private local ZIP packages, 30-day package retention and 365-day metadata-only audit retention; however the KMS/provider, key lifecycle, encrypted temporary-file design, distinct package path/access controls and reliable deletion/purge implementations are not defined or tested. U1 claims no encryption at rest (Q-11).
- **Likelihood:** High until the selected controls are technically specified and verified; these are safety-critical and cannot use silent defaults.
- **Impact:** Critical. Key loss can make packages unrecoverable; key leakage or plaintext temporary artifacts can disclose all three required data classes; failed package/audit purge causes unbounded sensitive-data retention.
- **Consequence:** Real package persistence/retrieval must remain disabled until envelope encryption and key recovery, private local storage permissions, no-plaintext-temp handling, 30-day package deletion and 365-day audit purge are implemented and tested. These owner choices do not authorize production use.
- **Mitigation:** Ideate/design must specify a supported KMS or key provider, KEK/DEK wrapping and rotation/recovery, access separation, encrypted streaming/staging without plaintext disk spill, atomic publication only after verification, and verifiable deletion/purge. Obtain security-owner review of key custody and verify crash/purge paths before enabling persistence. Owner decisions are recorded; technical policy details remain Q-11/audit-retention implementation blockers.

## R-06: CI does not verify Docker-backed tests, so regression detection is local-only

- **Threat:** Most of `domain_backup`'s test suite is `#[ignore]`-marked and requires Docker testcontainers. CI runs `cargo test` without `--ignored` (RK-09), so the backup suite never runs in CI. Web tests also do not run in CI. Regressions in backup logic may pass CI but fail locally.
- **Likelihood:** Medium. CI is passing with the existing gap; the risk is that it stays that way in U2 and backup regressions are caught only by local developers who run `-- --ignored`.
- **Impact:** Medium. No CI green gate means local verification is the only gate. If a U2 work unit's tests are `--ignored`, the agent running that unit may not have Docker available, and the unit would be reported "not run" rather than verified.
- **Consequence:** U2 test evidence is local-only and may not be reproducible by all team members. Release-candidate and Launch gates depend on local verification, not CI.
- **Mitigation:** Add Docker-backed and web tests to CI before U2 starts (U1 follow-up RK-09), or accept local-only verification and record it in every work unit's gate evidence. If CI remains unchanged, the release-candidate gate must state it.

## R-07: E2E browser coverage is unresolved (E2E-ENV-01)

- **Threat:** U1 has no browser-level evidence. UI on `localhost:3002` calls the API cross-origin, but no E2E environment is chosen and the UI's end-to-end workflow was not exercised in a browser. Component tests cover the admin UI, but no real browser interacts with the backup page.
- **Likelihood:** Medium. This was an accepted U1 limitation. U2 may inherit it or may resolve it, depending on owner decisions.
- **Impact:** Low for U2 if scope is localhost or development environments. Medium to High if any production or staging deployment is contemplated.
- **Consequence:** Browser-specific issues (CORS, cookie/token handling, real network latency, rendering regressions) may not surface until manual testing or production use.
- **Mitigation:** Choose an E2E environment and add an automated browser test for the U2 backup workflow (Playwright, Puppeteer or Cypress), or explicitly accept component-test-only coverage and require manual browser verification before any non-localhost deployment. The decision belongs to the owner as part of Q-20.

## R-08: Production deployment is unauthorized and policy is undecided

- **Threat:** U2 is scoped for real-data backup, but no production deployment is authorized (project constraint), and production policy (Q-07) is unresolved: who may back up production, who may retrieve packages, whether second-person approval is required, what RPO/RTO targets apply, and what release conditions (§7) must be met are all undecided.
- **Likelihood:** N/A for U2 delivery. High risk of premature production use if the unauthorized scope is not enforced.
- **Impact:** Critical if the constraint is violated. Deploying U2 to production without approved policy, encryption, consistency verification, restore drill and release conditions creates security, compliance and operational exposure.
- **Consequence:** U2 must stay off `main` (like U1, per RK-16) and not be deployed to production, even if technical implementation succeeds. Any merge or deployment decision requires explicit Launch-phase owner approval after all Q-07 and §7 release conditions are met.
- **Mitigation:** Preserve the constraint. U2 stays on a feature branch, not merged to `main`. The Launch phase and release-candidate gate are where production policy is decided and approved, not in Develop. The gate artifacts must state this explicitly.

## R-09: PostgreSQL schema scope is ambiguous

- **Threat:** The directive and feature spec name "PostgreSQL" and "Database" as required components, but which schemas and tables are in scope is unspecified. My-CMS application tables in `public` are clearly in scope; whether `auth.*`, `storage.*`, `extensions.*`, `realtime.*`, `supabase_functions.*` and other platform-managed schemas belong in the backup is unresolved (Q-14).
- **Likelihood:** High. This is a material scope question with no documented answer.
- **Impact:** Medium. If `auth.*` and `storage.*` are excluded from the database export, then GoTrue and Storage data must come entirely from API-level export, and their schema metadata (constraints, indexes, RLS policies in the database layer) may be lost. If they are included, the database export may contain data the restore process does not know how to apply, or the export may conflict with what GoTrue and Storage APIs restore.
- **Consequence:** An ambiguous database scope may lead to incomplete packages (missing necessary platform schemas) or over-broad packages (capturing schemas that restore cannot handle). Restore feasibility depends on this decision.
- **Mitigation:** Ideate solution-direction clarifies the database export scope with the owner: (a) only My-CMS `public` tables and application-owned schemas, (b) `public` plus selected `auth.*` and `storage.*` tables, or (c) a full PostgreSQL instance dump including all Supabase-managed schemas. The choice affects export commands, package size and restore design. Open question Q-14.

## R-10: Restore compatibility is assumed without restore implementation

- **Threat:** The feature spec §2.1 says a package should include restore instructions/tooling. U2 excludes restore execution (user scope decision), but whether U2 packages are restore-compatible is unverifiable without a restore implementation to test against. If U2's package structure, format or contents are incompatible with a future restore, the entire backup is unusable.
- **Likelihood:** Medium. This is a design coordination issue: U2 produces a package, and a future intent consumes it, but the consumer's requirements are not fully known.
- **Impact:** High. A U2 package that cannot be restored has no recovery value.
- **Consequence:** U2 may deliver backup jobs that complete and produce packages, but those packages may not be restore-compatible. The only validation is defer to future restore implementation, which discovers incompatibility too late, or U2 must design a package format with an explicit contract and verification that does not require executing restore.
- **Mitigation:** Ideate solution-direction defines a package format with a versioned manifest and an explicit contract (what a future restore must support), and Develop implementation-design includes integrity and schema validation checks that verify package structure without executing restore. If the owner chooses to include restore tooling/instructions in the U2 package (Q-19), those are written but not executed. A future restore intent starts by validating it can read U2's format.

## R-11: Credentials must reach capture code without leaking into logs, audit or packages

- **Threat:** Real capture requires `SERVICE_ROLE_KEY` for GoTrue and Storage, `POSTGRES_PASSWORD` for database, and connection strings. U1 verified these never leak into HTTP responses, logs, audit, errors or metrics (bundle canary scan, API canary tests, threat table T-01..T-14), but that verification covered only the synthetic-fixture capture path. Real capture introduces new code paths (database export commands, Auth API calls, Storage enumeration) where credentials may be passed to external tools or logged in error paths.
- **Likelihood:** Medium. The U1 baseline reduces this risk, but real capture is a new surface.
- **Impact:** Critical. A leaked credential exposes the entire Supabase instance.
- **Consequence:** Credential leakage to logs, audit, metrics, error responses or packages violates BR-09 and NFR security (§10.1) and is a blocking defect.
- **Mitigation:** Develop implementation-design applies the same secret-canary scan and API canary test strategy U1 used, extended to cover the real capture paths. Every new code path that touches credentials is tested with injected canary values, and the bundle scan and audit/log inspection confirm zero hits. Any leakage is a red test that must pass before green.

## Residual risks accepted in U1 and carried forward

- **RK-08 (backup table rollback):** `migrate down` and `migrate status` cover the posts migrator only; no CLI rollback for backup tables. Accepted in U1; remains unresolved for U2 unless addressed.
- **RK-09 (CI gap):** CI does not run `--ignored` tests or web tests. Recorded above as R-06; remains unresolved unless the follow-up is completed before U2 starts.
- **RK-15 (posts/seo migration table sharing):** Gateway boot with posts, seo and backup on one database not exercised in U1; descoped as a residual. If seo is updated and also takes the shared default `seaql_migrations` table (the original RK-15), the conflict resurfaces. This is a pre-existing risk not introduced by U2, but it may interact with backup migrations.
- **RK-16 (U1 off main):** U1 stays off `main` because migrations register unconditionally. This is a resolved constraint (the decision is to keep it off `main` until Launch), not an open risk. U2 inherits the same constraint.
- **T-14 (Windows owner-only permission check):** TS-31 owner-only permission check is partial on Windows. Accepted for U1 synthetic-only data; may need revisiting for U2 real-data staging if Windows dev hosts are used and mode 0700 enforcement is required by the security policy.

## Summary

Eleven new risks identified for U2, plus five residual U1 risks carried forward. Critical technical blockers are R-01 (permitted Auth export), R-02 (complete Storage capture), R-03 (feasible all-writer quiescence), R-04 (bounded real-data staging), R-05 (implementable envelope encryption/retention), R-09 (application-data inventory), R-10 (future restore-compatible package contract), and R-11 (credential safety on new capture paths). Owner high-level choices are recorded for component scope, host family/initial version pins, quiescence, application-schema boundary, local ZIP destination, future-restore metadata, encryption type, package retention and audit retention. Those choices do not establish technical feasibility or detailed controls. Ideate may recommend a direction only with explicit evidence gates; no real capture/persistence can begin until blockers are evidenced and the required key/access/deletion policies are specified.
