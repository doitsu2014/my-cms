# U2 success measures

- **Status:** Draft — Analyze / problem-framing. Numeric service levels are deliberately left open pending owner decisions.
- **Scope:** Real-data backup only; restore execution, package upload, preflight and target mutation are out of scope for this intent.
- **Source:** `docs/features/backup-restore.md` §§2.1, 4 (US-01/02/05/06), 5–8; U1 baseline in `.aidlc/knowledge/use-dtech-aidlc-to-develop-the-backup-and-restor.md`.

| Outcome | Observable measure | Threshold / decision still needed |
|---|---|---|
| Authorized backup can be requested for an allowed source | Authorized admin can select only server-configured source instances and create a uniquely referenced job; unauthorized and unknown-resource requests are refused without disclosing resources | Supported instance/hosting matrix (Q-04 and platform question), concurrency policy and rate limits |
| Real package completeness is truthful | A completed package contains real PostgreSQL, GoTrue/Auth and Supabase Storage objects/metadata, plus a versioned manifest and integrity metadata; missing, partial or unverified component data cannot be reported successful or offered for download | User selected all three required (2026-11-29); self-hosted Supabase only. Component export feasibility and acceptance tests still must be proven; unsupported/failed component means no complete package |
| Integrity is checked before retrieval | Package bytes correspond to the completed job and source; manifest and checksum verification pass before download; corrupted or incomplete packages are refused | Checksum/archive format, cryptographic authenticity/signing and key management (Q-11) |
| Capture consistency is explicit | Evidence and package metadata state the achieved consistency semantics; test demonstrates the stated behavior during concurrent writes or approved write quiescence | Consistency tolerance, quiescence allowance and cross-store consistency (Q-10) |
| Sensitive data is protected | Server-side authorization covers create/status/download; secrets, tokens, passwords and captured data are absent from logs, error bodies, audit fields and metric labels; staging/package access follows the approved encryption and access policy | Encryption at rest/in transit, key custody/rotation, retention, deletion, audit retention and production policy (Q-07/Q-11 and open audit-retention question) |
| Failures leave no misleading package | Injected component/export, storage, checksum, cancellation and cleanup failures produce a safe terminal failure; no partial artifact is downloadable; temporary data is reconciled/cleaned per an approved finite policy | Failure taxonomy, cleanup/retention limits, retry behavior and operational recovery targets |
| Performance is measurable and bounded | Report package size/bytes, duration per component, total duration, throughput, temporary-space use and resource use on a representative dataset; compare with owner-approved targets only after they exist | Representative dataset, max size, concurrency, RPO/RTO and performance targets P-01..P-05 |
| Local verification is repeatable | CI and local automated checks exercise relevant DB/Auth/Storage export paths and package integrity; an operator can reproduce an end-to-end backup and inspect a package without exposing production credentials | CI Docker/web coverage (U1 gap), supported environment, test credentials/data and any restore-drill expectation |

## Measures not claimed yet

- **Observed U1:** synthetic job accepted and terminates `incomplete`; it does not capture real data. This is a baseline, not U2 success.
- **Not measured / not approved:** RPO, RTO, maximum package size, throughput, completion deadline, retention duration, concurrent backups and acceptable data inconsistency. No numbers are inferred from U1 fixture limits or local performance tests.
- **User-provided scope (2026-11-29):** self-hosted Supabase only; PostgreSQL + GoTrue/Auth + Storage are all required; restore execution is excluded.
- **Not authorized:** production enablement or restore execution. Restore is not a U2 success criterion unless a later owner-approved scope change explicitly adds it.

## Open dependencies for context-and-risk

Resolve or assign an owner to: supported self-hosted distributions/versions and export feasibility for each required component; consistency and write quiescence; encryption/key policy; package destination/access; retention/deletion/audit; performance and recovery targets; release/CI/E2E evidence; and whether the package carries restore-compatibility instructions despite restore itself being out of scope.
