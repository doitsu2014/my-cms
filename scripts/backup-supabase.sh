#!/usr/bin/env bash
# scripts/backup-supabase.sh
# Full offline backup of the self-hosted Supabase stack that runs under
# deployments/docker-swarm/supabase. Produces ONE timestamped folder holding
# everything needed to rebuild the instance on a fresh host:
#
#   1. db-<stamp>.dump          pg_dump -Fc of the `postgres` database
#                               (every schema: public, auth, storage, realtime, ...)
#   2. roles-<stamp>.sql        pg_dumpall --roles-only globals
#                               (supabase_admin, authenticator, anon, authenticated,
#                                service_role, supabase_storage_admin, ...)
#   3. storage-<stamp>.tar.gz   the `supabase_storage_data` volume (blob files only —
#                               never in the DB dump)
#   4. supabase.env             copy of supabase/.env (secrets; chmod 600)
#   5. SHA256SUMS               checksums for every artifact above
#
# Usage:
#   bash scripts/backup-supabase.sh [options]
#
# Options:
#   --out DIR          Backup root (default: <repo>/backups)
#   --keep N           Keep only the N newest backups (default: 7; 0 = keep all)
#   --no-env           Skip the supabase/.env copy
#   --no-storage       Skip the storage volume tarball (DB + roles only)
#   --offsite REMOTE   rclone remote:path to copy the finished folder to
#   -h, --help         Show this help
#
# Environment overrides (all optional):
#   DB_CONTAINER     default: supabase-db
#   DB_NAME          default: postgres
#   DB_USER          default: postgres
#   STORAGE_VOLUME   default: supabase_storage_data
#
# Exit codes: 0 ok | 1 usage/precondition error | 2 a backup step failed
#
# NOTE: a backup sitting on the same host is not disaster recovery. Use
# --offsite with an rclone remote (S3/R2/B2/...) or pull the folder elsewhere.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

DB_CONTAINER="${DB_CONTAINER:-supabase-db}"
DB_NAME="${DB_NAME:-postgres}"
DB_USER="${DB_USER:-supabase_admin}"
STORAGE_VOLUME="${STORAGE_VOLUME:-supabase_storage_data}"

OUT_ROOT="$REPO_ROOT/backups"
KEEP=7
DO_ENV=1
DO_STORAGE=1
OFFSITE=""

die() { printf 'ERROR: %s\n' "$*" >&2; exit "${2:-1}"; }
log() { printf '\033[1m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[33mWARN:\033[0m %s\n' "$*" >&2; }

usage() { sed -n '2,40p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; }

# ---------------------------------------------------------------- args
while [ $# -gt 0 ]; do
  case "$1" in
    --out)        OUT_ROOT="${2:?--out needs a directory}"; shift 2 ;;
    --keep)       KEEP="${2:?--keep needs a number}"; shift 2 ;;
    --no-env)     DO_ENV=0; shift ;;
    --no-storage) DO_STORAGE=0; shift ;;
    --offsite)    OFFSITE="${2:?--offsite needs a remote:path}"; shift 2 ;;
    -h|--help)    usage; exit 0 ;;
    *)            die "unknown option: $1" ;;
  esac
done

case "$KEEP" in
  ''|*[!0-9]*) die "--keep must be a non-negative integer" ;;
esac

# ---------------------------------------------------------------- preconditions
command -v docker >/dev/null 2>&1 || die "docker not found in PATH"

if ! docker inspect -f '{{.State.Running}}' "$DB_CONTAINER" >/dev/null 2>&1; then
  die "container '$DB_CONTAINER' does not exist. Is the Supabase stack up? (cd deployments/docker-swarm && ./supabase/reset.sh --restart)"
fi
if [ "$(docker inspect -f '{{.State.Running}}' "$DB_CONTAINER")" != "true" ]; then
  die "container '$DB_CONTAINER' is not running"
fi

STAMP="$(date +%Y-%m-%d_%H%M%S)"
DEST="$OUT_ROOT/supabase-$STAMP"
mkdir -p "$DEST"
log "Backup target: $DEST"

FAILED=0

# ---------------------------------------------------------------- 1. database
log "1/4  pg_dump -Fc  ($DB_NAME)"
if docker exec -i "$DB_CONTAINER" pg_dump -U "$DB_USER" -d "$DB_NAME" -Fc \
     > "$DEST/db-$STAMP.dump"; then
  if [ ! -s "$DEST/db-$STAMP.dump" ]; then
    warn "db dump is empty"; FAILED=$((FAILED+1))
  fi
else
  warn "pg_dump failed"; FAILED=$((FAILED+1))
fi

# ---------------------------------------------------------------- 2. globals
log "2/4  pg_dumpall --roles-only  (globals)"
if docker exec -i "$DB_CONTAINER" pg_dumpall -U "$DB_USER" --roles-only \
     > "$DEST/roles-$STAMP.sql"; then
  if [ ! -s "$DEST/roles-$STAMP.sql" ]; then
    warn "roles dump is empty"; FAILED=$((FAILED+1))
  fi
else
  warn "pg_dumpall failed"; FAILED=$((FAILED+1))
fi

# ---------------------------------------------------------------- 3. storage
if [ "$DO_STORAGE" -eq 1 ]; then
  log "3/4  tar storage volume  ($STORAGE_VOLUME)"
  if ! docker volume inspect "$STORAGE_VOLUME" >/dev/null 2>&1; then
    warn "volume '$STORAGE_VOLUME' not found — skipping storage"
  elif docker run --rm \
        -v "$STORAGE_VOLUME":/data:ro \
        -v "$DEST":/backup \
        alpine:latest tar czf "/backup/storage-$STAMP.tar.gz" -C /data .; then
    :
  else
    warn "storage tarball failed"; FAILED=$((FAILED+1))
  fi
else
  log "3/4  storage skipped (--no-storage)"
fi

# ---------------------------------------------------------------- 4. env
if [ "$DO_ENV" -eq 1 ]; then
  log "4/4  copy supabase/.env"
  ENV_SRC="$REPO_ROOT/deployments/docker-swarm/supabase/.env"
  if [ -f "$ENV_SRC" ]; then
    install -m 600 "$ENV_SRC" "$DEST/supabase.env"
  else
    warn "$ENV_SRC not found — skipping env copy"
  fi
else
  log "4/4  env copy skipped (--no-env)"
fi

# ---------------------------------------------------------------- checksums
( cd "$DEST" && sha256sum ./* > SHA256SUMS && chmod 600 SHA256SUMS )
log "checksums written: SHA256SUMS"

# ---------------------------------------------------------------- prune
if [ "$KEEP" -gt 0 ]; then
  mapfile -t OLD < <(find "$OUT_ROOT" -mindepth 1 -maxdepth 1 -type d \
    -name 'supabase-*' -printf '%f\n' | sort -r | tail -n +"$((KEEP+1))")
  for d in "${OLD[@]:-}"; do
    [ -n "$d" ] || continue
    log "pruning old backup: $d"
    rm -rf "${OUT_ROOT:?}/$d"
  done
fi

# ---------------------------------------------------------------- offsite
if [ -n "$OFFSITE" ]; then
  log "5/5  offsite copy → $OFFSITE"
  command -v rclone >/dev/null 2>&1 || die "rclone not found (required for --offsite)"
  rclone copy "$DEST" "$OFFSITE" --checksum || { warn "rclone copy failed"; FAILED=$((FAILED+1)); }
fi

# ---------------------------------------------------------------- summary
echo
log "Done: $DEST"
ls -lh "$DEST"
if [ "$FAILED" -gt 0 ]; then
  warn "$FAILED step(s) failed — inspect the output above"
  exit 2
fi
