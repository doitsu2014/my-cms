# Open questions

**Status:** Draft — Analyze / context-and-risk gate artifact for U2.

Each question names the owner role, the impact if unresolved, the decision or evidence needed, and whether it blocks **direction** (the Ideate solution-direction gate cannot be approved without it) or **implementation** (Develop can design around it but cannot ship without it).

**Preserved from U1 and earlier:** Q-04, Q-06, Q-07, Q-10, Q-11, Q-12, audit retention, P-01..P-05, E2E/CI and migration/release gating. These remain open and are restated below with their U2 bearing.

**Not reopened:** the user's confirmed scope choices of 2026-11-29 (real backup only, self-hosted Supabase only, PostgreSQL + GoTrue/Auth + Storage all required). Those are decided. What remains open is whether each required export is technically feasible, which is a feasibility question, not a scope question.

## Carried forward from U1

### Q-04 — Supabase Auth and Storage export feasibility and self-hosted version support

- **Owner role:** Project owner / BA-Product, with development team supplying feasibility evidence.
- **Impact if unresolved:** The user requires Auth and Storage as mandatory components. Without a verified export mechanism for each, no U2 package can be complete, and every job ends `incomplete` or `failed` (AC-002, AC-003, R-01, R-02).
- **Decision or evidence needed:** Observed evidence that GoTrue v2.179.0 and Storage v1.60.2, as deployed self-hosted, expose an export path that captures the required data and that a future restore can consume. Owner confirmation of which Supabase versions are supported.
- **Blocks:** Solution-direction approval if no evidence-backed export path exists. Ideate may research options, but implementation cannot begin until each mandatory component has a feasible, supportable capture path.

### Q-06 — RPO and RTO targets

- **Owner role:** Project owner, with operator input.
- **Impact if unresolved:** No basis exists for backup frequency, acceptable data-loss window or recovery-time commitments. Performance and availability quality requirements cannot be set (see quality-requirements.md).
- **Decision or evidence needed:** Owner-approved RPO (maximum acceptable data loss) and RTO (maximum acceptable recovery time), or an explicit statement that U2 is a manual on-demand backup with no RPO/RTO commitment.
- **Blocks:** Implementation. U2 can deliver a manual backup workflow without these numbers, provided no artifact claims an RPO or RTO. They block any scheduled-backup or production-readiness claim.

### Q-07 — Production policy

- **Owner role:** Project owner, with the security/privacy/compliance stakeholder.
- **Impact if unresolved:** Who may back up production, who may retrieve packages, whether second-person approval is required, and what the release conditions are (feature spec §7) are all undecided. Production deployment is unauthorized (R-08).
- **Decision or evidence needed:** Owner decision on production authorization, retrieval authority, second-person approval and the §7 release conditions. Until then U2 stays on a feature branch and off `main`.
- **Blocks:** Implementation and release, not direction. U2 can be designed and built for development or localhost use without this, provided no artifact claims production readiness.

### Q-10 — Cross-store write quiescence feasibility and operational impact

- **Owner role:** Project owner, with development team supplying measured skew.
- **User-provided decision (2026-11-29):** quiesce writes during capture rather than accept cross-store skew or assume a coordinated snapshot.
- **Impact if unresolved:** PostgreSQL, GoTrue and Storage have no snapshot coordination. The selected quiescence contract is not yet proven feasible across all writer paths, and its duration/downtime impact is unmeasured. The feature specification forbids calling a package point-in-time without proven consistency (R-03).
- **Decision or evidence needed:** Keep write quiescence as the selected policy; development must identify and test how writes to My-CMS/PostgreSQL, GoTrue and Storage are paused/fenced, how the pause is confirmed before capture, and how it is safely released on success, timeout or process failure. Measure the quiescence window on a representative dataset. If any component cannot be reliably quiesced, stop and return to the owner rather than silently fall back to bounded skew or claim point-in-time consistency.
- **Blocks:** Implementation of real capture and any point-in-time claim is blocked until feasibility and operational impact are evidenced and accepted. Solution direction may select write quiescence as the required policy while keeping the feasibility stop explicit.

### Q-11 — Encryption and key management

- **Owner role:** Project owner, with the security/privacy/compliance stakeholder (role still to be identified).
- **Impact if unresolved:** Real packages contain sensitive user data. U1 claims no encryption at rest. Without an approved encryption and key policy, U2 cannot safely persist or offer real packages (R-05, AC-005).
- **Decision or evidence needed:** Owner-approved encryption at rest and in transit, key custody and rotation, package storage location, and access control.
- **User-provided decision (2026-11-29):** require envelope encryption for real package bytes.
- **Impact if unresolved:** Required encryption is selected, but no provider/KMS, wrapping-key custody/rotation/recovery, access policy, or plaintext temporary-file handling is defined. U1 claims no encryption at rest. Real package persistence/retrieval remains unsafe without these details (R-05, AC-005).
- **Decision or evidence needed:** Propose an approved provider/KMS and KEK/DEK lifecycle, least-privilege access, recovery procedure, in-transit protection, encrypted staging/temp files and deletion of plaintext artifacts; obtain written owner/security approval, then verify by tests/review before real packages are persisted or retrieved.
- **Blocks:** Real-data package persistence/retrieval and implementation paths that handle real package bytes. The envelope-encryption requirement is decided; provider and operational key policy remain open.
- **Handoff rule:** By default block implementation of real-data paths pending the written provider/key policy. A development-only algorithm prototype may be considered only if it never handles real credentials or data, writes no decryptable package, and the owner explicitly accepts that narrowed activity in a later gate.

### Q-12 — Toolchain and quality readiness at broader scope

- **Owner role:** Development team, with owner acceptance of residual gaps.
- **Impact if unresolved:** CI does not run `--ignored` (Docker-backed) tests or web tests, so most backup tests never run in CI (RK-09, R-06). Local verification is the only gate.
- **Decision or evidence needed:** Either extend CI to run Docker-backed and web tests, or owner acceptance that U2 verification is local-only and that gate evidence says so.
- **Blocks:** Implementation. U2 can proceed with local verification if the limitation is recorded at every gate.

### Audit retention

- **Owner role:** Project owner, with the security/privacy/compliance stakeholder.
- **Impact if unresolved:** U1 retains every audit row indefinitely and job purge skips audit. Real backup audit rows reference real instances, actors and outcomes. An undecided retention period means an indefinitely growing record with no deletion policy.
- **Decision or evidence needed:** Owner-approved audit retention duration and deletion policy, consistent with the package retention decision in Q-11.
- **Blocks:** Implementation. Does not block direction.

### P-01..P-05 — Performance targets

- **Owner role:** Project owner, after the development team measures a representative dataset.
- **Impact if unresolved:** No maximum package size, duration, throughput, concurrency or recovery target exists. U1's bounds (256 MiB per allocation, 1 GiB total, 10 min deadline, 1 concurrent job) were set for synthetic fixtures and are not validated for real data (R-04).
- **Decision or evidence needed:** Measurement of a representative dataset (database size, object count, total object bytes), then owner-approved bounds for package size, job duration, staging capacity and concurrency. No number may be invented before measurement.
- **Blocks:** Implementation. Direction can be chosen with bounds as a stated design requirement.

### E2E and CI coverage (E2E-ENV-01, RK-09)

- **Owner role:** Project owner for the environment choice; development team for implementation.
- **Impact if unresolved:** No browser-level evidence exists for the backup UI. The admin app runs on `localhost:3002` and calls the API cross-origin, with no chosen E2E environment (R-07). CI gaps are covered in Q-12.
- **Decision or evidence needed:** Choose an E2E environment and tooling, or explicitly accept component-test-only coverage plus manual browser verification before any non-localhost use.
- **Blocks:** Implementation, and any non-localhost deployment claim. Does not block direction.

### Migration and release gating (RK-08, RK-16)

- **Owner role:** Project owner.
- **Impact if unresolved:** Backup migrations register unconditionally, so an image built from this branch creates `backup_*` tables on every start; that is why U1 stays off `main` (RK-16). There is no CLI rollback path for backup tables, because `migrate down` and `migrate status` cover the posts migrator only (RK-08).
- **Decision or evidence needed:** Owner decision on whether backup migrations should register only when backup is enabled, and whether a CLI rollback path for backup tables is required before U2 merges. The U2 merge and release decision itself belongs to Launch.
- **Blocks:** Release. Does not block direction or implementation on the feature branch.

## New U2 feasibility questions

### Q-13 — Compatibility beyond the pinned self-hosted Supabase versions

- **User-provided decision (2026-11-29):** initial support is the pinned self-hosted versions in `deployments/docker-swarm/supabase/docker-compose.yaml`: PostgreSQL 15.14.1.132, GoTrue v2.179.0, Storage v1.60.2. Other hosting modes are out of scope; other versions are not implied supported.
- **Owner role:** Project owner if support is to expand beyond these pins; development team supplies compatibility evidence.
- **Impact if unresolved:** Even pinned versions require end-to-end export verification. Compatibility work across unpinned versions would otherwise be unbounded.
- **Decision or evidence needed:** Test the pinned versions as the initial support target. Before adding any version, require explicit compatibility evidence and owner approval of a support-matrix change.
- **Blocks:** Initial pinned-version direction is decided; implementation still requires export feasibility evidence for these exact images.

### Q-14 — PostgreSQL application-data inventory and platform-schema boundary

- **User-provided decision (2026-11-29):** direct PostgreSQL package scope is My-CMS application-owned schemas/data; Auth and Storage are separate required package components, not a blanket dump of all Supabase platform schemas.
- **Owner role:** Project owner confirms product scope; development/DBA supplies an observed inventory and dependency evidence.
- **Impact if unresolved:** A simple `public`-schema dump may omit large objects, extensions, sequences, grants, roles or migration/config dependencies; a broad platform-schema dump may duplicate/conflict with Auth and Storage component exports and include secrets/system data (R-09).
- **Decision or evidence needed:** Inventory application-owned tables, sequences, large objects, required extensions (notably `pgvector`), grants/roles and schema dependencies. Propose the exact allowlist and exclusions for owner review. Do not include `auth.*`, `storage.*` or other platform-managed schemas by default; bring any needed exception back to the owner.
- **Blocks:** Implementation of a complete database component until the inventory/allowlist is reviewed and tested; the high-level application-data boundary is selected.

### Q-15 — GoTrue bulk export feasibility and password-hash policy

- **Owner role:** Development team for feasibility evidence; project owner for the policy decision.
- **Impact if unresolved:** `domain_user` uses the GoTrue Admin API per user and reads no `encrypted_password`, `identities`, `factors` or session data. Whether bulk export of users, password hashes, MFA factors, identities and sessions is possible, and whether password hashes should be exported at all, is unresolved. The feature specification raises the password-hash question directly (§8, item 3).
- **User-provided data-minimization decision (2026-11-29):** exclude password hashes, MFA secrets/factors and active sessions. If the supported export cannot preserve allowed user/identity records without these fields, stop and request an owner scope change; do not include them by default.
- **Decision or evidence needed:** Demonstrate a supported bulk export path on the pinned GoTrue version for the permitted user/identity fields, and document which fields are omitted. Define what backup metadata will disclose about lost password/MFA/session continuity and a future reset/re-enrollment procedure.
- **Blocks:** Direction until a feasible compliant export path is evidenced; implementation until field scope, disclosure and handling are verified.

### Q-16 — Storage bulk enumeration and download feasibility at scale

- **Owner role:** Development team for feasibility evidence; project owner for accepted bounds.
- **Impact if unresolved:** `domain_media` lists and downloads objects individually. Enumerating every object in every bucket, downloading all bytes, and capturing bucket configuration and RLS policies within bounded time and staging space is unverified (R-02). The compose template sets a 50 MiB per-object limit (`FILE_SIZE_LIMIT: 52428800`), which bounds a single object but not the total.
- **Decision or evidence needed:** Evidence that the Storage API (or an approved alternative path) can enumerate and retrieve all objects and bucket metadata for a representative dataset, with measured object count, total bytes and duration.
- **Blocks:** Direction for feasibility; implementation for the bounds.

### Q-17 — Local package-store and ZIP contract

- **User-provided decision (2026-11-29):** private server-side local filesystem plus ZIP; not S3.
- **Owner role:** Project owner for any future change to destination/format; development and security reviewers for safe local-store details.
- **Impact if unresolved:** U1 `BACKUP_STORAGE_ROOT` is private staging, not approved long-term package storage. Local package persistence needs a distinct private path, encrypted temp and final files, permission/ownership checks, disk bounds, atomic publication after verification, authorized download and safe retention/deletion. ZIP adds traversal, symlink, duplicate-entry and archive-bomb risks. No versioned manifest/checksum contract exists yet.
- **Decision or evidence needed:** Specify a distinct local package directory and ownership/mode; versioned ZIP manifest, component inventory, checksums/signature, path/entry/size limits, encryption wrapping, atomic finalization and download authorization. Confirm operator-managed filesystem backup/availability assumptions. The preference is recorded; these technical details need design and verification.
- **Blocks:** Implementation of package persistence/download until the distinct store, format/security contract and required encryption are designed; high-level local filesystem + ZIP direction is selected.

### Q-18 — Representative dataset and staging capacity

- **Owner role:** Project owner, after development team measurement.
- **Impact if unresolved:** No dataset size is known, so staging capacity, job deadline and package-size bounds cannot be set (R-04). U1's synthetic bounds are not a valid basis.
- **Decision or evidence needed:** Measured or owner-stated representative dataset (database size, Auth user count, Storage object count and total bytes), then approved staging capacity and deadlines. Feeds P-01..P-05.
- **Blocks:** Implementation.

### Q-19 — Future-restore-compatible package contract

- **User-provided decision (2026-11-29):** package must be designed for a future restore to consume; U2 does not execute restore or mutate a target.
- **Owner role:** Project owner with future restore implementer/DBA review of the format contract.
- **Impact if unresolved:** The feature specification lists restore instructions and a compatible restore command/tool as part of a complete package (§2.1 item 5). A package not consumable by a future restore has no recovery value, yet no restore implementation exists to test end-to-end (R-10).
- **Decision or evidence needed:** Define a versioned, self-describing manifest and explicit component/schema/version/checksum contract, including which compatible restore tool/version is expected. Do not include executable scripts/commands supplied by captured data or claim a restore is verified. A future restore intent must add consumer tests.
- **Blocks:** Package-contract design/implementation. The owner’s high-level compatibility requirement is decided; technical consumer contract and later restore verification remain open.

### Q-20 — Verification required before any non-localhost use

- **Owner role:** Project owner.
- **Impact if unresolved:** The feature specification's release conditions (§7) include a successful restore drill on a representative environment, which cannot happen while restore is out of scope. What U2-only evidence is sufficient to call the backup workflow verified is undecided, and it interacts with Q-12 (CI), E2E-ENV-01 and Q-07 (production policy).
- **Decision or evidence needed:** Owner-stated verification set for U2: integrity checks, failure-injection coverage, E2E or browser evidence, security review, and whether a restore drill is deferred to the restore intent.
- **Blocks:** Implementation and release. Does not block direction.

## Blocking summary

**Owner-selected policy preferences (2026-11-29):** initial self-hosted version pins; three separate required components; My-CMS-owned PostgreSQL schema/data boundary; write quiescence; private local filesystem + ZIP; restore-compatible future package metadata but no restore execution; envelope encryption; 30-day package retention; 365-day metadata-audit retention; exclude password hashes/MFA/session secrets and disclose lost credential continuity. These are requirements for Ideate/Design, not feasibility evidence, implementation or production authorization.

**Solution-direction can compare options against those requirements, but must investigate:** Q-04/Q-15 permitted Auth export feasibility; Q-16 complete Storage export; Q-10 feasibility and downtime of quiescing every relevant writer; Q-13 compatibility of pinned versions; Q-14 observed application-schema/dependency inventory; Q-17 technical package/manifest/store contract; Q-19 future-restore consumer contract. Required evidence may resolve feasibility without an additional owner preference. If any mandatory component or quiescence policy cannot be supported, return to the owner; do not weaken the confirmed scope silently.

**Blocks implementation of real capture or a retrievable package until resolved:** supported export paths for all three components; Q-10 quiescence feasibility and safe release on every exit; Q-11 approved envelope-encryption provider/key lifecycle including encrypted staging and no plaintext temp; Q-14 reviewed schema inventory; Q-17 private package store/ZIP safety/integrity/download authorization; Q-18 representative data and bounded staging; Q-19 future-consumer manifest contract; implemented/tested 30-day package deletion and 365-day audit retention purge; P-01..P-05 bounds and complete-package integrity evidence. Q-06 (RPO/RTO), Q-07 (production policy), Q-12 (CI coverage) and Q-20/E2E-ENV-01 block corresponding scheduled, production, CI or browser claims; production is not authorized.

**Blocks release/production only:** Q-07 production authorization, Q-20 verification, RK-08/RK-16 migration/release gating, CI/E2E and restore-drill conditions in feature-spec §7.

These classifications are planning guidance, not permission to implement real-data handling. Ideate may compare evidence-backed options; if all-three-component export or write quiescence is infeasible, stop and return to the owner rather than reducing the confirmed scope. No real credentials/data or decryptable package may be handled until implementation-design supplies and verifies the required key, access, staging, retention and deletion controls.
