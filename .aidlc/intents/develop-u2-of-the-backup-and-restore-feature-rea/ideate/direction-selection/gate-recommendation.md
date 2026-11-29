# Gate recommendation — solution-direction (AI approved)

**Status:** Approved. Direction selected with owner decisions recorded. Research is based on supplied component studies and repository/source observations. No live or disposable services were paused, no real data or provider credentials were accessed, and no capture, implementation, persistence, restore, merge or deployment was performed.

## Owner decisions (2026-11-29)

1. **Encryption scope reduction (Q-11):** Owner approved dropping envelope encryption. Packages will be stored unencrypted in the local filesystem. Packages contain user identity records, Storage object metadata, and application data in plaintext. This is a material scope reduction from the Analyze Q-11 requirement. No KMS/Vault provider selection is needed.

2. **Write-outage acceptance (Q-10):** Owner accepted a maximum downtime of **under 30 seconds** during write quiescence. This is an aggressive bound and feasibility testing is required, but it establishes the operational constraint for the all-writer pause/fence design.

## Researched options

Three options were researched during option-generation:

1. **API-first with Vault Transit.** GoTrue paginated Admin API user listing plus per-user identity retrieval; Storage API traversal and object GET plus SQL metadata/policy capture; coordinated fail-closed quiescence; envelope DEK wrapped by Vault Transit. **Rejected after owner decision:** encryption dropped; Vault complexity unnecessary.

2. **Allowlisted SQL and hybrid Storage with AWS KMS.** Version-pinned allowlisted reads of `auth.users` and `auth.identities`; Storage bucket/list-v2/object GET plus SQL metadata/policy; coordinated quiescence; envelope DEK wrapped by AWS KMS. **Rejected after owner decision:** encryption dropped; AWS/KMS custody/IAM/network dependencies unnecessary.

3. **Proof-first, fail-closed U2 with unencrypted local storage.** Use synthetic disposable fixtures only to test Auth, Storage, fence/recovery, streaming and metadata contract; no real-data path is enabled until the evidence and all-writer quiescence is complete; packages stored unencrypted to local filesystem with file ownership/permissions controls only.

## Selected direction

**Carry forward Option 3 as the approved solution direction for Develop:** synthetic-only proof-of-concept with unencrypted local packages. This direction:

- Preserves the owner's three-component requirement (PostgreSQL, GoTrue/Auth, Storage).
- Meets the write-quiescence policy (all-writer fence for capture).
- Reduces encryption controls to file-system-level permissions (no KMS/Vault provider).
- Enables feasibility testing before real-data commitment.
- Defers security/privacy implications of unencrypted plaintext packages to the owner and a security/privacy approver who must review and accept local plaintext package risks before Develop moves to real capture.

Raw `pg_dump` for Auth rows is rejected: table/schema filters cannot omit secret-bearing columns. Uncoordinated snapshots, cursor-only consistency, direct filesystem copy alone, optional components, or accepted skew are not acceptable alternatives under the owner's requirements.

## Evidence trace and feasibility gaps

**Observed in research inputs:**
- GoTrue v2.179.0 has paginated `GET /auth/v1/admin/users`, but no one-call atomic users-and-identities export; the list query does not eager-load identity associations.
- Direct SQL projections can omit excluded fields, but required role/grants and exact-schema queries have not been tested.
- Storage v1.60.2 has bucket enumeration, cursor-paged `list-v2` and individual object GET, but no all-bucket archive endpoint; API calls do not capture PostgreSQL policy definitions.
- U1's audit append-only trigger rejects row deletion/truncation, conflicting with straightforward 365-day purge.

**Observed limitations of evidence:**
- No disposable pinned-stack experiment, complete component reconciliation, permission validation, all-writer inventory, quiescence/fault-injection test, crash supervisor, streaming/memory test, or outage benchmark was performed.
- Source-level route existence is not proof of permissions, completeness or operational safety.
- Storage throughput figures are planning estimates only, not measurements.

**User-provided requirements (from Analyze gate):**
- Real backup only; self-hosted Supabase, initially pinned to PostgreSQL 15.14.1.132, GoTrue v2.179.0, Storage v1.60.2.
- All three components mandatory.
- Writes quiesced during capture; maximum downtime **under 30 seconds** (owner decision, 2026-11-29).
- Packages stored unencrypted in local filesystem (owner decision, 2026-11-29; scope reduction from Q-11).
- 30-day package retention and 365-day metadata-only audit retention.
- Exclude password hashes, MFA secrets/factors and active sessions; disclose lost credential continuity.
- Versioned metadata for a future restore consumer.
- No restore execution in U2.

## Residual risks and follow-ups for Develop

The following must be established before moving from synthetic proof-of-concept to real-data capture:

1. **Prove Auth allowlist/schema/grants on a disposable v2.179.0 instance:** verify paginated Admin API user list completeness, per-user identity retrieval, field allowlisting, and schema compatibility.

2. **Prove Storage object/metadata/policy completeness:** bucket enumeration, cursor pagination, all-object enumeration, metadata/policy SQL capture, byte reconciliation under verified completeness.

3. **Prove My-CMS PostgreSQL application-data inventory:** identify owned relations, dependencies, exclusions and schema boundaries; verify pg_dump or allowlisted SQL can capture without platform-managed schemas.

4. **Prove all-writer quiescence and < 30-second release:** design and test a coordinated maintenance supervisor that pauses PostgreSQL, GoTrue, Storage, all direct clients and volume writers; demonstrate safe release on success, error, timeout, cancellation and process crash; benchmark outage duration and confirm it meets the owner's < 30-second bound.

5. **Streaming and crash-safe package assembly:** replace Storage whole-body buffering; verify PostgreSQL, Auth, ZIP and AEAD bounded-memory streaming; test crash-safe incomplete-package quarantine and complete-only publication.

6. **Unencrypted local package security controls:** design file ownership, permission modes, directory placement, and local-access constraints; document the risk that plaintext packages can be read by any process or user with filesystem access; obtain explicit security/privacy approver review and acceptance.

7. **Package lifecycle and 30-day deletion:** design and test local filesystem package inventory, 30-day expiry enforcement, and verifiable secure deletion; verify no plaintext remnants (temp files, OS cache, swap).

8. **Audit retention at 365 days:** resolve incompatibility with current append-only audit trigger; design and test audit purge mechanism and immutability compatibility.

9. **Future-restore contract:** document versioned manifest structure, component integrity checks, and schema assumptions; U2 does not execute restore, but the manifest must be consumable by a future restore intent.

## Boundary

This approval:
- **Approves** the synthetic-only proof-of-concept direction for Develop, with unencrypted local package storage.
- **Authorizes** feasibility research on a disposable local pinned stack (Auth, Storage, quiescence, streaming, audit).
- **Does not authorize** any implementation involving real data, live service pause, real package persistence, download, restore, merge or deployment.
- **Does not authorize** moving from synthetic to real-data capture until all nine residual gaps above are closed and owner/security approvals are obtained.
- **Requires** explicit security/privacy approver review of plaintext package risks before real-data capture.

Auth password hashes, MFA factors/secrets and active sessions remain excluded; credential continuity is not preserved, and password recovery/reset plus MFA re-enrollment will be required.

## Open items

- [follow-up] Run authorized isolated disposable pinned-stack experiments: prove Auth, Storage, PostgreSQL application-data, and all-writer quiescence < 30 seconds.
- [follow-up] Prove streaming, crash-safe package assembly, local unencrypted storage security controls, 30-day deletion and 365-day audit purge.
- [follow-up] Obtain explicit security/privacy approver written acceptance of unencrypted plaintext local packages before moving to real-data capture.
- [follow-up] Define and verify future-restore-compatible package manifest structure.

## Sources

**Workflow research output:**
- U2 solution exploration workflow (Opus model, full analysis): GoTrue v2.179.0 Admin API research, Storage v1.60.2 API and schema research, all-writer quiescence feasibility study, streaming and encryption design notes, staged implementation options.
- Repository evidence: compose file pins, gateway backup CLI, U1 synthetic scope, existing audit mechanism.

**Decision and owner approvals:**
- Owner decision: drop envelope encryption, store packages unencrypted locally (2026-11-29).
- Owner decision: accept < 30-second maximum downtime during capture (2026-11-29).
