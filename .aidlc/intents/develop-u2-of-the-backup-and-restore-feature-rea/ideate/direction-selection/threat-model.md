# Threat model

**Status:** Direction-selection gate artifact for U2, based on approved owner decisions (unencrypted local packages, <30-second downtime acceptable).

**Scope:** Real-data backup capture of PostgreSQL application records, GoTrue/Auth user/identity data, and Supabase Storage objects/metadata into unencrypted local ZIP packages on the host filesystem. Package staging, 30-day local retention, and authorized local retrieval. No encryption-at-rest, no restore execution, no production deployment, no live/disposable service pauses conducted.

**Methodology:** STRIDE threat identification over backup data flow, trust boundaries, and package lifecycle.

## Assets

1. **My-CMS application data** (PostgreSQL public schema): user posts, comments, content records, relationships
2. **GoTrue/Auth user and identity records**: user IDs, emails, phone numbers, account status, identity provider associations, app/user metadata (excluding password hashes, MFA secrets, session state)
3. **Supabase Storage objects and metadata**: media files, bucket configuration, object access policies and RLS rules
4. **Package bytes on disk**: temporary staging files and final 30-day retained ZIP archives in a private local filesystem location
5. **Backup job state and audit log**: job lifecycle, initiator identity, completion status, error reasons, and package inventory (metadata-only, no package content)
6. **Package manifest and integrity metadata**: versioned contract, checksums, component inventory, schema identifiers for future restore compatibility

## Trust boundaries

1. **Within the self-hosted Compose stack** (PostgreSQL, GoTrue, Storage, gateway, backup service on localhost): all three services and the backup runtime share host networking and storage; a compromised service can read all three data sources directly.
2. **Between backup staging/retention storage and package consumers**: packages sit in an unencrypted local filesystem location accessible to authorized operators; filesystem permissions are the sole boundary.
3. **Between the application and the backup APIs**: the backup REST endpoint runs in the gateway; callers must authenticate as administrators; the API enforces authorization before job creation.
4. **Between audit events and persistent audit storage**: audit rows are written to a PostgreSQL append-only audit table; the trigger rejects deletion/truncation; audit rows contain metadata only (no package content, no credentials).

## Entry points

1. **REST API** (`POST /backup/jobs`): authenticated admin-only job creation; payload: job descriptor, no credentials
2. **Admin web UI** (`/admin/backup`): browser session via authenticated TLS; retrieves job status and results, initiates download
3. **PostgreSQL read-only export connection**: during capture, a configured read-only role connects to the database to export application and Auth data
4. **GoTrue Admin API**: service-role key used to enumerate users and identities over HTTPS from the localhost GoTrue service
5. **Supabase Storage API**: service-role key used to enumerate buckets and objects over HTTP/HTTPS from the localhost Storage service
6. **Local filesystem**: staging directory and package directory are accessible to the backup runtime and authorized operators
7. **Package download** (future): authorized local file access or secure download link (details deferred to Develop)

## Threats

| Element | STRIDE | Threat | Mitigation | Residual risk |
|---------|--------|--------|-----------|---|
| Application data export (PostgreSQL) | **S** Spoofing | Attacker injects false records during export by modifying queries or connection. | Use versioned allowlisted SQL queries; validate schema before export; fail closed on mismatch. All queries are stored in codebase and version-controlled. | Rogue `gateway` service role can still read all data; gateway code review and least-privilege role are relied upon. |
| Application data export (PostgreSQL) | **T** Tampering | Captured application data is modified during SQL streaming to staging. | Compute content hash/checksum over streamed bytes and store with package metadata; validate checksum before publication. | Staging files are unencrypted; local root/filesystem can still modify them. Host-level file integrity monitoring (not part of U2) is required. |
| Auth user/identity export | **D** Disclosure | Password hashes, MFA secrets, session tokens or other excluded credential material leak into the package. | Explicit allowlist of user/identity fields; never select excluded columns; test with canary token injection in both API and SQL paths; scan all logs/audit/metrics for leakage. | Direct SQL access to auth.users can still select `encrypted_password` if the query is compromised; least-privilege role without that grant reduces but does not eliminate the risk. |
| Auth user/identity export | **D** Disclosure | GoTrue service role key is leaked via logs, errors, metrics, trace attributes or audit rows. | Secret canary scan on all backend logs, error responses, metrics, audit row fields, and web bundle; never log credentials in raw form; redact API responses before audit. | Service-role key stored in `.env` can still be read by local processes/filesystem; host access control is relied upon. |
| Auth user/identity export | **R** Repudiation | Attacker claims they did not initiate a backup job and denies responsibility. | Audit row records authenticated initiator (admin user ID or service account), timestamp, job result and reason; administrator cannot delete audit rows due to append-only trigger. | Audit table itself is in the same database as application data; a database admin can still modify audit logic (Analyze risk RK-15 carries forward). |
| Storage object enumeration | **I** Information disclosure | Attacker enumerates Storage buckets/objects/metadata but stores them incompletely or with wrong associations. | Enumerate all buckets, then all objects per bucket, using cursor-paged API; validate the final object count matches the initial enumeration; fail if any bucket/object is unreachable. | Direct filesystem access to `/var/lib/storage` can bypass API enumeration; Storage service availability and RLS policy state at snapshot time are unverified. |
| Storage object enumeration | **D** Disclosure | Storage service-role API key is leaked. | Secret canary scan on backend logs, error responses, metrics, audit fields, and web bundle; never pass key in URLs or logs. | Storage service-role key stored in `.env` can be read by other local processes; host access control is relied upon. |
| Write quiescence | **D** Denial of Service (into the write-quiescence window) | Attacker keeps writing to PostgreSQL/GoTrue/Storage while quiescence is supposed to be held, introducing cross-component skew into the package. | Prove that every application writer, GoTrue write handler, and Storage object/config write operation is paused/blocked before capture starts; use separate durable supervisor to verify pause entry/exit; re-verify pause after capture if any writer could have restarted. | A writer not inventoried can still write; <30-second downtime is aggressive and may not be enough to prove quiescence on a slow/congested host. |
| Package staging | **D** Disclosure | Attacker reads unencrypted package bytes in transit from memory to disk. | Use streaming/chunked pipeline to avoid full-buffer materialization; never write complete package to plaintext memory before filesystem flush. Package bytes are still unencrypted on disk; filesystem permissions are the sole control. | RAM access, cold-boot attacks, and privileged process inspection can still read staging data; host security is relied upon. |
| Package staging | **T** Tampering | Attacker modifies staging files during ZIP assembly or deletes incomplete packages before they are quarantined. | Use atomic move (rename) from staging to final location only after integrity checks pass; use a quarantine/incomplete state for failed assembly; require explicit operator action to retry or abandon. | Staging directory is unencrypted and unencrypted; local root/filesystem can still modify files. File integrity monitoring is required (not part of U2). |
| Package retention | **R** Repudiation | Attacker claims a package was deleted after 30 days when it actually remains on disk. | Record deletion attempt in audit log (metadata-only); verify file removal from filesystem; alert if deletion fails; keep deletion attempt history. | Audit log cannot guarantee deletion was attempted; filesystem level cannot prove file was actually removed (overwritten vs. unlinked). |
| Package retention | **I** Information disclosure | Attacker recovers deleted package files via filesystem recovery/forensics after the 30-day expiry. | Use secure deletion (e.g., `shred`/`srm` or filesystem-level secure erase if available) for package bytes; multiple overwrite passes for sensitive data. Standard `rm` leaves blocks recoverable. | Secure deletion is not part of U2 Develop scope; details defer to implementation. SSD TRIM and wear-leveling complicate file recovery but cannot guarantee it. |
| Authorized retrieval | **I** Information disclosure | Authorized operator downloads unencrypted package; attacker intercepts the download in transit or on the operator's local system. | Use TLS for download over HTTPS if retrieved remotely; require local filesystem access for local retrievals; operator is responsible for secure local handling. | Download details deferred to Develop; end-to-end transit security and operator workstation security are outside U2 scope. |
| Authorized retrieval | **A** Authorization bypass | Attacker without admin role tries to retrieve or delete a package. | Enforce admin-only authorization on download and deletion endpoints; check authorization on every retrieval/deletion request. | Authorization is in-code; gateway role permissions must be verified in Develop; a compromised gateway can bypass all checks. |
| Audit trail | **T** Tampering | Attacker deletes or modifies audit rows to hide backup activity. | Use PostgreSQL append-only trigger (`BEFORE DELETE/UPDATE ON audit_backup RAISE EXCEPTION`) to reject any modification; audit rows cannot be deleted or changed. | Trigger logic is defined in migration and loaded on deploy; migration owner can still disable the trigger; audit table owner can truncate directly in emergency. |
| Audit trail | **D** Disclosure | Audit rows include sensitive data (package content, credentials, raw paths). | Audit fields: metadata only (job ID, timestamp, initiator ID, result code, reason, component inventory count, package checksum). Never log package content, secrets, or raw data. | Audit row schema is defined in migration; enforced at the database layer; a data-access compromise can still read audit row contents. |
| Future restore compatibility | **R** Repudiation | A future restore is attempted against a package, fails, and the owner claims U2 did not provide sufficient metadata. | Include versioned manifest in every package: schema identifiers, component checksums, format version, component inventory (table/bucket/object count and total bytes), required restore tool version and minimum Supabase versions. | Manifest is unencrypted; future restore readiness is not tested in U2 (restore intent is separate). Manifest schema design defers to Develop. |

## Residual risks and open items

1. **Unencrypted packages on disk** (approved scope reduction from Q-11): packages sit in plaintext on the host filesystem. Host access control, file permissions (mode 0700 on private staging directory), and filesystem-level monitoring are required. Secure deletion defers to implementation. Host security/policy approval at later gate.

2. **<30-second downtime tight constraint**: write quiescence across PostgreSQL, GoTrue and Storage must be verified and released within <30 seconds on the target hardware. This is aggressive; actual measured pause entry/exit/release time and feasibility on loaded hardware are unverified. Must benchmark representative load before Develop commit.

3. **Service-role keys stored in `.env`**: both GoTrue service-role key and Storage service-role key are environment variables. They are readable by any local process and by authorized filesystem access. Key rotation, least-privilege API scopes, and host hardening are organizational controls (not part of U2 implementation).

4. **No encryption-at-rest oversight**: packages are unencrypted at all stages (staging, retention, download). Data loss and unauthorized access on disk are managed by host/operator controls. Future encryption can be added as an optional enhancement but is not in U2 scope.

5. **Audit trigger can be bypassed by migration owner**: append-only audit trigger is set at migration time; migration owner (DBA/super-role) can disable or modify it. Trust in operator access control and change review process is required.

6. **Write quiescence supervisor design incomplete**: the mechanism to verify pause entry/exit, detect write attempts, handle timeout/kill scenarios, and release on failure is not yet designed. Feasibility and downtime depend on detailed design and testing. Defers to implementation-design and Develop.

## Mitigations for Develop and Launch

- **Credential canary scanning**: extend U1's bundle/API canary test to all new capture paths (SQL export, Auth API calls, Storage enumeration, audit write).
- **Disposable stack testing**: prove Auth allowlist/SQL grants, Storage completeness, and quiescence on a local pinned-version instance.
- **Secure deletion policy**: document or implement filesystem-level secure deletion for 30-day purge (details TBD).
- **Measured benchmarks**: representative dataset export, downtime measurement, and owner acceptance of <30-second constraint.
- **Audit schema stability**: document audit row fields and ensure their constraints prevent accidental data inclusion.
- **Host security review**: validate filesystem permissions, service-role key access, and local process isolation before any real-data package production use.

## Sources

- **STRIDE methodology**: Microsoft threat modeling framework applied to backup data flow, storage, and retrieval
- **U2 Analyze artifacts**: risk-register.md, quality-requirements.md, constraints-and-assumptions.md, evidence log
- **U1 security baseline**: bundle canary scan, API canary tests, threat-table T-01..T-14, credential leakage prevention
- **Approved owner decisions** (2026-11-29): drop envelope encryption, unencrypted local packages, <30-second downtime acceptable
