# WU-01 red evidence — Capture safety foundation and quiescence

- **Stage:** Develop / red-tests
- **Status:** Focused behavioral red recorded; no implementation has been performed for WU-01.
- **Provenance:** Test authored and run locally on 2026-11-29 against the existing U1 Rust crate and a deliberately permissive test shell. This artifact records observed output only; all broader quiescence and capture claims remain unverified.
- **Baseline:** U2-wide existing-suite baseline recorded at [`../../baseline.md`](../../baseline.md).

## Test-first evidence

1. Added only the test and a minimal permissive function shell `real_capture_requested` in `apps/api/domain_backup/src/domain/config.rs`; shell returns `true` regardless of input.
2. Ran formatting check first: from `apps/api`, `cargo fmt --all -- --check` passed.
3. Ran focused test: from `apps/api`, `cargo test -p domain_backup ts001_real_capture_is_disabled_unless_explicitly_enabled --no-fail-fast`.
4. **Observed result:** exit 101, 0 passed, 1 failed, 376 filtered out. The failure was the behavioral assertion `!real_capture_requested(|_| None)` (missing enable flag was not disabled). The test compiled and ran; failure was not caused by setup, compilation, import, or formatting.
5. Removed the permissive shell after recording this red evidence. No production behavior was changed in this red-tests step.

## Scope and safety

- TS-001 is a public security/config boundary and is appropriate for test-first.
- TS-002/TS-003 (complete writer fencing, timeout, cancel, crash recovery, and safe release) are integration/failure-injection requirements. Existing U1 has no quiescence implementation to exercise, and no disposable pinned-version stack proof has been performed. They are planned for implementation and synthetic disposable verification in build-and-verify; they are not represented as passed or as observed red tests here.
- No live service was paused; no database or Storage API was called; no credentials or real-user data were accessed.
- The strict `<30s` end-to-end write-outage target and complete all-writer inventory remain unverified and are hard stop conditions. This test run does not enable real capture or authorize future real-data use.
