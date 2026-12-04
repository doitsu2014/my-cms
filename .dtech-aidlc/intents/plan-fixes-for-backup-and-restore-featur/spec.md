# Spec: Plan fixes for backup and restore feature problems

## Requirements

- **R1 — Diagnose and classify** (Problem: disabled backup, policy errors and local setup symptoms; Outcome: evidence-based resolution). Reproduce or explicitly classify each reported issue: `INVALID_CONFIG`, `HOST_NOT_ALLOWED`, `TLS_REQUIRED`, loopback/host transport, anon-key mismatch, missing Storage tenant migration mount, pooler CRLF, Storage/Studio/website health, and prior manual setup changes. Distinguish product defect, documented safeguard, local-only configuration or unresolved hypothesis. Record redacted evidence, disposition, and an accountable owner or decision for each unresolved item. Retain setup changes only when justified by clean-local reproduction.
- **R2 — Reproducible enabled local setup** (Outcome and signals: enabled page and selectable disposable instance). Document and, only where evidence establishes a defect, fix the minimal configuration, setup, documentation or product behavior needed to reach an enabled signed-in Backup page and select the intended isolated instance. Determine which services are actually necessary, rather than requiring every service to be healthy.
- **R3 — Safe end-to-end verification** (Outcome and signals: backup, download, upload, preflight and confirmed restore). Verify these operations and their post-restore result on a positively identified disposable local target only. Preserve authorization, transport, preflight, confirmation, recovery and isolation safeguards; no production access or data mutation.
- **R4 — Verification gaps** (Problem: failed lint and incomplete manual checks; signals: tests, build, keyboard and responsive coverage). Resolve the web lint blocker or record evidence and a decision; record relevant test and build outcomes and exercise the keyboard-only workflow and both required viewports in all five required states, or record each outstanding gap and its blocker.

## Design

### Evidence and scope

The prior manual report confirms an authenticated 375 × 812 page displayed invalid configuration and diagnostic requests returned host/TLS policy errors; it confirms no backup or restore ran. The earlier test report confirms 199 passing web tests and a successful build in that run, and an ESLint flat-config `plugins` incompatibility. These are observed results, not proof of current root causes. `apps/web/eslint.config.mjs` composes imported recommended configurations; identify which resolved configuration supplies array-form plugins before changing it. The other reported symptoms are hypotheses until reproduced or corroborated; do not copy existing local secrets or assume existing manual overrides are correct.

Maintain an issue matrix in the implementation/test evidence: symptom, clean-local reproduction and sanitized evidence, actual cause, classification, minimal remedy or rationale, verification, and owner/decision for unresolved issues. Record the exact service and configuration dependencies actually exercised. Where clean reproduction is blocked, record the blocker rather than claim a fix. Do not print secret values, tokens, key material, full connection strings, private package contents, or environment dumps.

### Modules and interfaces

- Diagnose `apps/api/domain_backup/src/domain/config.rs` (`BackupConfig::load`, disabled status and validation), `domain/instance.rs`, and `handlers/status.rs` against runtime configuration and secret-file accessibility using redacted boolean/check results. `INVALID_CONFIG` is a generic projection, not a diagnosis. Change these only if a reproducible product defect demands it; preserve fail-closed behavior.
- Diagnose `apps/api/domain_backup/src/domain/policy.rs` and `handlers/http.rs` against the actual bind address, request path, Host, origin and trusted TLS termination. `deployments/docker-swarm/apps/docker-compose.yaml` documents proxied mode for non-loopback binding. Host/TLS denials may be correct; compare requests to the contract before classifying them. Never accept client-forged proxy headers or relax allowlists to make a test pass. Check `apps/web/public/config.js` and the deployment environment for browser/API endpoint and public anon-key alignment without recording key values.
- Inspect `deployments/docker-swarm/supabase/docker-compose.yaml` and its tenant migration and pooler mounts, `deployments/docker-swarm/supabase/volumes/pooler/pooler.exs`, repository file presence/line endings, and the reported manual-test compose overrides. Investigate Storage, Studio and website health and startup dependencies independently; distinguish required workflow services from unrelated failures. Do not assume the tracked compose mount proves the cause. Modify deployment files or local-setup guidance only if reproduced and justified; do not commit private keys or machine-specific overrides. Use `docs/features/backup-restore.md` and `docs/development/backup-restore-drill.md` as the safety and procedure baseline and update relevant guidance if the verified setup differs.
- Exercise `apps/web/src/app/admin/backup/page.tsx`, `components/instance-selector.tsx`, `components/restore-panel.tsx`, `components/job-detail.tsx`, `hooks/use-backup-status.ts`, and `apps/web/src/domains/backup.ts` through their existing interfaces. API flow is handled by `handlers/create_job`, `handlers/download`, `handlers/packages`, `handlers/preflight`, `handlers/restore`, and `lifecycle/restore_run.rs`; add focused regression tests alongside affected modules for any confirmed fix. Preserve public request/response contracts unless an independently justified compatibility decision is made.
- For lint, investigate `apps/web/eslint.config.mjs`, its imported plugin versions and `apps/web/package.json` scripts/lockfile; fix the smallest confirmed compatibility cause or record the blocker and decision. Run the relevant web and affected API tests and web build; record commands and outcomes.

### Local safety protocol

**Critical — human review required before destructive restore.** Record the disposable local target identifier, local endpoint and isolation proof, its non-production classification, and evidence that source and target are synthetic and disposable. Verify the registered instance and actual database/storage endpoints agree, no production network or credentials are involved, and the expected pre-restore data is present. Stop if identity, isolation, or the existing recovery mechanism cannot be established. Upload and preflight must not mutate target data. Test rejection and missing/mismatched confirmation without starting a restore. Only after successful preflight and explicit confirmation of the exact target may the existing restore path run; inspect terminal outcome and compare known synthetic database and storage markers with the captured package. Verify recovery/rollback and recovery-required safeguards using existing automated tests or safe fault injection in the disposable environment; do not induce an uncontrolled failure on a non-disposable target.

## Diagrams

```mermaid
flowchart LR
  Admin[Administrator] --> Page[Backup page]
  Tester[Local tester] --> Setup[Local deployment and diagnostics]
  Setup --> Config[Backup config and policy]
  Page --> Config
  Page --> Flow[Backup and restore handlers]
  Flow --> Target[Disposable local target]
  Tester --> Evidence[Redacted evidence and issue matrix]
  Flow --> Evidence
```

```mermaid
sequenceDiagram
  actor Admin as Administrator
  participant Page as Backup page
  participant Config as Backup config and policy
  participant Flow as Backup and restore handlers
  participant Target as Disposable local target
  Admin->>Page: Open page and select disposable instance
  Page->>Config: Check status and authorized instance access
  Config-->>Page: Enabled status and allowed instance
  Admin->>Page: Create and download backup
  Page->>Flow: Create job and download package
  Flow->>Target: Capture synthetic data
  Admin->>Page: Upload package and request preflight
  Page->>Flow: Upload and preflight
  Flow-->>Page: Verdict without target mutation
  Admin->>Page: Confirm exact target after passed verdict
  Page->>Flow: Start restore
  Flow->>Target: Restore under existing safeguards
  Flow-->>Page: Terminal outcome and recovery status
```

## Acceptance criteria

- **AC1 (R1):** Given each symptom in R1, when assessed against a clean local setup or existing corroborating evidence, then the issue matrix states reproduction/evidence, cause and classification, remedy or explicit unresolved blocker, and owner or decision for every unresolved entry. Policy errors are not called defects solely because they occurred. No secrets or credentials appear in evidence.
- **AC2 (R1, R2):** Given an enabled configuration that fails validation, when the validation path is diagnosed without exposing secret values, then the failed condition is identified or an evidenced blocker and owner are recorded; invalid configurations remain disabled. Given disallowed host, insecure/untrusted transport or unauthorized actor, when a backup operation is requested, then existing policy tests demonstrate denial.
- **AC3 (R2):** Given the documented isolated local setup, when a signed-in administrator opens Backup, then status is enabled and the intended disposable instance is selectable; service health, required dependencies and sanitized endpoint/configuration checks are recorded. If blocked, the unmet condition is explicitly recorded and the criterion is not marked passed.
- **AC4 (R3):** Given proof of disposable non-production target identity and isolation reviewed by a human, when a backup is created and downloaded and the package uploaded and preflighted, then the package is available, preflight has a recorded verdict, and synthetic target data markers before and after upload/preflight match.
- **AC5 (R3):** Given a rejected preflight or absent/mismatched typed target confirmation, when restore is attempted, then no restore starts and target markers remain unchanged. Given a passed preflight and exact confirmation on the reviewed disposable target, when restore completes, then terminal status and post-restore synthetic database and storage markers match the known package contents.
- **AC6 (R3):** Given existing recovery and failure safeguards, when relevant automated tests or controlled disposable-target fault tests run, then rollback and recovery-required outcomes and lock/isolation behavior remain enforced and their results are recorded; any untested safeguard is an explicit gap, not a pass.
- **AC7 (R4):** Run `pnpm lint`, `pnpm test`, and `pnpm build` from `apps/web/`, plus focused tests for any affected API modules. Record commands, exit codes and relevant sanitized output. Lint succeeds or the specific remaining blocker and required decision are recorded; failures are not represented as passes.
- **AC8 (R4):** Given an authenticated local administrator, when navigating the backup/restore flow using only the keyboard, then focus is visible, controls and confirmations are reachable and operable, and results are recorded; any untested step has a specific blocker.
- **AC9 (R4):** Given 375 × 812 and 1280 px viewports, when idle, running, failed, preflight-passed and preflight-rejected states are inspected at each width, then evidence identifies every viewport/state pair, checks clipping and page overflow, and verifies table scrolling remains internal where needed. Any missing pair has an explicit blocker and is not marked passed.

## Risks

- **Critical — destructive data loss and production crossover:** incorrect target registration, endpoint or credentials can overwrite real data. Human review and recorded local isolation are mandatory before restore; stop on uncertainty. Preserve typed confirmation, preflight, locks, rollback and recovery-required handling.
- **Critical — security boundary regression:** host, origin, TLS and administrator checks are deliberate controls. Test policy denials and trusted proxy boundaries; never solve local configuration by weakening them.
- **Data and privacy:** secret files, keys, tokens, connection strings, downloaded archives and logs can expose sensitive data. Use synthetic fixtures and redact evidence; do not embed credentials.
- **Compatibility:** deployment overrides, line-ending changes, dependencies or public API changes may affect existing environments. Fix only demonstrated causes, retain existing interfaces and add targeted regression tests; document any unresolved impact. Manual observations and prior green test results do not guarantee current reproducibility.

## Skills applied

- dtech-aidlc-design — stage brief and required spec structure; designer work performed directly under the active designer role.
