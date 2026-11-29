# WU-01 regression report

**Status:** Blocked for WU-01 completion. Normal Rust regression passed; the newly required pinned Compose proof did not reach its probes.

## Baseline comparison

| Suite | Baseline | Current observed result | Difference / disposition |
|---|---|---|---|
| Rust normal workspace | 440 passed, 219 ignored | 455 passed, 219 ignored | No failures; current tree includes prior synthetic harness work. |
| Pinned Compose proof | No prior run | Latest observed generated-config run failed at PostgreSQL startup, exit code 3, health unknown, SQLSTATE unknown | Required operational evidence unavailable; no probes or timings ran. An earlier attempt failed at GoTrue health. |

## Commands observed

- `dtech-aidlc config prerequisite check` — passed; Docker available.
- `dtech-aidlc ids check` — passed; no unregistered identifiers.
- `cargo fmt --manifest-path apps/api/Cargo.toml -- --check` — passed.
- `cargo test --manifest-path apps/api/Cargo.toml -p domain_backup --test quiescence_harness --no-fail-fast -- --test-threads=1 --nocapture` — 5 passed; synthetic only.
- `cargo test --manifest-path apps/api/Cargo.toml --workspace --no-fail-fast` — 455 passed, 219 ignored.
- `bash -n apps/api/domain_backup/tests/pinned_compose_proof.sh` — passed.
- `bash -n apps/api/domain_backup/tests/pinned_compose_proof.sh` — passed after diagnostic-mode and UUID project-name changes.
- Latest observed `apps/api/domain_backup/tests/pinned_compose_proof.sh` run — hard 240-second timeout; exit 2; `compose_start=blocked_db_health_timeout_status_1`, `db_state=exited`, `db_exit_code=3`, `db_health=unknown`, `db_sqlstate=unknown`. No write/read/release/process-loss probes or Compose timings ran. An earlier attempt failed at GoTrue health; it is not the latest result.
- Cleanup: the bounded EXIT trap issued Compose down with volumes/orphans and the 10-second timeout, then removed only the harness temporary directory. Cleanup command was executed; no claim beyond the script's bounded cleanup action.
- Harness corrections in this refresh remove all fixed host port publications and configure `cms-api-writer` with `restart: always`, matching the killed-process restart assertion. Successful recovery remains unverified because the latest Compose run did not reach that assertion.

The prior full workspace attempt timed out after 600 seconds and was not rerun; it is unverified, not a test failure. No full workspace suite was run in this retry.
