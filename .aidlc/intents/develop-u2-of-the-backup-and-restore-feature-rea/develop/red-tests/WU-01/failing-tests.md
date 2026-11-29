# WU-01 failing tests — Capture safety foundation and quiescence

- **Stage:** Develop / red-tests
- **Status:** Behavioral test-first run observed 2026-11-29; implementation not started.
- **Inputs:** `develop/implementation-design/{functional-design.md,interfaces-and-contracts.md,test-strategy.md,work-units.md,ids.json}` and Analyze acceptance criteria AC-001..AC-007.
- **Scope:** TS-001 is the highest-risk security/configuration boundary in WU-01. TS-002/TS-003 require an injectable quiescence contract/supervisor which does not yet exist in U1; the specific negative contract below was first added and run before adding any implementation.
- **Evidence:** [red-evidence.md](red-evidence.md).

## TS-001 — Real capture defaults and invalid configuration fail closed

Focused test added under `apps/api/domain_backup/src/domain/config.rs`, module `real_capture_config_tests`:

| Test | Criterion / function | Expected behavior | Observed |
|---|---|---|---|
| `domain::config::real_capture_config_tests::ts001_real_capture_is_disabled_unless_explicitly_enabled` | TS-001; AC-001, AC-005, AC-006; FN-001 | Missing/false U2 switch is disabled; explicit exact `true` is the only candidate enable request. | FAILED behaviorally against permissive stub: assertion `!real_capture_requested(|_| None)` failed. The test binary compiled and ran; this was not a setup/compile failure. |

Command from `apps/api`: `cargo test -p domain_backup ts001_real_capture_is_disabled_unless_explicitly_enabled --no-fail-fast` (exit 101; 0 passed, 1 failed, 376 filtered out). `cargo fmt --all -- --check` passed before the red run. The run specifically demonstrated that a missing switch was treated as enabled by the stub.

The failing assertion was captured before implementing the configuration behavior. Subsequent build-and-verify must replace the deliberately permissive shell with real validation and add cases for malformed values, unsafe root, and absent/non-positive bounds. No credentials or real data were used.
