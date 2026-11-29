# WU-01 green verification — pinned Compose proof attempt

**Status:** Incomplete. The isolated proof harness was added and safely exercised, but generated-config Compose startup did not reach the required probes.

## Checks

| Check | Observed result |
|---|---|
| `dtech-aidlc config prerequisite check` | Passed; Docker prerequisite passed. |
| `dtech-aidlc ids check` | Passed; no unregistered identifiers. Six uncovered functions are reported by the registry check and are outside this WU-01 evidence update. |
| `cargo fmt --manifest-path apps/api/Cargo.toml -- --check` | Passed. |
| `cargo test --manifest-path apps/api/Cargo.toml -p domain_backup --test quiescence_harness --no-fail-fast -- --test-threads=1 --nocapture` | Passed: 5 tests. This is synthetic in-process evidence, not Compose evidence. |
| `bash -n apps/api/domain_backup/tests/pinned_compose_proof.sh` | Passed. |
| Latest observed generated-Compose run (240s hard timeout) | Harness exited with code 2 after the bounded PostgreSQL health wait. The PostgreSQL container itself exited with code 3; health and SQLSTATE are unknown. No write/read/release/process-loss probes or Compose timings ran. Trap cleanup ran. An earlier attempt failed at GoTrue health; that is not the latest result. |

## Image pins

Recorded tags only: `supabase/postgres:15.14.1.132`, `supabase/gotrue:v2.179.0`, `supabase/storage-api:v1.60.2`.

## Plane trace

| Story | Criterion | Function | Test/probe | Result |
|---|---|---|---|---|
| US-001 | AC-001 | FN-001 | generated Compose safety and pinned-image checks | Partial; tags recorded, startup blocked |
| US-002 | AC-002 | FN-002 | pinned Compose six-plane probes | Not run; startup blocker |
| US-005 | AC-006 | FN-002 | pinned Compose timeout/cancellation/process-loss/release probes | Not run; startup blocker |
| US-003 | AC-003 | FN-006 | package/export behavior | Not run; later unit |
| US-004 | AC-004, AC-005 | FN-001, FN-002 | readiness and quiescence composition | Not run; startup blocker |
| US-006 | AC-007 | FN-008 | restore behavior | Not run; out of WU-01 scope |

## Timing

No Compose fence timing or full-capture timing was measured. No strict `<30s` timing claim is made. Existing synthetic harness timings remain synthetic-only and do not satisfy representative outage evidence.
