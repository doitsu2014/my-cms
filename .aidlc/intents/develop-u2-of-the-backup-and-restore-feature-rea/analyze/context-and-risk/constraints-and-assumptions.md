# Constraints and assumptions

**Status:** Draft — Analyze / context-and-risk gate artifact for U2 (real-data backup only).

**Sources:** `docs/features/backup-restore.md`, `PROJECT.md`, `docs/architecture/software-architecture.md`, U1 knowledge record, problem-framing artifacts, observed codebase at commit `00c6696`.

## 1. User-provided scope and policy decisions (2026-11-29)

These choices were stated by the owner in this conversation; they are requirements/preferences to carry into analysis/design, not technical feasibility confirmations, production authorization or evidence of implementation:

- **U2 is real-data backup only.** No restore execution, upload, preflight or target mutation. Restore remains a separate future intent.
- **Self-hosted Supabase only, initially targeting the pinned local compose versions observed in this repo:** PostgreSQL 15.14.1.132, GoTrue v2.179.0, Storage v1.60.2. Broader patch/minor support is not implied; the support boundary must be recorded and compatibility-checked.
- **Three components required for completeness:** PostgreSQL application data, GoTrue/Auth user and identity records, and Supabase Storage objects/metadata must all be captured and verified before a package is offered. Missing or partial component means no complete package (AC-002, AC-003, BR-03).
- **Auth credential exclusion:** do not include password hashes, MFA secrets/factors or active sessions. The package must disclose that credentials/MFA enrollment are not preserved; future account-access recovery (for example password reset/re-enrollment) needs a separately approved procedure. GoTrue may not expose all chosen user/identity fields; feasibility is still unverified.
- **Consistency policy:** quiesce writes during capture rather than accept cross-store skew. The ability to pause/fence all writers and release safely is still unverified; no live pause or point-in-time claim is authorized by this decision.
- **Package contract:** require a package designed to be restore-compatible for a future restore intent; restore is not executed in U2.
- **Destination/format preference:** private server-side local filesystem and ZIP package, not S3. The U1 `BACKUP_STORAGE_ROOT` directory is staging, not an approved completed-package store; choose/document a distinct private package location. Directory ownership/mode, archive safety, download controls and export/runtime feasibility still need design/evidence.
- **Encryption requirement:** envelope encryption is required for real package bytes. The KMS/provider, key custody, wrapping/rotation, recovery, access and plaintext temp-file policy remain unspecified; do not persist real packages until these controls are defined.
- **Package retention:** 30 days, then securely delete package bytes and related temporary artifacts according to an implemented, tested cleanup policy.
- **Audit retention:** 365 days for metadata-only audit events, then purge under a tested policy. This differs from package retention (30 days) and U1's current indefinite audit retention; migration/behavior changes require design and tests.

These decisions do not establish the three export paths are technically feasible, that package encryption/deletion works, that restore can consume the package, or that production use is approved.

## 2. Observed technical constraints

### 2.1 Platform and hosting

- **Observed** (compose file `deployments/docker-swarm/supabase/docker-compose.yaml`): The local stack runs self-hosted Supabase with PostgreSQL 15.14.1.132 (`supabase/postgres:15.14.1.132`), GoTrue v2.179.0 (`supabase/gotrue:v2.179.0`), Storage v1.60.2 (`supabase/storage-api:v1.60.2`).
- **Observed** (compose environment): Storage backend is `file` mode with path `/var/lib/storage` in the container. No S3 is configured locally.
- **Observed** (`PROJECT.md`, `docs/architecture/software-architecture.md`): My-CMS is designed for self-hosted operation. Push to `main` releases Docker images; backup U1 must stay off `main` until Launch (owner decision RK-16).
- **Constraint:** Supported Supabase self-hosted versions and distributions remain unspecified. The local compose versions are what U1 was verified against, not an approved support matrix for U2.

### 2.2 Database access

- **Observed** (`apps/api/gateway/src/backup_cli.rs`, environment): Gateway connects via `DATABASE_URL` as the `authenticator` role. PostgreSQL credentials include `POSTGRES_PASSWORD` shared across Supabase services.
- **Observed** (`apps/api/domain_posts/src/migrations/`): My-CMS tables live in the `public` schema and use SeaORM migrations. `domain_posts` owns `seaql_migrations`, other domains override to their own tables (`seaql_migrations_seo`, `seaql_migrations_backup`).
- **Observed** (`deployments/docker-swarm/supabase/volumes/db/99-my-cms-grants.sql`): The optional `pgvector` extension is created in `public`. GoTrue manages `auth.*` schemas; Storage manages `storage.*` schemas.
- **Constraint:** Which schemas and tables to include in a backup is undecided. My-CMS application data is clearly in scope; whether `auth.users`, `auth.identities`, `storage.objects`, `storage.buckets` and system metadata belong in the backup package or are managed separately is unresolved.
- **Assumption (to verify):** PostgreSQL export via `pg_dump` or SQL `COPY` commands is feasible for the authenticator or a service-role connection.

### 2.3 GoTrue/Auth access

- **Observed** (`apps/api/domain_user/src/handlers/supabase_admin_client.rs`): `domain_user` calls the GoTrue Admin API at `{SUPABASE_URL}/auth/v1/admin/users` using the `SERVICE_ROLE_KEY`. It reads and modifies `app_metadata` for user administration.
- **Observed** (grep results): The admin client does not currently read or export `encrypted_password`, `identities`, `factors` (MFA) or session data. It operates on individual users, not bulk export.
- **Constraint:** The user-provided scope requires GoTrue/Auth identity data. Whether the GoTrue Admin API supports bulk user export, whether password hashes and MFA factors are included, and whether a self-hosted instance allows such export remain unverified (Q-04).
- **Assumption (to verify):** GoTrue v2.179.0 Admin API or direct database access to `auth.*` schemas can export user identity data in a form that future restore can use. Password hash preservation and login continuity after restore are unconfirmed.

### 2.4 Storage access

- **Observed** (`apps/api/domain_media/src/handlers/supabase_storage.rs`): `domain_media` already uses the Supabase Storage API to list objects in buckets and download object bytes. It operates on individual objects, not bulk export.
- **Observed** (compose environment): Storage files sit at `/var/lib/storage` in the `storage` container. Bucket configuration and RLS policies are managed through the Storage API.
- **Constraint:** The user-provided scope requires Supabase Storage objects and metadata. Enumerating all objects across all buckets, downloading their bytes, and capturing bucket policies/RLS rules at a consistent point remain unverified. No bulk export mechanism is implemented in U1.
- **Assumption (to verify):** Storage v1.60.2 API or direct filesystem access can list and retrieve all object bytes, bucket metadata and policies. Consistency with database and Auth state is unaddressed.

### 2.5 Consistency and write quiescence

- **Observed** (feature spec `docs/features/backup-restore.md` §6, NFR consistency): The specification states "Không gọi là point-in-time nếu chưa chứng minh được sự nhất quán giữa database, Auth và object storage" (Do not call it point-in-time unless consistency between database, Auth and Storage is proven).
- **Constraint:** No mechanism exists to coordinate snapshots across PostgreSQL, GoTrue and Storage. Capturing them serially introduces cross-component skew. The owner selected **quiesce writes during capture** on 2026-11-29 (Q-10); whether the local self-hosted stack can reliably pause all relevant writers, how the quiescence window is established/released on failure, and how downtime is measured remain feasibility and impact questions.
- **User-provided decision (2026-11-29):** use write quiescence rather than accept undisclosed skew or assume a coordinated snapshot. This does not establish feasibility, authorize an operational pause in any live environment, or approve a downtime target. No point-in-time claim is made until quiescence across PostgreSQL, GoTrue and Storage is observed and verified.

### 2.6 Security and credentials

- **Observed** (`PROJECT.md`, `README.md` backup config, U1 knowledge record): Backup is administrator-only. Credentials (`SERVICE_ROLE_KEY`, `POSTGRES_PASSWORD`, connection strings) live in local `.env` files and must not leak into logs, errors, audit, metrics or packages (NFR security, BR-09, U1 T-01..T-14).
- **Observed** (U1 verification WU-15): Bundle canary scan and API canary tests verified zero credential leakage in U1.
- **Constraint:** Real-data capture requires `SERVICE_ROLE_KEY` for GoTrue/Storage access and database credentials for PostgreSQL export. Staging real data introduces new leakage surfaces. Package bytes contain sensitive user data and must follow an approved encryption, access, retention and deletion policy (Q-07, Q-11).
- **Assumption (to verify):** Real-data staging can be protected with approved encryption-at-rest, least-privilege access and bounded retention. Secrets remain server-side and never enter the package or browser.

### 2.7 Staging and resource limits

- **Observed** (U1 `README.md` backup config): U1 uses fixed limits: 256 MiB per allocation, 1 GiB total, 24 h expiry, 1 h grace, 10 min job deadline, 1 concurrent job. These are synthetic-fixture bounds, not production data measurements.
- **Observed** (U1 knowledge record): Real-data staging is explicitly disabled in U1 until cleanup/reconciliation after crash is proven (reliability design §10.2).
- **Constraint:** Real database, Auth and Storage data may far exceed synthetic limits. Temporary staging location, size bounds, duration limits, cleanup on failure and orphan reconciliation must be designed and verified before real capture is enabled.
- **Assumption (to verify):** A representative dataset size exists or can be estimated. Staging design meets bounded temp-byte, duration, expiry and cleanup requirements. Performance targets P-01..P-05 are decided after measurement.

### 2.8 Restore compatibility

- **Observed** (user-provided scope): U2 does not execute restore. Restore is a separate future intent.
- **Observed** (feature spec §2.1, item 5): The specification states packages should include "Restore: hướng dẫn và restore command/tool tương thích với định dạng package" (Restore: instructions and restore command/tool compatible with package format).
- **Constraint:** Whether U2 packages carry restore-compatible manifest/tooling metadata or only capture the data is unresolved. No restore implementation exists to validate package structure. Restore drill (§7, item 6) cannot happen without restore code.
- **Assumption (to verify):** Package format is chosen such that a future restore intent can use it. Completeness and integrity checks in U2 do not depend on executing restore.

### 2.9 CI and test coverage

- **Observed** (`.github/workflows/ci-my-cms.yml`, PROJECT.md, U1 knowledge record RK-09): CI runs `cargo test --all --all-features --no-fail-fast` without `--ignored`, so Docker-backed tests (most of `domain_backup` suite) do not run in CI. CI does not run web tests, lint or build.
- **Observed** (U1 final sweep WU-15, 2026-11-28): Local verification passed 440 Rust normal tests, 219 Rust ignored tests (Docker-backed), 183 web tests. All green on macOS with Docker available.
- **Constraint:** Backup verification depends on Docker testcontainers. CI does not currently prove backup tests pass. Adding Docker-backed and web tests to CI remains a U1 follow-up (RK-09).
- **Assumption (to verify):** Local Docker-backed test suite remains the verification path for U2 until CI is extended. E2E browser tests (E2E-ENV-01) are unresolved.

### 2.10 Delivery and deployment

- **Observed** (`PROJECT.md`, delivery rules): Behavioral changes use RED-GREEN-REFACTOR. Deployment changes include rollout, rollback trigger and post-deploy checks. Merging to `main` releases images.
- **Observed** (owner decision RK-16, 2026-11-28): U1 stays off `main` until Launch because backup migrations register unconditionally.
- **Constraint:** U2 work continues on a feature branch. No production deployment is authorized. Release and production policy remain U1 follow-ups (Q-07).

## 3. Explicitly open questions from U1

These remain unresolved and applicable to U2:

- **Q-04:** Auth and Storage backup/export mechanisms and self-hosted version support; restore execution remains out of U2.
- **Q-06:** RPO/RTO targets.
- **Q-07:** Production policy, second-person approval and who may retrieve packages.
- **Q-10:** Owner selected write quiescence; whether it can safely pause all PostgreSQL, GoTrue and Storage writers and the downtime remain unverified.
- **Q-11:** Encryption requirement is envelope encryption; provider, key custody/rotation, wrapping, recovery and access implementation remain undecided.
- **Q-12:** Toolchain and quality readiness at broader scope (CI Docker/web coverage).
- **Q-17:** Owner preference is private local filesystem + ZIP; exact path, manifest/checksum design, encryption integration, download controls and archive safety remain for design.
- **Q-18:** Representative dataset and capacity limits remain open; U1 synthetic limits are not reused.
- **Q-19:** Restore-compatible package metadata/instructions required; future restore execution remains outside U2.
- **Q-20:** Verification criteria before non-localhost use remain open.
- **Package retention:** Owner selected 30 days, pending implementation, deletion verification and applicable storage policy.
- **Audit retention:** Owner selected 365 days, pending design, purge behavior, immutable-audit compatibility and tests.
- **Performance targets P-01..P-05:** max size, duration, throughput, concurrency and RPO/RTO remain unset.

## 4. Additional U2 feasibility questions

- **Q-13:** Support the pinned local self-hosted versions initially: PostgreSQL 15.14.1.132, GoTrue v2.179.0, Storage v1.60.2. Compatibility with other patch/minor versions is not implied until tested.
- **Q-14:** Limit the direct PostgreSQL application-data export to My-CMS-owned `public` objects/data needed by the product; do not blindly dump platform-owned `auth.*`, `storage.*`, `realtime.*` or `supabase_functions.*`. Inventory My-CMS tables, required roles/extensions/large objects and schema dependencies; ensure Auth/Storage are captured via their own component mechanisms. The exact inclusion inventory remains for design.
- **Q-15:** Envelope encryption is required; never place password hashes, MFA secrets, tokens or connection credentials in the package unless a later explicit data-scope/security decision allows them. Bulk Auth export and the supported identity fields still need observed feasibility evidence; password-hash/MFA export policy remains open.
- **Q-16:** Enumerate and retrieve all Storage objects and metadata/policies through an approved safe mechanism; completeness and feasibility at representative scale remain unverified.
- **Q-17:** Owner prefers a private server-side local package directory plus ZIP; not S3. U1 `BACKUP_STORAGE_ROOT` is staging only, not approved package storage. Define a distinct private destination, versioned manifest, checksum/signature, archive safety, access controls and disk bounds.
- **Q-18:** No representative dataset has been measured. Package/staging capacity and job-duration limits must be derived from representative database, Auth-user and Storage-object counts/bytes; U1 limits do not transfer.
- **Q-19:** Future-restore-compatible versioned manifest and metadata are required; U2 must not execute restore or modify a target. Actual compatibility remains to be verified by a future restore intent.
- **Q-20:** No production/non-localhost use until approved verification criteria and restore-drill requirement are met. E2E-ENV-01 remains open; no browser or production evidence is implied.

## 5. What is NOT assumed

- **Not assumed:** That self-hosted Supabase export APIs exist or are documented.
- **Not assumed:** That password hashes can or should be exported.
- **Not assumed:** That cross-component consistency is achievable without write quiescence.
- **Not assumed:** That U1's synthetic-fixture limits apply to real data.
- **Not assumed:** That a complete backup is restorable without restore code being implemented and verified.
- **Not assumed:** That production deployment, encryption, retention or second-person approval policies exist or are decided.
- **Not assumed:** That CI will verify U2 without Docker-backed test coverage being added.

## 6. Summary

User scope decisions constrain U2 to real backup only, self-hosted only, three components required. Observed codebase provides building blocks: `domain_user` has GoTrue admin API access, `domain_media` has Storage object access, U1 has job lifecycle and staging reconciliation. Critical feasibility gaps remain: bulk Auth export mechanism, cross-component consistency, real-data staging design, package format, encryption, production policy and performance targets are all unverified or undecided. These gaps must be closed in Ideate solution-direction and Develop implementation-design before U2 implementation can proceed safely.
