# U2 scope boundary — real-data backup, local unencrypted packages

**Approved by:** AI Orchestrator with owner scope decisions (2026-11-29)

**Status:** Direction-selection scope boundary. Owner decisions: drop envelope encryption (unencrypted local packages), accept <30 seconds max write-outage during quiescence. No deployment, real-data capture, merge or restore execution authorized by this document.

## In scope — U2 responsibilities

**U2 will:**
- Capture real application data from three mandatory components: PostgreSQL application-owned records, GoTrue/Auth user/identity records, and Supabase Storage objects + bucket metadata/policies.
- Use write quiescence (pause application, Auth and Storage writers) during capture to establish a fixed point in time (goal: <30 seconds total downtime).
- Export captured data to a local private filesystem ZIP package, unencrypted and plaintext on disk.
- Include a versioned, future-restore-compatible manifest contract specifying captured schema, component versions, timestamps and integrity checks.
- Provide a 30-day local package retention policy with automatic secure deletion after expiry.
- Maintain a 365-day metadata-only audit log (operation, actor, job ID, component outcomes, timestamps), persisting after package deletion.
- Publish a package-ready status when all three components are captured, verified and placed in the ZIP.
- Reject (fail closed) if any mandatory component cannot be completely exported; never silently omit a component.

**Component-level scope:**

| Component | Capture | Fields excluded | Consistency requirement |
|---|---|---|---|
| **PostgreSQL application data** | My-CMS-owned `public` schema tables and application-dependent objects (indexes, constraints, sequences). | Platform-managed `auth.*`, `storage.*`, `realtime.*`, `supabase_functions.*` schemas. | Captured within a single read-only database snapshot during write quiescence. |
| **GoTrue/Auth** | User identity and identity provider records for all users. Fields: `id`, `aud`, `role`, email/phone + confirmed states, app/user metadata (allowlisted), identity provider/ID/data, sign-in/lifecycle timestamps. | `encrypted_password`, confirmation/recovery/email-change/phone-change tokens, MFA factors/secrets, sessions, refresh tokens, active session state. | Captured via allowlisted SQL or Admin API during write quiescence. |
| **Storage** | All objects in all buckets; bucket metadata, object metadata, RLS/ACL policies. | No objects, metadata or policies are excluded under the owner's real-backup requirement. | Enumerated and downloaded during write quiescence; bucket/object configuration frozen. |

**Package format:** ZIP, unencrypted, plaintext, stored in a private local server-side filesystem directory (distinct from U1's staging directory). No S3, no encryption-at-rest, no HSM or external KMS required.

**Deployment constraint:** U2 remains off `main` and not deployed to production during this phase; it stays on the feature branch. No production use or merge is authorized. All work is local testing and disposable-instance verification only.

## Out of scope — U2 non-responsibilities

**U2 will NOT:**
- Execute restore, migrate data to a target, or modify any production/target system. (Restore is a future intent.)
- Implement package encryption/decryption or external key management (removed per owner decision 2026-11-29).
- Support multiple or nested snapshots, continuous/scheduled backups, or incremental updates. (All backups are on-demand full exports during job execution.)
- Enumerate or capture schemas outside the stated component boundary (e.g., platform-managed GoTrue/Storage schema internals).
- Merge code to `main` or deploy to production environments.
- Provide SLOs, RPO/RTO targets, or production availability guarantees. (U2 is an on-demand administrator-initiated tool, not a continuous/scheduled service.)
- Validate or prove future restore usability. (U2 designs the manifest contract; a future restore intent validates consumer compatibility.)

**Future decisions deferred to Develop:**
- Exact allowlisted Auth SQL query or identity enumeration via Admin API (Option A vs. Option B).
- Storage traversal strategy and concurrent parallelism bounds.
- All-writer quiescence supervisor design and failure-recovery paths.
- 30-day package deletion implementation and orphan reconciliation.
- 365-day audit log retention/purge mechanism compatible with append-only constraint.
- Supported PostgreSQL version scope (initially v15.14.1.132; patch/minor support boundary to be recorded).
- Measured job duration, storage bounds, and downtime on representative synthetic data.

## Scope rationale

**What changed from Analyze:**
- **Encryption dropped (owner decision 2026-11-29):** Analyze recorded envelope encryption as a user requirement (Q-11). The owner has now explicitly approved dropping encryption entirely and storing packages unencrypted on the local filesystem. This eliminates the KEK provider selection decision and simplifies staging, but increases the security boundary: package files on disk are plaintext and require filesystem permissions, not cryptographic protection.
- **Downtime ceiling set (owner decision 2026-11-29):** The owner has accepted <30 seconds maximum write-outage. This is an aggressive target that requires efficient quiescence supervisor implementation and fast component capture; it rules out slow per-object iteration or uncoordinated snapshots.

**What remains from Analyze (confirmed):**
- Three mandatory components (PostgreSQL + Auth + Storage).
- Self-hosted, initially pinned to observed Compose versions.
- Application-data-only PostgreSQL scope.
- Password hash/MFA/session exclusions from Auth.
- Future-restore-compatible manifest (without restore execution).
- Private local filesystem packages.
- 30-day package retention, 365-day audit retention.
- Write quiescence policy (now with <30s target).

**Why this boundary:**
- Unencrypted local storage is simpler to implement, verify and reason about than KMS integration, eliminating architectural complexity for U2 while preserving future extensibility.
- The <30s downtime ceiling is achievable with efficient capture if quiescence is coordinated fail-closed (application/API stop → database lock → capture → release). Longer downtimes can be measured in Develop and negotiated with the owner if the target proves infeasible.
- Three-component mandatory export prevents partial/incomplete backups that would have no restore value.
- Application-data-only PostgreSQL scope prevents silent schema coupling to platform-managed GoTrue/Storage internals and reduces complexity.

## Boundary statement

**This document does NOT authorize:**
- Real-data capture, persistence or download during Ideate.
- Implementation or code changes beyond this feature branch.
- Merge to `main` or deployment to production.
- Restore execution or modification of any target system.
- Changes to Analyze requirements without explicit owner approval (the encryption change is owner-authorized above; other changes require a written owner decision).

**This document DOES authorize:**
- Proceeding to Develop with this scope: unencrypted local ZIP packages, three mandatory components, <30s downtime target, versioned manifest contract.
- Feasibility research and disposable-instance testing to prove Auth export, Storage completeness, all-writer quiescence and crash recovery before real-data implementation.
- Measuring representative synthetic dataset sizes and downtime on a disposable stack before committing to production use.

## Next steps (Develop prerequisites)

Before any real-data code or capture, the development team must:
1. Prove Auth export (Option A: Admin API or Option B: allowlisted SQL) on a disposable v2.179.0 instance.
2. Prove Storage enumeration and object byte completeness on representative data.
3. Prove all-writer quiescence achievable within <30 seconds on a disposable pinned stack.
4. Design and test 30-day package cleanup and 365-day audit purge without data loss.
5. Measure representative backup duration, storage usage and downtime; document any constraints or owner decisions needed.

No real backup, merge or deployment occurs until these feasibility items are evidenced and approved.
