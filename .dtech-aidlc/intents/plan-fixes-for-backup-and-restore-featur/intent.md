## Problem

The requester proposes planning fixes for backup and restore feature problems. A local manual run reached the signed-in Backup page at 375 × 812, but it showed “Backup is disabled. The backup configuration is invalid.” Diagnostics returned `HOST_NOT_ALLOWED` or `TLS_REQUIRED`; no backup package or restore was executed. The cause of `INVALID_CONFIG` and whether the policy errors reflect defects or intended safeguards remain unconfirmed. ([Manual run](../modernize-ui-backup-restore-page/manual-test-report.html); [backup configuration](../../../apps/api/domain_backup/src/domain/config.rs); [policy](../../../apps/api/domain_backup/src/domain/policy.rs))

The requester also reports a local API loopback/host transport mismatch, a mismatch between the default example anon key and the configured Supabase key, a missing tenant migration mount file that blocked Storage startup, a pooler script CRLF failure, unhealthy Storage/Studio/website services, and test setup changes. Their causes and whether each is a product, configuration, documentation, or test-environment issue are not yet established. The [deployment configuration](../../../deployments/docker-swarm/supabase/docker-compose.yaml) mounts a tenant migration and pooler script; this alone does not establish why the observed startup failures occurred.

The earlier [test report](../modernize-ui-backup-restore-page/test-report.md) records 199 passing web tests and a passing build, but lint failed because the existing ESLint flat configuration uses array-form `plugins`. The keyboard-only walkthrough and required responsive state checks were not completed. The later manual run reached the authenticated mobile page but did not complete functional actions or the required state coverage.

## Who

- Administrators who need to create and download backups and safely restore an approved target.
- Developers and testers who need a reproducible, isolated local environment to distinguish feature failures from setup failures and verify the workflow.

## Outcome

The observed blockers and verification gaps are investigated and resolved or explicitly classified with evidence, so the backup and restore workflow can be verified safely on an isolated local target without weakening its existing security and restore safeguards. Production is not used for this work.

## Signals of success

- A record identifies the cause and disposition of each reported configuration, transport, key, migration, CRLF, service-health and test-setup issue, distinguishing confirmed defects from expected safeguards or local-only conditions; unresolved items include evidence and an owner or decision needed.
- From a documented local setup, a signed-in administrator can reach an enabled Backup page and select the intended disposable instance; evidence records relevant service health and configuration without exposing secrets.
- On that isolated target, evidence shows backup creation and download, package upload and preflight, and a confirmed restore with a checked post-restore result. Upload and preflight do not change target data; rejected preflight or missing confirmation cannot start restore.
- Restore testing records the disposable target and isolation before any destructive operation, verifies that no production target is involved, and checks the existing recovery and failure safeguards against the [feature contract](../../../docs/features/backup-restore.md).
- The web lint command completes successfully, or its remaining blocker is explicitly recorded with evidence and a decision; the relevant automated tests and build results are recorded.
- Evidence covers the previously unchecked keyboard-only flow and the required 375 × 812 and 1280 px responsive checks across idle, running, failed, preflight-passed and preflight-rejected states, or records each remaining gap and its blocker.

## Out of scope

- Production access, production restore, and production data mutation.
- Treating every reported setup symptom as a product defect, or removing host, TLS, authorization, preflight, confirmation, recovery or isolation safeguards to make testing pass.
- Open questions: Which reported setup changes are reproducible from a clean local setup and should be retained? What specifically caused `INVALID_CONFIG` and the host/TLS errors? Which unhealthy services are necessary to verify this workflow? What evidence and ownership are required for any issue that cannot be resolved in this intent?
