# User stories

## Users

- System administrator: operates authorized My-CMS/Supabase instances and needs to create and retrieve real backup packages.
- System operator / incident responder: monitors backup jobs and responds to failures.
- CMS users / data subjects: depend on the confidentiality and recoverability of their data; do not directly operate the admin feature.
- Project owner / BA-Product: decides supported data scope, risk policy and operational targets.
- Security/privacy reviewer: role to be identified by the project owner; reviews the protection of real data and secrets.

## Stories

### US-001 Select an authorized source
- Story: As a system administrator, I want to select a server-configured source instance, so that I can request a backup without choosing arbitrary endpoints or exposing credentials.
- Scope: in-scope
- Criteria: AC-001

### US-002 Create and monitor a real backup
- Story: As a system administrator, I want to create a traceable backup job and see its progress and safe outcome, so that I know whether the real data capture completed or needs attention.
- Scope: in-scope
- Criteria: AC-002, AC-006

### US-003 Obtain a complete verified package
- Story: As a system administrator, I want to retrieve a package only after all required approved components are captured and integrity-checked, so that I do not mistake a partial or corrupt archive for a usable backup.
- Scope: in-scope
- Criteria: AC-003

### US-004 Protect the backup package
- Story: As the system owner, I want backup retrieval and captured data protected by approved access, encryption, retention and audit controls, so that a real backup does not create an uncontrolled copy of sensitive data.
- Scope: in-scope
- Criteria: AC-004, AC-005

### US-005 Respond to backup failures
- Story: As a system operator, I want a safe component-level failure and cleanup/recovery reference, so that I can investigate an unsuccessful backup without secrets or data content appearing in diagnostics.
- Scope: in-scope
- Criteria: AC-002, AC-005, AC-006

### US-006 Keep restore as a separate decision
- Story: As the project owner, I want U2 to create and retrieve real backups without executing restore, so that target mutation and rollback policy are decided and verified separately.
- Scope: in-scope
- Criteria: AC-007

### US-007 Restore a package
- Story: As an administrator, I want to upload a package, run preflight, select a target and confirm restore, so that I can recover a configured instance.
- Scope: out-of-scope for U2; requires a separate owner-approved restore scope and decisions.
- Criteria: None in this intent; see `docs/features/backup-restore.md` US-03/US-04 and Q-04/Q-07/Q-10/Q-11.
