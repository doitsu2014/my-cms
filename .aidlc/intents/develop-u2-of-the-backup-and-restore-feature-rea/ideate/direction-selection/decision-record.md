# Decision record — U2 solution direction

**Status:** Approved by owner (AI orchestration mode). Decisions recorded 2026-11-29. Solution direction is now **unencrypted local ZIP with <30s downtime target**.

## Owner decisions (scope-change approvals)

**Decision 1: Drop envelope encryption from U2 scope**

- **Earlier decision (Analyze Q-11):** Owner selected "Require envelope encryption" for real backup packages.
- **Revised decision (2026-11-29):** Owner has approved dropping envelope encryption entirely. U2 will store packages unencrypted on the local filesystem.
- **Material scope change:** This is a **security/privacy reduction** from the Analyze gate. Packages will contain user identity records, Storage object metadata, and application data in plaintext on disk.
- **Rationale provided:** None given; owner confirmed the change and approved proceeding with unencrypted storage.
- **Implications:** 
  - Eliminates KEK/KMS provider selection, key custody, rotation and recovery complexity.
  - Removes encrypted staging/temp file design as a risk.
  - Packages remain subject to filesystem access controls and O/S permissions only.
  - Future restore will read unencrypted package data.
  - Audit events will not contain encrypted package paths or key material.

**Decision 2: Accept <30 seconds maximum write-quiescence downtime**

- **Question:** What is the maximum downtime duration acceptable during backup (write-quiescence window)?
- **Owner answer:** Under 30 seconds.
- **Rationale provided:** None given.
- **Implications:**
  - Write pause must be coordinated, fail-closed and release safely across PostgreSQL, GoTrue and Storage within this bound.
  - Exceeding 30s requires owner re-approval.
  - Measurement required before implementation; representative synthetic benchmark is a follow-up.
  - If the disposable-stack experiment shows quiescence cannot be achieved within 30s, the owner must decide whether to extend the bound or reconsider the quiescence policy itself.

## Options considered and disposition

**Option 1: API-first with Vault Transit** — Rejected after owner decisions. KEK/Vault would have been selected here; now moot.

**Option 2: Allowlisted SQL and hybrid Storage with AWS KMS** — Revised to **Allowlisted SQL and hybrid Storage with no encryption**. This becomes the selected direction.

**Option 3: Proof-first, fail-closed U2** — Retained as a fallback if Option 2 feasibility cannot be demonstrated.

## Selected direction: Allowlisted SQL, hybrid Storage, no encryption, <30s quiescence

### Architecture summary

**Auth component:** Direct SQL `SELECT … FROM auth.users JOIN auth.identities` with explicit field allowlist (no password hashes, MFA, sessions, tokens). Single read-only `REPEATABLE READ` transaction for consistency. Must be tested against GoTrue v2.179.0 on a disposable local instance.

**Storage component:** Hybrid API+SQL approach. Use Storage API (`list-v2` pagination and per-object GET) to enumerate and retrieve all objects; use SQL queries to capture Storage bucket metadata, RLS policies and object metadata/versions from `storage.buckets` and PostgreSQL `pg_policies` catalog. Cross-validate byte counts and manifests.

**PostgreSQL component:** Application-owned data only. Explicit allowlist of My-CMS tables in the `public` schema, excluding platform-owned `auth.*`, `storage.*`, `realtime.*`, `supabase_functions.*` schemas. Captured via `COPY (SELECT …)` with explicit projections.

**Write quiescence:** Coordinated fail-closed sequence:
1. Drain application job queue and new requests (ingress pause).
2. Stop application, GoTrue and Storage writer services.
3. Acquire explicit PostgreSQL relation locks on all application-owned tables.
4. Verify no writers are active.
5. Begin capture (Auth, Storage, PostgreSQL read-only snapshots).
6. After capture completes or fails, release locks and restart services.

If any service cannot be paused or any lock cannot be acquired, fail closed (do not capture; report error). Measured downtime is a follow-up; <30s is the owner-accepted target.

**Package format:** ZIP archive in private local directory (`.aidlc/backups/` or similar, distinct from U1's staging). Includes versioned manifest, checksums, metadata contract and future-restore instructions. Unencrypted.

**Package lifecycle:**
- 30-day retention: packages expire after 30 days on disk.
- 365-day audit retention: metadata-only audit events (job ID, actor, start/end time, component status, error codes) logged separately.
- Cleanup and purge: reliable deletion and audit purge are follow-up implementation tasks.

### Feasibility assumptions

The following must be proven on a disposable pinned-stack experiment; if any cannot be established, this direction is infeasible and must return to the owner:

1. Auth allowlist query works on GoTrue v2.179.0: query does not error, returns all users and identities, excludes password hashes/MFA/sessions.
2. Storage API enumeration is complete: `list-v2` pagination with cursor tracking enumerates every object in every bucket without loss or skew.
3. PostgreSQL application-owned table inventory is accurate: exact list of tables, roles, extensions and large objects is established and validated.
4. All-writer quiescence is achievable and verifiable: a coordinated supervisor can pause all three services, acquire locks, verify no writes occur, and release safely.
5. Downtime is <30 seconds: a representative synthetic benchmark demonstrates the quiescence + capture cycle fits within the bound.
6. Crash recovery is safe: if capture crashes (timeout, OOM, killed), the incomplete package is quarantined and re-attempted; cleanup does not leave orphaned locks/processes.

## Gate rationale

The solution-direction gate is approved with owner decisions recorded. This is an AI-mode approval based on the following:

- **Scope requirements preserved:** real backup only, self-hosted only, three components required, application-owned PostgreSQL data, write quiescence, versioned metadata for future restore.
- **Owner scope change:** encryption dropped; <30s downtime accepted. These are recorded decisions that reduce scope complexity and are within the owner's authority.
- **Research evidence:** Auth export options researched (SQL preferred over API for field-level control); Storage API and metadata capture identified; quiescence/crash recovery path sketched.
- **Feasibility risk accepted:** Auth permissions, Storage completeness, all-writer quiescence and downtime are unproven. This is the disposable-stack experiment candidate; it is not approved as production-ready. Implementation must follow proof of feasibility.
- **Approval boundary:** This direction is approved for research and proof-of-concept only. No live quiescence, real capture, package persistence or deployment is authorized until feasibility is demonstrated and the owner re-approves for Develop/implementation.

## Open items

- [follow-up] Run disposable pinned-stack experiment: prove Auth query/completeness, Storage enumeration, PostgreSQL inventory and schema compatibility on the pinned versions.
- [follow-up] Test all-writer quiescence and release on all failure paths (timeout, cancellation, process kill, service restart). Measure downtime.
- [follow-up] Design and test crash-safe incomplete-package quarantine, cleanup, and retry logic.
- [follow-up] Benchmark representative synthetic byte/object profiles and validate <30s quiescence target is achievable; if not, return to owner for bound adjustment.
- [follow-up] Define versioned package manifest format, checksums, metadata contract and future-restore instructions (without executing restore in U2).
- [follow-up] Design reliable 30-day package expiry and 365-day audit purge implementation, compatible with current append-only audit trigger.
- [follow-up] Select and document local package directory, permissions, ownership and access controls.
- [follow-up] Decide: does U2 include any restore tooling/documentation, or only the package format contract?

## Residual risks after approval

- Auth schema coupling: direct SQL requires version-pinned GoTrue schema and must fail closed on mismatch.
- Storage completeness: API pagination and per-object GET are unproven to cover all objects/metadata under real data size/complexity.
- Quiescence infeasibility: if any writer cannot be paused/fenced, U2 scope is infeasible and must return to owner.
- Downtime overrun: if measured quiescence exceeds 30s, owner must decide whether to extend bound or reconsider quiescence entirely.
- Package corruption/loss: unencrypted local storage and reliable deletion/purge are new concerns; failures are higher-consequence without encryption.
- Audit compatibility: 365-day purge is unverified against current append-only audit trigger design.
