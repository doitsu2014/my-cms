# Acceptance criteria

> Draft for U2 problem-framing. Scope is real-data backup only; restore execution and target mutation are excluded. These criteria describe outcomes, not an approved design. User-provided scope decisions are: self-hosted Supabase only; PostgreSQL, GoTrue/Auth and Storage all required; restore execution excluded. Supported self-hosted versions, each export mechanism, consistency contract, security policy and numeric limits remain open for context-and-risk and later gates.

## AC-001 Authorized source selection
- Statement: The system shall allow an authorized administrator to initiate backup only for a source instance configured and permitted by the server.
- Rationale: A browser must not choose arbitrary database or storage endpoints.
- Source: `docs/features/backup-restore.md` US-01 and BR-01/BR-02; U1 establishes server-side admin/resource authorization.
- Story: US-001

### Scenario: list configured sources
- Given an authenticated administrator has access to one or more configured source instances
- When they open the backup workflow
- Then the system shows only those permitted instances with an unambiguous environment label

### Scenario: refuse unauthorized or unconfigured source
- Given a caller is not authorized or supplies an instance not permitted by server configuration
- When they list sources or request a backup
- Then the server refuses without disclosing another instance or accepting arbitrary connection details

## AC-002 Create a real-data backup job
- Statement: The system shall create a traceable job that captures real data from the owner-approved U2 component scope and accurately reports progress and outcome.
- Rationale: U1 creates only a synthetic fixture and ends `incomplete`; it does not meet the user-provided U2 goal.
- Source: User-provided decision “real backup only”; `docs/features/backup-restore.md` US-02, BR-03 and §2.1; U1 knowledge record.
- Story: US-002

### Scenario: accept authorized request
- Given an authorized administrator selects an eligible source instance
- When they request a backup
- Then the system returns a stable job reference and records the source instance and actor without exposing secrets

### Scenario: capture every required component
- Given the U2 component scope has been explicitly approved
- When a backup job completes successfully
- Then the package contains each required component and the manifest accurately identifies its scope and source

### Scenario: required component unavailable or partial
- Given any component required by the approved scope cannot be fully captured or verified
- When the job ends
- Then the job is not reported as a successful complete backup and no partial package is offered as a valid backup

## AC-003 Complete, versioned and integrity-verified package
- Statement: The system shall make a package available only after its approved contents, manifest and integrity information have been verified.
- Rationale: The feature specification requires manifest/checksum information and forbids representing incomplete or corrupt data as restorable.
- Source: `docs/features/backup-restore.md` §§2.1, 4 / US-02, BR-03, NFR integrity and ZIP-safety requirements.
- Story: US-003

### Scenario: verify package before availability
- Given all required capture components have completed
- When package assembly and integrity verification succeed
- Then the system records the format/version, component inventory, size and integrity result before making that job’s package retrievable

### Scenario: reject corrupt or incomplete package
- Given package assembly is incomplete or integrity verification fails
- When an administrator requests the package
- Then the server refuses retrieval and does not label it a valid complete backup

## AC-004 Authorized package retrieval
- Statement: The system shall allow retrieval only of a complete, verified package that the caller is authorized to access.
- Rationale: Backup packages contain sensitive real data and resource IDs must not provide an access bypass.
- Source: `docs/features/backup-restore.md` US-02/US-05, BR-01, BR-09 and U1 authorization baseline.
- Story: US-004

### Scenario: retrieve a verified package
- Given an administrator is authorized for a completed, verified backup job
- When they request its package
- Then the system returns exactly the package associated with that job and source instance

### Scenario: refuse unauthorized or non-ready retrieval
- Given a caller is unauthorized, the job is unknown/foreign, or the package is not complete and verified
- When they request package retrieval
- Then the server refuses without leaking package bytes, secrets or whether a foreign job exists

## AC-005 Protect captured data and credentials
- Statement: The system shall protect backup contents and connection credentials throughout capture, staging, packaging, retrieval and cleanup according to an explicitly approved policy.
- Rationale: Real backups include sensitive database, identity and object data.
- Source: `docs/features/backup-restore.md` US-05, BR-09 and NFR security; open questions Q-07/Q-11 and audit-retention question.
- Story: US-005

### Scenario: avoid secret and content leakage
- Given a backup job handles credentials and real data
- When it succeeds or fails
- Then logs, errors, audit metadata and metric labels contain no credentials, tokens, passwords or captured data content

### Scenario: apply approved protection and retention
- Given the owner-approved encryption, access, storage and retention policies are established
- When package bytes are staged, retained or deleted
- Then controls and audit evidence conform to those policies and unauthorized access is denied

## AC-006 State capture consistency and failure safely
- Statement: The system shall disclose the consistency achieved by a backup and fail safely when a required consistency or cleanup condition is not met.
- Rationale: The specification says not to call a package point-in-time unless consistency across database, Auth and Storage is proven.
- Source: `docs/features/backup-restore.md` §§2.1, 6 and open question Q-10; U1 lifecycle provides a baseline but not a real-data consistency guarantee.
- Story: US-006

### Scenario: describe achieved consistency
- Given the owner-approved consistency contract is defined
- When a package is created
- Then its metadata and user-visible result describe the achieved consistency and any permitted limitations

### Scenario: capture or cleanup failure
- Given capture, verification, staging cleanup or reconciliation fails
- When the job reaches an outcome
- Then the system does not claim a successful complete backup, does not expose an invalid package, and records a safe failure/intervention reference

## AC-007 Keep restore outside U2
- Statement: U2 shall not modify a target instance or execute restore operations.
- Rationale: The user selected real backup only; restore entails separate destructive and recovery decisions.
- Source: User-provided scope decision; `docs/features/backup-restore.md` US-03/US-04 and BR-04..BR-08 describe distinct upload, preflight, confirmation, target mutation, rollback and recovery behaviors.
- Story: US-007

### Scenario: backup operation does not restore
- Given an administrator completes any U2 backup workflow
- When the backup job or package is created/retrieved
- Then no target instance is selected or modified and no restore is initiated

## Open questions—not acceptance assumptions

Still open: supported self-hosted Supabase versions and verifiable export mechanisms for each required component; cross-store consistency and write quiescence; package destination/format and restore-compatible contents; encryption/key management; retention/deletion and audit retention; RPO/RTO; size/concurrency/performance limits; production/second-person approval; CI/E2E evidence. The component scope is user-decided (PostgreSQL + Auth + Storage all required), but feasibility is not yet evidenced. Refine criteria after the owner resolves or explicitly defers applicable questions; no numeric SLO, restore scope or production approval is implied.
