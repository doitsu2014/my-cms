# U2 stakeholder map

- **Status:** Draft — Analyze / problem-framing.
- **User-provided scope decisions (2026-11-29):** U2 is real-data backup only; self-hosted Supabase only; PostgreSQL, GoTrue/Auth and Storage all required; no restore execution.
- **Sources:** `docs/features/backup-restore.md` §§1.2, 4, 8; U1 knowledge record `.aidlc/knowledge/use-dtech-aidlc-to-develop-the-backup-and-restor.md`.

| Stakeholder | Role / interest | Needs and concerns | Decision / involvement |
|---|---|---|---|
| System administrator | Direct operator of My-CMS/Supabase backup | Select an allowed source, initiate backup, follow status, download only a verified package, receive safe and actionable errors | Confirms operational workflow, instance eligibility, package usability and access requirements; exact permissions remain subject to policy |
| System operator / incident responder | Monitors backup health and responds to failures | Know whether a package is complete and intact, identify failed component safely, understand cleanup and recovery status | Provides operational requirements, alerting and incident-handling needs; not assumed to have restore authority |
| Project owner / BA-Product | Accountable for scope and risk acceptance | Decide supported platforms/versions, mandatory component scope, consistency, RPO/RTO, retention, encryption/key custody and production policy | Must resolve material open questions and approve a solution direction and any later production use |
| Security / privacy / compliance owner (role to identify) | Protects credentials and personal/customer data | Least privilege, encryption, data residency/retention/deletion, auditability and separation of secrets from package/logs | Reviewer/decision-maker to be identified by the project owner; no organization-specific role or policy assumed |
| CMS users / data subjects | Indirectly affected; their posts, identities and uploaded objects are protected | Confidentiality and recoverability of real data; avoid inconsistent or misleading backups | Beneficiaries, not direct feature operators; no user access to the admin backup workflow |
| Development / operations team | Builds and supports the workflow | Testable interfaces, supported export mechanisms, observability, bounded resources, repeatable CI and failure recovery | Supplies implementation and verification evidence; does not decide unresolved business/security policy by inference |

## Unconfirmed stakeholder details

- Named security/privacy approver, backup data owner and production release approver are not identified in U1 records; owner must name or assign them.
- The supported Supabase hosting modes and versions are undecided.
- Whether administrators may back up production, whether a second person must approve, and who may retrieve packages remain open.
- Restore operators and restore approval roles are not mapped because restore execution is outside U2.
