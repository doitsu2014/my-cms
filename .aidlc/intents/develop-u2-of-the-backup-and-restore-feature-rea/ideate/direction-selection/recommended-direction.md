# Recommended solution direction — U2 real-data backup

**Status:** AI gate recommendation (direction-selection); approved with owner decisions recorded 2026-11-29. This direction is approved for research and proof-of-concept only. No real-data persistence, capture, or deployment is authorized until further verification.

**Owner decisions (2026-11-29):**
- Q-11 (Encryption): **Drop envelope encryption requirement. Store packages unencrypted in local filesystem.** This is a material scope reduction from the Analyze-recorded requirement. No KMS, Vault, or key management is in scope for U2.
- Q-10 (Downtime): **Accept <30 seconds maximum write-outage bound** during quiescence. This is a policy decision; no measured baseline exists yet.

## Recommended direction

**Option 2 (Allowlisted SQL and hybrid Storage) — simplified for U2.**

Capture real-data backup using:

1. **PostgreSQL application data:** Direct SQL `SELECT … FROM public.*` using an explicitly reviewed and least-privilege read-only role, capturing only My-CMS-owned application tables and data needed by the product. Exclude platform-managed schemas (`auth.*`, `storage.*`, `realtime.*`, `supabase_functions.*`) from the SQL export.

2. **GoTrue/Auth:** Direct allowlisted `SELECT … FROM auth.users, auth.identities` using an explicitly reviewed schema query, in a single read-only `REPEATABLE READ` transaction. Export permitted fields only: user/identity IDs, emails, confirmed states, lifecycle/sign-in timestamps, vetted metadata. **Exclude:** password hashes, all tokens (confirmation/recovery/change/reauthentication/MFA/session), factors, factor secrets, WebAuthn credentials, active sessions, refresh tokens. Disclose that credential continuity is not preserved; users will need password recovery/reset and MFA re-enrollment after a future restore.

3. **Supabase Storage:** Enumerate all buckets; for each bucket, paginated cursor-based `list-v2` to retrieve all objects; download each object using authenticated Storage API `GET /object/{bucket}/{path}`. Capture bucket metadata and RLS policies using SQL `SELECT * FROM storage.buckets, storage.policies` with appropriate filters. No direct filesystem copy; metadata/policies must be explicitly captured.

4. **Consistency:** Coordinate write quiescence across PostgreSQL (My-CMS writes), GoTrue, and Storage using a fail-closed synchronous supervisor: drain application connections, stop application/Auth/Storage writers (or verify they are stopped), acquire explicit PostgreSQL relation locks over the reviewed My-CMS-owned relation inventory, capture independently, release. Measure and enforce <30 second maximum downtime window per owner policy.

5. **Package format:** Stream captured data to a ZIP file in the private local package directory (not U1's staging area). **No encryption.** Include versioned manifest (file inventory, checksums, schema versions, Auth credential-exclusion notice). Make the ZIP structure and manifest version-stable for a future restore intent to consume.

6. **Retention:** Delete package bytes after 30 days. Metadata-only audit events retained for 365 days.

## Why this direction

- **All three components required:** PostgreSQL + Auth + Storage, all captured.
- **Explicit field control:** Direct SQL allows column-level exclusion of password hashes and token secrets. API and SQL together give snapshot control without schema-coupled raw `pg_dump`.
- **Fail-closed:** Quiescence supervisor ensures writers are paused; if any writer cannot be fenced, capture fails rather than producing inconsistent skew.
- **Simplified envelope:** ZIP with manifest and checksums, no encryption overhead. Owner has accepted unencrypted local storage.
- **Testable:** Proof-first approach uses synthetic data/fixtures to validate quiescence, streaming, manifest contract and crash recovery before real data is captured.
- **Future-ready:** Versioned manifest and explicit exclusion/disclosure enable a future restore intent to validate compatibility without U2 executing restore.

## Assumptions that must be verified

Before any real-data persistence:

1. A least-privilege read-only PostgreSQL role can be created with access to My-CMS-owned `public` tables only, and can enumerate all required relations.
2. The allowlisted Auth query (`auth.users`, `auth.identities` with explicit columns) can execute in a disposable v2.179.0 instance and return the expected permitted fields without schema errors.
3. Storage bucket enumeration, cursor-paged `list-v2` per bucket, and individual object GET can capture every bucket and object in the fixture stack.
4. All-writer quiescence can be coordinated synchronously (application connection drain, Auth/Storage service stop, PostgreSQL locks) and released safely on timeout, cancellation, process kill, or partial component failure.
5. Downtime measurement confirms <30 seconds for a representative dataset on the local stack.
6. ZIP streaming with checksums and atomic quarantine/publish can be implemented without unbounded memory growth.
7. Package lifecycle (30-day deletion and 365-day audit purge) can be implemented as background jobs without violating the current append-only audit trigger.

## Proof-of-concept scope

Before this direction is implemented for real data:

1. **Disposable stack experiment:** Run on local compose with synthetic fixtures. Prove the read-only SQL role and queries work. Enumerate and capture all Storage buckets/objects. Verify quiescence entry/exit/recovery across all three components. Measure downtime.
2. **Fault injection:** Simulate timeout, cancellation, forced kill, and partial component failure during capture. Confirm safe recovery and no orphaned/incomplete packages.
3. **Streaming and storage:** Verify ZIP streaming with checksums, atomic publication (complete-only, no partial packages on disk), and 30-day expiry job.
4. **Future-consumer contract:** Define versioned manifest schema, Auth exclusion disclosure, and what a future restore intent must verify before consuming.

## Residual risks and follow-ups

- **Auth completeness not proven:** No live identity enumeration test; API pagination and per-user retrieval workload bounds unverified.
- **Storage at scale:** Cursor pagination can be slow for large bucket/object counts; throughput and memory estimates are planning-only, not measured.
- **Quiescence coordination:** No existing supervisor for synchronized multi-component pause/release; must be built and tested before live use.
- **Restore compatibility:** No consumer implementation to validate package structure or migration semantics; future restore will discover design issues.
- **Package accessibility:** No approval for who can download/retrieve packages; authorization controls are unspecified.
- **Audit purge vs. append-only:** Current audit trigger blocks row deletion; 365-day purge mechanism must be compatible with that constraint.

## Boundary

This recommendation approves the solution direction for research and proof-of-concept using synthetic data only. It does **not** authorize:
- Real-data capture or persistence without successful proof-of-concept
- Live writer pause (even under <30 second bound) without fault-injection validation
- Production deployment or merge to `main`
- Restore execution (future restore intent only)
- Any change from the confirmed three-component requirement (PostgreSQL + Auth + Storage)

The owner has approved unencrypted local storage and <30 second downtime as policy decisions. These narrow the technical scope but do not establish feasibility. All assumptions listed above must be verified in a disposable environment before real capture begins.
