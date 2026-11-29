# U2 problem statement

- **Status:** Draft — Analyze / problem-framing; no solution direction or implementation approval.
- **Intent:** Develop U2 of the backup and restore feature, focused on **real-data backup only**, building on the completed synthetic-only U1.
- **Primary source:** `docs/features/backup-restore.md` (registered source `feature-backup-restore`), especially §§1–8, §14.3.
- **Prior outcome:** `.aidlc/knowledge/use-dtech-aidlc-to-develop-the-backup-and-restor.md` records that U1 is localhost-only, synthetic-only, administrator-only and database-slice; it has no real-data capture, upload, restore or download.

## Problem

My-CMS has a working U1 workflow that creates and monitors synthetic jobs, but it does not protect real CMS data. The feature specification’s target is a verified backup package for an authorized My-CMS/Supabase instance. Its stated data categories are My-CMS PostgreSQL data, GoTrue/Auth identity data, Supabase Storage object bytes and metadata, and package integrity information. The specification warns that package completeness and platform capabilities must be verified and that an incomplete package must not be presented as restorable (`docs/features/backup-restore.md` §§1.1, 2.1, 4 / US-02). Exact supported hosting/platform versions and several operational/security policies remain open (§8 and §14.3).

**User-provided scope decisions (2026-11-29):** U2 is **real backup only** (no restore execution), supports **self-hosted Supabase only**, and a backup counts as complete only when **PostgreSQL, GoTrue/Auth and Supabase Storage objects/metadata are all captured and verified**. This narrows the feature specification's broader backup-and-restore workflow; artifacts must not claim to implement restore. Whether to include restore-compatible instructions/tooling in the package remains open. The user’s three scope decisions are recorded; implementation/production authorization is not implied.

## Who is affected

- System administrators: need to select an authorized source instance, initiate a real backup, track its result, and obtain a complete verified package.
- Operators: need actionable but safe failure information and evidence that packages are intact.
- CMS users: depend on the integrity and confidentiality of their My-CMS data; they do not directly operate the feature.
- Project owner / BA-Product: must decide the supported platform, data scope, acceptable consistency, security/retention policy and operational targets before a solution can be approved.

## Current pain

The current U1 job ends truthfully as `incomplete` because Auth and Storage are unavailable and the database capture is synthetic. It writes no real post rows, Auth identities, or Storage objects, and has no downloadable real package. This is directly confirmed by the U1 record and `docs/features/backup-restore.md` §14; it is not a claim that U1 failed its approved scope.

## Desired outcome

An authorized administrator can request a real backup for a server-configured source instance and, only after every required component in the owner-approved U2 scope is captured and independently verified, retrieve the corresponding package. If any required component is unavailable, inconsistent beyond the approved tolerance, or fails integrity checks, the operation must fail safely and must not expose a partial package as a successful backup. Backup and download must be authorized server-side; secrets and captured content must not leak through logs, errors, audit metadata or metrics.

Restore, upload, preflight, target-instance modification and production rollout are explicitly outside this U2 request. No solution approach, storage provider or platform support matrix is selected at this stage.

## Material open questions

These remain unresolved inputs for `context-and-risk`; they are not implementation decisions:

1. Which self-hosted Supabase distributions and versions are supported? The hosted product is out of scope; export APIs/SQL access available in self-hosted deployments still need verification.
2. What consistent-capture guarantee is required while PostgreSQL, Auth and Storage change? Is maintenance/write quiescence allowed; what is the measured cross-component skew?
3. What package destination, encryption-at-rest/in-transit model, key ownership/rotation, access control, retention, deletion and audit policy are approved?
4. What size, duration, concurrency, RPO/RTO and completion/performance targets apply? No numeric target is invented here.
5. Should a backup-only package carry restore-compatible manifest/instructions or tool metadata, and what must be deferred to a separate restore intent? No restore execution is in scope.
6. What CI, E2E, security review and backup-integrity evidence is required before future production use? U1's CI does not run Docker-backed or web tests (U1 knowledge record).

## Sources and provenance

- **User-provided:** U2 is “real data backup”; the user selected “Real backup only”, “Self-hosted only”, and “All three required” (PostgreSQL, Auth and Storage) on 2026-11-29. Restore execution is excluded.
- **Observed requirements:** `docs/features/backup-restore.md` §§1–8 specify database, Auth, Storage, package integrity, fail-closed completeness, authorization and security constraints; §14 says U1 remains synthetic-only and lists open questions.
- **Observed prior implementation:** `.aidlc/knowledge/use-dtech-aidlc-to-develop-the-backup-and-restor.md` and the U1 source/tests show what U1 implements; this is not proof that real capture works.
- **Assumptions:** None promoted to fact. Hosting mode, included components, consistency, provider, retention, encryption, targets and restore compatibility remain open.
