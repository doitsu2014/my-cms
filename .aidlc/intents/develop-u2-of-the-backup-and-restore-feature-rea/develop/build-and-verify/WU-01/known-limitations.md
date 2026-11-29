# WU-01 known limitations

1. The latest observed generated Compose run failed at PostgreSQL startup with exit code 3; health and SQLSTATE are unknown. The exact cause is not established and was not bypassed. An earlier attempt observed a GoTrue health-probe failure, not the latest result.
2. `cms_api`, `cms_background`, `gotrue`, `storage_api`, `postgres_direct`, and `storage_volume` remain unverified by fresh Compose evidence. No write/read/release/process-loss probes ran.
3. No Compose fence timing or full-capture timing was measured. The strict `<30s` requirement remains unproven for this unit.
4. The synthetic harness's observed 0 ms normal-release and 2 ms watchdog-recovery values remain synthetic-only and are not representative capture outage evidence.
5. The generated Compose fixture has no fixed host port publications; current probes use `docker compose exec`. It uses fresh isolated resources and does not read repository `.env` files or target an existing stack.
6. Cleanup uses a bounded trap and was executed after the observed attempt; cleanup claims are limited to the disposable project created by the script.
7. `cms-api-writer` is configured with `restart: always`, matching the process-loss assertion, but successful restart recovery remains unverified because Compose startup was blocked. The in-process watchdog simulation is not an OS process-crash proof.
8. Real capture, package persistence, gateway composition, export, restore, deployment and production use remain disabled and unreachable.
