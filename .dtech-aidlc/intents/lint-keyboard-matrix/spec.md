# Spec: lint keyboard matrix

## Requirements

Each item traces to the intent Problem or Outcome. Scope is the isolated local stack only (`local-test`, same-origin `/backup` overlay). Production is unused. Host, TLS, authorization, preflight, typed confirmation, recovery, and isolation safeguards stay as they are.

- **R1 Lint-clean web app (Problem: `pnpm lint` exit 1, 41 errors / 6 warnings; Outcome; Signal 1).** `cd apps/web && pnpm lint` exits 0. Every current ESLint error and warning is resolved, including unused `ArchiveRestore` in `apps/web/src/app/admin/backup/page.tsx`, `react-hooks/set-state-in-effect` at `page.tsx:40`, unused `useState` in `apps/web/src/app/admin/backup/components/job-detail.tsx`, and remaining findings in other app and test files. Findings are not waived because backup/restore jobs succeeded.
- **R2 Tests and build stay green (Outcome; Signal 2).** `cd apps/web && pnpm test` exits 0 with 199 passed, or a documented successor count with exit 0 if lint/keyboard tests add cases. `cd apps/web && pnpm build` exits 0.
- **R3 Keyboard-only authenticated walkthrough (Problem: keyboard walkthrough not done; Outcome; Signal 3).** A signed-in administrator completes backup/restore (or documented blocked steps) using keyboard only on `/admin/backup`. Evidence names the method (physical keyboard, Playwright `keyboard`/`press`/`type`, or equivalent). Orca mouse/eval is not the only path. Native `change` on radios and the confirmation field must fire from keyboard and from real user input, not only from in-page composed events.
- **R4 Ten-cell viewport matrix (Problem: incomplete 375×812 / 1280 px five-state set; Outcome; Signal 4).** Screenshots exist for idle, running, failed, preflight-passed, and preflight-rejected at both 375×812 and 1280 px (10 cells). Dedicated rejected-preflight captures are required (Start restore disabled is not enough). Re-running a successful `local-test` restore is optional and only if needed to capture a missing cell.
- **R5 Safeguards unchanged (Outcome; Signal 5; Out of scope).** No change that weakens host allowlisting, TLS/`X-Forwarded-Proto`, admin auth, preflight gate, typed target-id confirmation, recovery, or isolation. Start restore stays disabled without typed target confirmation. Upload and preflight still do not mutate target data. `apps/api/` and `apps/web/src/domains/backup.ts` are not changed unless a proven product bug blocks keyboard `onChange`; even then policy and payloads stay the same.
- **R6 Local disposable only (Out of scope).** No production access, restore, or data mutation. Storage IPv6 healthcheck false-unhealthy is optional and out of scope. The 226 ignored `domain_backup` testcontainers tests stay ignored and are not a product fail for this intent.

## Design

Fit existing backup UI (`apps/web/src/app/admin/backup/`) and the rest of `apps/web` ESLint findings. No new framework, toast library, or API. Style and safety remain as in `docs/features/backup-restore.md` (US-03, US-04, BR-05, BR-07) and the modernize-ui spec.

### Lint (R1)

1. Run `cd apps/web && pnpm lint` and treat the full report as the work list. Backup-named issues plus every other file in that report are in scope; do not leave unrelated app/test errors.
2. **`page.tsx`:** Remove unused `ArchiveRestore` (the icon already lives in `restore-panel.tsx`). Keep `useEffect(() => { void load(); }, [load])` as the instance fetch-on-mount. If `react-hooks/set-state-in-effect` still flags line 40, fix surgically: either satisfy the rule without introducing a data library (for example move the initial load into an event/`startTransition` pattern that still loads on first paint, or extract a small loader that the plugin accepts), or a one-line, documented `eslint-disable-next-line` on that fetch-on-mount only. Do not disable the rule for the whole app. Do not drop instance loading.
3. **`job-detail.tsx`:** Drop unused `useState` import (download already uses `toast`; no local download error state).
4. Other files: unused imports/vars, hook rules, `react-refresh`, TypeScript unused, test-only issues — surgical edits matching existing style. Do not weaken `eslint.config.mjs` (keep recommended JS, typescript-eslint, react-hooks latest, react-refresh). Do not add global ignores for source or tests except the existing `dist`.
5. No behaviour change from lint except removing dead imports/state.

### Keyboard (R3)

Primary files: `instance-selector.tsx` (radios inside `<label>` with `onChange={() => onSelect(instance.id)}`), `restore-panel.tsx` (file input, confirm `input`, Upload / Preflight / Start restore), `job-create-panel.tsx`, `job-list.tsx` (row select / refresh), `job-detail.tsx` (download).

- Tab order follows visual order: breadcrumbs, create instance radios, Create backup, jobs, restore instance radios, file, upload, preflight, confirmation, Start restore.
- Space/Enter activate buttons and radios; typing in the confirmation field is keyboard `input`/`change`.
- If a control cannot be reached or `onChange` does not fire from keyboard, fix the control (label `htmlFor`, `name` on radio groups, native `onChange`/`onInput`) without replacing native events with `eval` or synthetic-only handlers.
- Automated tests: add focused tests that `userEvent.keyboard` / `userEvent.type` select an instance radio and type the target id so `canStart` enables only when preflight passed and confirmation matches. Keep existing assertions for preflight gate, production block, and disabled Start restore.

Walkthrough evidence (local overlay `http://localhost:3002/admin/backup`, signed-in admin, instance `local-test`):

1. Sign-in and open Backup (keyboard).
2. Select instance, Create backup (or document block).
3. Observe job list/detail (idle/running/failed as available).
4. Restore: file picker via keyboard if the environment allows; otherwise document OS file-dialog limit and complete remaining steps by keyboard after a test-controlled file is already set.
5. Preflight; type target id; confirm Start restore remains disabled until the typed id matches.
6. Do not start a second restore unless a matrix cell requires it.

Method of record: Playwright keyboard APIs or a human keyboard log. Orca mouse/eval may assist screenshots but cannot be the sole proof that radios and confirmation work.

### Viewport matrix (R4)

Capture under `.dtech-aidlc/intents/lint-keyboard-matrix/manual-evidence/` (or successor path named in the test report). Viewport: 375×812 and 1280 px width (height 812 for mobile; desktop may be taller). Cells:

| State | How to obtain without weakening safeguards |
| --- | --- |
| idle | Backup ready, no in-flight job (reuse overlay; existing ready shots may be recaptured at exact viewports). |
| running | Start a backup or observe an in-progress job; do not disable polling. |
| failed | Historical failed job (e.g. prior `STORAGE_UNAVAILABLE`) or a safe failed job; do not break Storage URL to manufacture failure if a failed job is already listed. |
| preflight-passed | Upload a valid local-test ZIP, run preflight, verdict passed; Start restore still disabled until confirmation. |
| preflight-rejected | Upload or preflight a package that the API rejects (corrupt ZIP, unsupported path, or incompatible target). Capture the rejected verdict UI (`VerdictPanel` badge-error / “Preflight rejected”). Do not change server reject rules. A second restore is not required. |

At 375 px, no horizontal page scroll; tables stay in `overflow-x-auto`. Do not restyle cards beyond lint/keyboard fixes.

### Unchanged modules

- `apps/web/src/domains/backup.ts`, all `apps/api/domain_backup` policy (host, TLS, preflight, confirmation, recovery).
- Local compose overlay: empty `PUBLIC_BACKUP_API_URL`, nginx `/backup`, `Host` + `X-Forwarded-Proto: https`, `BACKUP_ALLOWED_HOSTS=localhost`, `storage_url=http://supabase-storage:5000`. Do not remove these to make UI tests pass.
- Storage IPv6 healthcheck: no required change.

### Interfaces and data

No public prop or API signature changes unless a keyboard bug requires an extra native handler on the same `onSelect` / `setConfirmText` path. No database or package-format change.

## Diagrams

Use case: administrator goals on Backup; lint is developer-facing.

```mermaid
flowchart LR
  Dev([Developer])
  Admin([CMS administrator])
  Dev --> UC0[Make apps/web pnpm lint exit 0]
  Admin --> UC1[Keyboard: sign in and open Backup]
  Admin --> UC2[Keyboard: select instance and create backup]
  Admin --> UC3[Keyboard: inspect jobs idle running failed]
  Admin --> UC4[Keyboard: upload and preflight]
  Admin --> UC5[Keyboard: type target id then start restore if needed]
  Admin --> UC6[Capture 10-cell viewport matrix]
  UC4 --> Passed[preflight-passed]
  UC4 --> Rejected[preflight-rejected]
```

Keyboard restore path (unchanged server gates).

```mermaid
sequenceDiagram
  actor Admin
  participant Page as AdminBackupPage
  participant Sel as InstanceSelector
  participant Restore as RestorePanel
  participant Domain as domains/backup.ts
  Admin->>Page: Tab to restore radios
  Admin->>Sel: Space/Arrow selects target
  Sel->>Restore: onSelect(id) via native change
  Admin->>Restore: keyboard file + Upload
  Restore->>Domain: uploadBackupPackage
  Admin->>Restore: Preflight
  Restore->>Domain: runBackupPreflight
  alt verdict rejected
    Domain-->>Restore: rejected + reason_code
    Restore-->>Admin: VerdictPanel rejected; Start restore disabled
  else verdict passed
    Domain-->>Restore: passed
    Restore-->>Admin: Start restore still disabled
    Admin->>Restore: type target id
    Restore-->>Admin: Start restore enabled only if confirmText equals targetId
  end
```

Lint work vs product surface.

```mermaid
flowchart TD
  Lint[pnpm lint 41 errors 6 warnings]
  Lint --> BackupUI[backup/page.tsx ArchiveRestore and set-state-in-effect]
  Lint --> JobDetail[job-detail.tsx unused useState]
  Lint --> Other[other app and test files in the same report]
  BackupUI --> Clean[pnpm lint exit 0]
  JobDetail --> Clean
  Other --> Clean
  Clean --> Tests[pnpm test exit 0]
  Clean --> Build[pnpm build exit 0]
```

No class, ER, or state-machine change: job and preflight states already exist.

## Acceptance criteria

- **AC1 (R1):** Given the current `apps/web` tree, when `cd apps/web && pnpm lint` runs, then the process exits 0 and reports no errors and no warnings. Unused `ArchiveRestore`, `page.tsx` set-state-in-effect, and unused `useState` in `job-detail.tsx` are gone or compliant.
- **AC2 (R2):** Given lint fixes, when `cd apps/web && pnpm test` runs, then exit 0 and 199 passed, or a documented higher count with exit 0. When `cd apps/web && pnpm build` runs, then exit 0.
- **AC3 (R3):** Given a signed-in administrator on the isolated Backup page, when the walkthrough uses only keyboard (method named in evidence), then instance radios and the confirmation field update from native keyboard events; Start restore stays disabled until the typed target id matches; Orca mouse/eval is not the only recorded path.
- **AC4 (R3, R5):** Given preflight has not passed or confirmation does not match the target id, when the administrator uses keyboard only, then Start restore remains disabled and no restore job starts.
- **AC5 (R4):** Given the local overlay, when evidence is collected, then ten screenshots exist: idle, running, failed, preflight-passed, preflight-rejected × 375×812 and 1280 px. Rejected-preflight shots show the rejected verdict, not only a disabled button.
- **AC6 (R5, R6):** Given this intent’s diff, when reviewed, then `apps/api/` policy, host/TLS checks, and `domains/backup.ts` contracts are unchanged (except an allowed no-op if unused); production was not used; Storage IPv6 healthcheck work is absent or explicitly marked optional.
- **AC7 (R5):** Given `eslint.config.mjs`, when lint is made to pass, then recommended configs are not gutted and source/tests are not globally ignored to hide findings.

## Risks

- **Lint vs React 19 `set-state-in-effect` (compatibility).** Fetch-on-mount in `page.tsx` is valid product behaviour. A naive “remove the effect” would skip instance load and break backup. **critical:** keep load-on-mount; prefer a targeted disable or an equivalent that still loads instances.
- **False-green lint.** Disabling plugins or ignoring `**/*.{ts,tsx}` would satisfy the command without fixing issues. **critical:** AC7 forbids that.
- **Keyboard vs automation (compatibility).** Orca mouse did not always fire radio `onChange`. Replacing native `onChange` with click-only or `eval` would hide the defect. **critical:** native events remain the product path.
- **Safeguard regression (security).** Loosening host/TLS, empty confirmation, or skipping preflight to ease screenshots. **critical:** R5 / AC4 / AC6. Confirmation and preflight stay server-enforced.
- **Data (isolation).** Capturing “running” or a new restore on the wrong instance. **critical:** `local-test` only; production unused.
- **Rejected-preflight capture.** Using a production target or mutating server reject rules. Use a bad/incompatible package on `local-test` only.
- **File input keyboard.** OS file dialogs may not be fully keyboard-automatable; document the limit rather than injecting files via page `eval` as the only proof of the rest of the flow.
- Storage IPv6 healthcheck: not a close criterion; do not spend the intent on it.
- **Regulated:** none (no production PII change in this intent). Local backups may contain disposable test data; do not copy packages off the isolated stack into public artifacts beyond existing test-report practice (no secrets).

Rollback: revert the web lint/keyboard commits; overlay compose and API policy stay as on the parent branch. Tests: `pnpm lint`, `pnpm test`, `pnpm build`, plus the keyboard walkthrough and 10-cell evidence on the existing manual-test overlay.

## Skills applied

- dtech-aidlc-design (this stage)
- CLAUDE.md (surgical changes; no speculative features; no extra configurability)
- docs/features/backup-restore.md (preflight, confirmation, isolation)
- .dtech-aidlc/lessons.md (do not waive lint; do not remove host/TLS; same-origin `/backup`; Storage origin)
- none of brand, security-review, or UX plugin skills were loaded as organization skill packages (no matching skill files in-repo beyond the above)
