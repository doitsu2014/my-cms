# Analysis-baseline gate recommendation

- **Gate:** `analysis-baseline` (Analyze, final stage `context-and-risk`); mode `ai`.
- **Intent/scope:** U2, solo/full, real-data backup only. The owner selected self-hosted Supabase only; PostgreSQL, GoTrue/Auth and Supabase Storage objects/metadata are all required for a complete package; restore execution is excluded.
- **Evidence inspected:** the five problem-framing artifacts; context-and-risk outputs; U1 knowledge record; feature specification §§1-14; project/architecture/conventions/README/local-stack runbook; relevant U1 backup/auth/storage code and Compose templates; codebase map; current toolchain and baseline commands.

## Gate exit criteria and assessment

| Exit criterion | Evidence | Assessment |
|---|---|---|
| Problem and desired outcomes stated | `problem-framing/problem-statement.md`, `success-measures.md`, `stakeholder-map.md`, `acceptance-criteria.md`, `user-stories.md` | met as draft; user scope choices explicitly attributed |
| Constraints, assumptions, risks and open questions recorded | `context-and-risk/constraints-and-assumptions.md`, `evidence-log.md`, `risk-register.md`, `open-questions.md`, `quality-requirements.md`; codebase-map Tests section corrected | artifacts complete; critical feasibility/policy questions remain unresolved |
| Brownfield map exists and is reviewable | `.aidlc/knowledge/_codebase-map.md` read first and its stale Tests section corrected using U1 baseline evidence | met; only Tests section changed |
| Owner approves the analysis baseline | User approved advancing to Ideate research in this conversation; AI gate approval is limited to research, not implementation or real-data handling | met for transition to Ideate |

## Additional owner policy decisions recorded after initial draft

The user further selected (2026-11-29): local ZIP private package store; envelope encryption; package expiry 30 days; metadata-only audit retention 365 days; exclude password hashes, MFA secrets/factors and active sessions from Auth export, with loss of credential continuity disclosed. These choices narrow the questions but do not establish feasibility or authorize real data to be handled. KMS/provider/key lifecycle, secure encrypted temp/no-plaintext spill, package path/access controls, and purge implementation/testing remain open.

## Options considered

1. **Advance to Ideate feasibility research without authorizing implementation (selected after owner direction).** The owner has selected the scope and high-level policies, but there is no observed export path for permitted Auth records or complete Storage, no proof write-quiescence can pause all three components, and envelope-key lifecycle/encrypted-temp/private-package/audit-purge controls are unspecified. Ideate is authorized only to investigate and compare feasibility options; it must not handle real credentials/data, persist packages, pause live writers, deploy or change scope. Any implementation remains blocked until evidence and controls are produced and reviewed.
2. **Remain blocked at Analyze until all feasibility evidence exists.** Safer but prevents the Ideate research the owner has now authorized; no longer selected.

## Evidence trace: observed vs user decisions vs assumptions

- **Observed:** U1 only implements a synthetic fixture writer; `domain_user` has per-user GoTrue admin calls but no observed bulk export of allowed user/identity records; `domain_media` lists/downloads Storage objects individually but has no observed all-object backup; local Compose pins PostgreSQL 15.14.1.132, GoTrue v2.179.0 and Storage v1.60.2 with file-backed Storage; no cross-store quiescence mechanism was observed. Current prerequisite check passes. U1 baseline passes 440 normal Rust, 219 Docker Rust and 183 web tests; current recheck matches. `pnpm lint` fails on existing config and `tsc` reports 23 errors.
- **User-provided:** U2 is backup-only; initial self-hosted pinned versions; PostgreSQL/Auth/Storage all required; application-owned DB boundary; quiesce writes; private local ZIP; future-restore-compatible metadata without restore; envelope encryption; package retention 30 days; metadata-only audit retention 365 days; exclude password hashes/MFA/session secrets and disclose lost credential continuity (2026-11-29). None is implementation, feasibility evidence or production authorization.
- **Assumptions explicitly not promoted to facts:** that pg_dump/direct `auth.*` access can export supported fields; that Storage API/filesystem can enumerate every object and required metadata at scale; that the selected write quiescence can pause all writers and be released safely on failure; that U1 staging bounds, export mechanisms or restore compatibility apply to real packages.

## Critical questions and baseline blockers

User-provided policy decisions recorded 2026-11-29: initial self-hosted version pins; PostgreSQL/Auth/Storage all required; My-CMS-owned PostgreSQL data boundary; write quiescence; private local filesystem + ZIP; future-restore-compatible package metadata without restore execution; envelope encryption; 30-day package retention; 365-day metadata-only audit retention; exclude password hashes/MFA/session secrets and disclose lost credential continuity. These choices are requirements, not evidence that capture or controls work.

1. **Q-04/Q-15 — Auth export feasibility:** no observed bulk export path for allowed user/identity records. Need a supported export on pinned GoTrue that excludes password hashes, MFA secrets/factors and sessions; package must disclose that credential continuity is not preserved. If unavailable, return to owner; do not omit Auth or include excluded credentials.
2. **Q-16 — Storage export:** existing adapter is per-object; all-bucket completeness, metadata/policy coverage and bounded-scale behavior are unverified. Need a demonstrated export surface against an approved version/representative data.
3. **Q-10 — write-quiescence feasibility:** policy is selected, but no mechanism was observed to pause/fence every relevant PostgreSQL, GoTrue and Storage writer. Prove quiescence before capture and safe release on success, error, timeout, cancellation and process crash; measure downtime. If any writer cannot be quiesced, return to the owner; no point-in-time claim.
4. **Q-11/Q-17/audit retention — real-package controls:** envelope encryption and private local ZIP/30-day package expiry/365-day metadata audit retention are selected, but KMS/provider, key lifecycle/recovery, encrypted staging/no plaintext temp, package permissions, archive limits/access and executable deletion/purge behavior are not designed or tested. Real persistence/retrieval remains blocked.
5. **Q-13/Q-14/Q-18/Q-19 — support and package contract:** pinned target versions, observed application-schema/dependency inventory, representative data size and future-restore manifest contract need evidence/design. The package must be designed for future restore but U2 does not execute it.

## Recommendation and rationale

**Report `context-and-risk` complete with AI approval limited to transition into Ideate feasibility research.** The artifacts are complete and the baseline checks are recorded, but there is not yet an evidence-backed path to export every mandatory component, quiesce all writers, or implement encrypted private package storage and retention safely. Ideate may investigate options and gather evidence only; it must not handle real credentials/data, persist packages, pause live writers, deploy, implement production controls or change the confirmed scope. Any Develop implementation remains blocked until the required evidence and controls are produced and reviewed.

Tracked follow-ups: Q-06 (no scheduled/RPO/RTO claim), Q-07 (no production use), Q-12 (local-test/no-CI claim), Q-18/P-01..P-05 (measure before bounds), Q-20/E2E-ENV-01 (no non-local/browser claim), RK-08/RK-16 (no merge/release), restore drill outside U2, and all technical feasibility/control gaps listed in open-questions.md.

## Residual risks

Even after baseline blockers are resolved, U2 remains high-consequence: allowed user/identity records and object data are sensitive; the package excludes password hashes/MFA/session secrets, so credential continuity is not preserved; staging may exceed synthetic bounds; per-object Storage capture can be slow; failed/interrupted quiescence can affect availability; local ZIP handling must resist path traversal, symlinks and archive bombs; CI omits Docker/web tests; key loss may make packages unrecoverable; and future restore usability remains unproven because restore is out of scope. No production readiness is recommended.

## Boundary

This recommendation does **not** approve solution direction, implementation, reduction of the user-confirmed component scope, restore execution, any live write pause, real-data capture, package persistence/download before the encrypted-store and retention controls are implemented and verified, production use, merge/release or deployment. It authorizes recording this Analyze assessment and requesting the remaining written approvals/evidence only.

## Open items

- [follow-up] User-confirmed requirements (2026-11-29): backup-only; initial pinned self-hosted versions; PostgreSQL + Auth + Storage required; application-owned DB data; write quiescence; private local ZIP; future-restore-compatible metadata without restore execution; envelope encryption; 30-day package expiry; 365-day metadata-only audit retention; exclude password hashes/MFA/session secrets. These are requirements, not feasibility evidence or production authorization.
- [follow-up] Owner explicitly approved advancing to Ideate feasibility research in this conversation; this is not approval for implementation, real-data handling, live write pauses, package persistence, production use, merge or deployment.
- [follow-up] Q-04/Q-15 feasibility: demonstrate supported export of allowed user/identity fields on pinned GoTrue, excluding password hashes/MFA/session secrets/active sessions, and disclose loss of credential continuity; if unavailable, return to owner rather than omit Auth or expand sensitive scope.
- [follow-up] Q-16: demonstrate complete Storage enumeration/object-byte/required-metadata export on pinned Storage version at a measured representative scale.
- [follow-up] Q-10: prove quiescence across PostgreSQL, GoTrue and Storage, including entry confirmation and release on all exit/crash paths; measure downtime. If infeasible, return to owner; do not fall back to uncoordinated snapshots.
- [follow-up] Q-13/Q-14: implementer verifies the exact pinned self-hosted versions and inventories the My-CMS application-owned PostgreSQL objects/dependencies; return to the owner before adding platform schemas or expanding version support.
- [follow-up] Q-17: owner approved the private local ZIP direction; implementation must still design a distinct package directory, manifest/checksum, archive-safety and authorized-download controls; U1 staging is not the completed-package store.
- [follow-up] Q-19: include the versioned future-restore-compatible manifest/instructions required by the feature specification; no restore execution in U2; future restore intent validates consumer compatibility.
- [follow-up] Q-11 implementation detail: select KMS/provider, key lifecycle/recovery, encrypted temporary handling and access implementation under the approved envelope-encryption requirement before real bytes are persisted.
- [follow-up] Implement and test the selected 30-day package expiry and 365-day audit purge, including crash/failure paths and audit immutability compatibility, before real retention.
- [follow-up] Q-18/P-01..P-05: measure representative DB/Auth/object sizes and establish bounded package/staging/time/concurrency targets; do not reuse U1 synthetic bounds.
- [follow-up] Q-06/Q-07/Q-12/Q-20/E2E-ENV-01/RK-08/RK-09/RK-16: no RPO/RTO or production claim; local-test limitations and CI gap remain; choose E2E and resolve release/migration/rollback policy at later gates.
- [follow-up] Successful restore drill is out of U2; verify eventual consumer compatibility in a separate restore intent before production recovery claims.
