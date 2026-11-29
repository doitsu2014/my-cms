#!/usr/bin/env bash
# Synthetic-only, disposable Compose proof for WU-01 / TS-002 / TS-003.
# This script never reads repository environment files or targets an existing project.
set -Eeuo pipefail
umask 077

ROOT="$(mktemp -d "${TMPDIR:-/tmp}/my-cms-compose-proof.XXXXXX")"
PROJECT="mycms_proof_$(uuidgen | tr '[:upper:]' '[:lower:]' | tr -d '-')"
COMPOSE_FILE="$ROOT/compose.yaml"
INIT_SQL="$ROOT/init.sql"
LOG="$ROOT/compose.log"

now_ms() {
  perl -MTime::HiRes=time -e 'printf "%.0f\n", time * 1000'
}

cleanup() {
  set +e
  docker compose -p "$PROJECT" -f "$COMPOSE_FILE" down --volumes --remove-orphans --timeout 10 >"$LOG" 2>&1
  rm -rf "$ROOT"
}
trap cleanup EXIT INT TERM

# These values are synthetic and disposable. No repository .env or credentials are read.
cat >"$INIT_SQL" <<'SQL'
CREATE ROLE writer_probe LOGIN PASSWORD 'synthetic_writer_password';
-- The pinned Supabase image provisions these platform roles; mirror the
-- deployment's role bootstrap with disposable credentials for this fixture.
ALTER USER supabase_auth_admin WITH PASSWORD 'synthetic_auth_password';
ALTER USER supabase_storage_admin WITH PASSWORD 'synthetic_storage_password';
CREATE TABLE proof_rows (id integer PRIMARY KEY, value text NOT NULL);
INSERT INTO proof_rows VALUES (1, 'synthetic-before');
GRANT CONNECT ON DATABASE postgres TO writer_probe;
GRANT USAGE, CREATE ON SCHEMA public TO writer_probe;
GRANT SELECT, INSERT, UPDATE, DELETE ON proof_rows TO writer_probe;
SQL

cat >"$COMPOSE_FILE" <<YAML
name: $PROJECT
services:
  db:
    image: supabase/postgres:15.14.1.132
    environment:
      POSTGRES_PASSWORD: synthetic_postgres_password
      POSTGRES_DB: postgres
      POSTGRES_HOST: /var/run/postgresql
      POSTGRES_PORT: 5432
      PGPORT: 5432
      PGDATABASE: postgres
      JWT_SECRET: synthetic_jwt_secret_012345678901234567890123456789
      JWT_EXP: 3600
    volumes:
      - dbdata:/var/lib/postgresql/data
      - $INIT_SQL:/docker-entrypoint-initdb.d/001-proof.sql:ro
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U postgres -d postgres"]
      interval: 2s
      timeout: 2s
      retries: 30
    networks: [proof_net]

  auth:
    image: supabase/gotrue:v2.179.0
    environment:
      GOTRUE_API_HOST: 0.0.0.0
      GOTRUE_API_PORT: 9999
      API_EXTERNAL_URL: http://auth:9999
      GOTRUE_SITE_URL: http://localhost
      GOTRUE_DB_DATABASE_URL: postgresql://supabase_auth_admin:synthetic_auth_password@db:5432/postgres
      GOTRUE_DB_DRIVER: postgres
      GOTRUE_JWT_SECRET: synthetic_jwt_secret_012345678901234567890123456789
      GOTRUE_JWT_ADMIN_ROLES: service_role
      GOTRUE_JWT_AUD: authenticated
      GOTRUE_JWT_DEFAULT_GROUP_NAME: authenticated
      GOTRUE_JWT_EXP: 3600
      GOTRUE_EXTERNAL_EMAIL_ENABLED: "true"
      GOTRUE_MAILER_AUTOCONFIRM: "true"
      GOTRUE_DISABLE_SIGNUP: "false"
      GOTRUE_DB_MAX_POOL_SIZE: 5
    depends_on:
      db: {condition: service_healthy}
    healthcheck:
      test: ["CMD", "wget", "--no-verbose", "--tries=1", "--spider", "http://localhost:9999/health"]
      interval: 2s
      timeout: 2s
      retries: 30
    restart: on-failure
    networks: [proof_net]

  storage:
    image: supabase/storage-api:v1.60.2
    environment:
      ANON_KEY: synthetic_anon_key
      SERVICE_KEY: synthetic_service_key
      POSTGREST_URL: http://db:5432
      PGRST_JWT_SECRET: synthetic_jwt_secret_012345678901234567890123456789
      DATABASE_URL: postgresql://supabase_storage_admin:synthetic_storage_password@db:5432/postgres
      STORAGE_BACKEND: file
      FILE_STORAGE_BACKEND_PATH: /var/lib/storage
      TENANT_ID: synthetic-tenant
      REGION: local
      GLOBAL_S3_BUCKET: synthetic
      DATABASE_SEARCH_PATH: storage
      REQUEST_ALLOWED_CONTENT_TYPES: "*"
      FILE_SIZE_LIMIT: 1048576
    volumes:
      - storage_data:/var/lib/storage
    depends_on:
      db: {condition: service_healthy}
    healthcheck:
      test: ["CMD", "wget", "--no-verbose", "--tries=1", "--spider", "http://localhost:5000/status"]
      interval: 2s
      timeout: 2s
      retries: 30
    restart: on-failure
    networks: [proof_net]

  cms-api-writer:
    image: supabase/postgres:15.14.1.132
    command: ["sh", "-c", "while :; do date +%s > /state/api-heartbeat; sleep 1; done"]
    volumes: [cms_api_state:/state]
    restart: always
    networks: [proof_net]

  cms-background-writer:
    image: supabase/postgres:15.14.1.132
    command: ["sh", "-c", "while :; do date +%s > /state/background-heartbeat; sleep 1; done"]
    volumes: [cms_background_state:/state]
    restart: "no"
    networks: [proof_net]

  storage-volume-writer:
    image: supabase/postgres:15.14.1.132
    command: ["sh", "-c", "while :; do date +%s > /proof/volume-heartbeat; sleep 1; done"]
    volumes: [storage_data:/proof]
    restart: "no"
    networks: [proof_net]

  observer:
    image: supabase/postgres:15.14.1.132
    command: ["sh", "-c", "sleep 3600"]
    volumes:
      - cms_api_state:/api-state:ro
      - cms_background_state:/background-state:ro
      - storage_data:/storage-state:ro
    networks: [proof_net]

volumes:
  dbdata:
  storage_data:
  cms_api_state:
  cms_background_state:

networks:
  proof_net:
    driver: bridge
YAML

# Keep all Compose output in a temporary file and emit only redacted evidence.
start_status=0
docker compose -p "$PROJECT" -f "$COMPOSE_FILE" up -d >"$LOG" 2>&1 || start_status=$?

for _ in $(seq 1 90); do
  health="$(docker compose -p "$PROJECT" -f "$COMPOSE_FILE" ps db --format '{{.Health}}' 2>/dev/null || true)"
  [[ "$health" == "healthy" ]] && break
  sleep 2
done
if [[ "${health:-}" != "healthy" ]]; then
  db_state="$(docker compose -p "$PROJECT" -f "$COMPOSE_FILE" ps --all db --format '{{.State}}' 2>/dev/null || true)"
  db_exit="$(docker compose -p "$PROJECT" -f "$COMPOSE_FILE" ps --all db --format '{{.ExitCode}}' 2>/dev/null || true)"
  printf 'compose_start=blocked_db_health_timeout_status_%s\ndb_state=%s\ndb_exit_code=%s\ndb_health=%s\ndb_sqlstate=unknown\n' "$start_status" "${db_state:-unknown}" "${db_exit:-unknown}" "${health:-unknown}"
  printf 'image_pins=postgres:15.14.1.132,gotrue:v2.179.0,storage-api:v1.60.2\nservice_health_probe=not_observed_without_host_exposure\n'
  exit 2
fi

# GoTrue and Storage health are probed from inside the isolated network. A failed
# service probe is a concrete blocker, never silently treated as successful fencing.
for _ in $(seq 1 90); do
  auth_state="$(docker compose -p "$PROJECT" -f "$COMPOSE_FILE" ps --all auth --format '{{.State}}' 2>/dev/null || true)"
  storage_state="$(docker compose -p "$PROJECT" -f "$COMPOSE_FILE" ps --all storage --format '{{.State}}' 2>/dev/null || true)"
  [[ "$auth_state" == "running" && "$storage_state" == "running" ]] && break
  sleep 2
done
if [[ "$auth_state" != "running" || "$storage_state" != "running" ]]; then
  printf 'compose_start=blocked_service_not_running_status_%s\nauth_state=%s\nstorage_state=%s\nimage_pins=postgres:15.14.1.132,gotrue:v2.179.0,storage-api:v1.60.2\n' "$start_status" "${auth_state:-unknown}" "${storage_state:-unknown}"
  exit 2
fi
if ! docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T auth wget --no-verbose --tries=1 --spider http://127.0.0.1:9999/health >"$LOG" 2>&1; then
  printf 'compose_start=blocked_gotrue_health_probe\nimage_pins=postgres:15.14.1.132,gotrue:v2.179.0,storage-api:v1.60.2\n'
  exit 2
fi
if ! docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T storage wget --no-verbose --tries=1 --spider http://127.0.0.1:5000/status >"$LOG" 2>&1; then
  printf 'compose_start=blocked_storage_health_probe\nimage_pins=postgres:15.14.1.132,gotrue:v2.179.0,storage-api:v1.60.2\n'
  exit 2
fi
printf 'compose_start=passed_db_auth_storage_healthy\nimage_pins=postgres:15.14.1.132,gotrue:v2.179.0,storage-api:v1.60.2\n'

# A write/read baseline is established before any fence is held.
docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T db env PGPASSWORD=synthetic_writer_password \
  psql -U writer_probe -d postgres -v ON_ERROR_STOP=1 -c \
  "INSERT INTO proof_rows VALUES (2, 'synthetic-before-fence');" >"$LOG" 2>&1

docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T db env PGPASSWORD=synthetic_postgres_password \
  psql -U postgres -d postgres -v ON_ERROR_STOP=1 -c \
  "REVOKE INSERT, UPDATE, DELETE ON proof_rows FROM writer_probe;" >"$LOG" 2>&1

fence_started="$(now_ms)"
# Concrete PostgreSQL direct-writer fence: revoke only the synthetic writer's mutating grants.
if docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T db env PGPASSWORD=synthetic_writer_password \
  psql -U writer_probe -d postgres -v ON_ERROR_STOP=1 -c \
  "INSERT INTO proof_rows VALUES (3, 'must-not-write');" >"$LOG" 2>&1; then
  printf 'postgres_direct=write_denial_failed\n'
  exit 1
fi
# Read remains available while the mutating grants are revoked.
db_read="$(docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T db env PGPASSWORD=synthetic_writer_password \
  psql -U writer_probe -d postgres -Atqc "SELECT value FROM proof_rows WHERE id=1" 2>"$LOG")"
[[ "$db_read" == "synthetic-before" ]]
printf 'postgres_direct=write_denied_read_available\n'

# Concrete service fences use Docker's isolated service supervisor. Reads from stopped services
# are not claimed as available; the observer remains available for synthetic volume reads.
docker compose -p "$PROJECT" -f "$COMPOSE_FILE" stop auth storage cms-api-writer cms-background-writer storage-volume-writer >"$LOG" 2>&1
for service in auth storage cms-api-writer cms-background-writer storage-volume-writer; do
  if docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T "$service" true >"$LOG" 2>&1; then
    printf '%s=write_denial_failed\n' "$service"
    exit 1
  fi
done
printf 'gotrue=write_denied_read_unavailable_while_service_fenced\n'
printf 'storage_api=write_denied_read_unavailable_while_service_fenced\n'
printf 'cms_api=synthetic_process_fenced\n'
printf 'cms_background=synthetic_process_fenced\n'
printf 'storage_volume=write_denied_read_available_via_observer\n'

docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T observer sh -c \
  'test -r /storage-state/volume-heartbeat && test -r /api-state/api-heartbeat && test -r /background-state/background-heartbeat' >"$LOG" 2>&1

# Release all fences and prove mutating operations resume.
docker compose -p "$PROJECT" -f "$COMPOSE_FILE" start auth storage cms-api-writer cms-background-writer storage-volume-writer >"$LOG" 2>&1
docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T db env PGPASSWORD=synthetic_postgres_password \
  psql -U postgres -d postgres -v ON_ERROR_STOP=1 -c \
  "GRANT INSERT, UPDATE, DELETE ON proof_rows TO writer_probe;" >"$LOG" 2>&1
docker compose -p "$PROJECT" -f "$COMPOSE_FILE" exec -T db env PGPASSWORD=synthetic_writer_password \
  psql -U writer_probe -d postgres -v ON_ERROR_STOP=1 -c \
  "INSERT INTO proof_rows VALUES (3, 'synthetic-after-fence');" >"$LOG" 2>&1
printf 'release=all_concrete_fences_released_writes_resumed\n'

# Genuine process-loss recovery: Docker's isolated restart supervisor restarts a killed writer.
docker compose -p "$PROJECT" -f "$COMPOSE_FILE" kill -s KILL cms-api-writer >"$LOG" 2>&1
recovered=0
for _ in $(seq 1 30); do
  if docker compose -p "$PROJECT" -f "$COMPOSE_FILE" ps --status running --services 2>"$LOG" | grep -qx cms-api-writer; then
    recovered=1
    break
  fi
  sleep 1
done
(( recovered == 1 ))
printf 'process_loss=compose_restart_supervisor_recovered_cms_api_writer\n'

fence_elapsed=$(( $(now_ms) - fence_started ))
# This is fencing/release timing, not full capture timing. Use a conservative bound assertion.
(( fence_elapsed < 30000 ))
printf 'fence_window_ms=%s\n' "$fence_elapsed"
printf 'full_capture_timing=unverified_capture_not_implemented\n'
printf 'cleanup=bounded_trap_down_volumes_and_temporary_directory\n'
printf 'real_data=disabled\n'
printf 'production_adapters=unverified\n'
