# WU-01 implementation — isolated pinned Compose proof harness

**Status:** Harness implementation added; WU-01 remains incomplete because the disposable Compose proof is blocked during generated-config startup.

## Changes

- Added `/Users/doitsu2014/workspaces/doitsu-technology/my-cms/apps/api/domain_backup/tests/pinned_compose_proof.sh`.
- The harness creates a fresh temporary Compose project, bridge network, temporary directory, and named volumes. It never reads repository `.env` files, credentials, existing volumes, or a running stack.
- All configuration and fixture data are synthetic throwaway values. Compose output is redirected to a temporary log and only redacted status labels are emitted.
- The required image tags are explicit in the generated Compose fixture: `supabase/postgres:15.14.1.132`, `supabase/gotrue:v2.179.0`, and `supabase/storage-api:v1.60.2`.
- The intended probes cover the six registered writer planes: `cms_api`, `cms_background`, `gotrue`, `storage_api`, `postgres_direct`, and `storage_volume`. The script includes concrete disposable process/service controls, PostgreSQL grant fencing, read checks, release checks, a Compose restart-supervisor process-loss check, and monotonic timing output.
- Cleanup is bounded through an `EXIT/INT/TERM` trap that runs `docker compose down --volumes --remove-orphans --timeout 10` and removes only the script's temporary directory.

## Observed execution

The latest observed run used generated configuration only and returned `compose_start=blocked_db_health_timeout_status_1`, `db_state=exited`, `db_exit_code=3`, `db_health=unknown`, and `db_sqlstate=unknown`. No exact cause is inferred. The harness no longer captures Compose logs; no startup blocker was bypassed. Project names use UUIDs for collision resistance, and fixed host port publications were removed because every probe uses `docker compose exec`.

The latest Compose run did not reach writer probes; no write/read/release/process-loss probe or Compose timing ran. `cms-api-writer` uses `restart: always` so the configured policy matches the assertion for recovery after a killed process, but successful process-loss recovery remains unverified. The synthetic in-process harness remains separate evidence only.

## Safety boundary

No real data, credentials, repository environment file, existing Compose project, shared network, shared volume, deployment, or production action was used. Real capture remains disabled and unreachable.
