#!/usr/bin/env bash
# Checks the encryption key settings of the my-cms apps Compose files.
#
# Usage:
#   scripts/validate-encryption-key-compose.sh                     # uses `docker compose`
#   scripts/validate-encryption-key-compose.sh /path/to/compose    # a standalone Compose binary
#
# It only renders the configuration: no Docker daemon, key file or real secret is needed.
# Requires jq.

set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
apps_dir="$repo_root/deployments/docker-swarm/apps"
base_file="$apps_dir/docker-compose.yaml"
transition_file="$apps_dir/docker-compose.key-transition.yaml"
local_test_file="$repo_root/deployments/local-test/apps/docker-compose.yaml"
env_example="$apps_dir/.env.example"

if [[ $# -gt 0 ]]; then
  compose=("$1")
else
  compose=(docker compose)
fi

command -v jq >/dev/null || { echo 'encryption-key-compose: jq is required' >&2; exit 2; }
"${compose[@]}" version >/dev/null || {
  echo "encryption-key-compose: cannot run '${compose[*]}'" >&2
  exit 2
}

work_dir="$(mktemp -d)"
trap 'rm -rf "$work_dir"' EXIT

failures=0

pass() { printf 'ok    %s\n' "$1"; }

fail() {
  printf 'FAIL  %s\n' "$1"
  failures=$((failures + 1))
}

# render <output> <extra env lines> <compose file>...
# A clean environment, so that only .env.example and the given lines decide the result.
render() {
  local output="$1" extra_env="$2" file
  shift 2
  local file_args=()
  for file in "$@"; do file_args+=(-f "$file"); done
  printf '%s\n' "$extra_env" >"$work_dir/extra.env"
  env -i PATH="$PATH" HOME="$HOME" "${compose[@]}" "${file_args[@]}" \
    --env-file "$env_example" --env-file "$work_dir/extra.env" \
    config --format json >"$output" 2>"$work_dir/stderr"
}

# must_render <description> <output> <extra env lines> <compose file>...
must_render() {
  local description="$1"
  shift
  if render "$@"; then
    pass "$description"
  else
    fail "$description: $(tail -n 1 "$work_dir/stderr")"
    echo '{}' >"$1"
  fi
}

# check <description> <config> <jq filter giving a string> <expected>
check() {
  local actual
  actual="$(jq -r "$3" "$2" 2>&1)" || true
  if [[ "$actual" == "$4" ]]; then
    pass "$1"
  else
    fail "$1: expected '$4', got '$actual'"
  fi
}

declared_secrets='(.secrets // {}) | keys | join(" ")'
mounted_secrets='[.services["my-cms-api"].secrets[]?.source] | sort | join(" ")'
old_settings='[.services[]?.environment // {} | keys[] | select(test("^(BACKUP|AI|AI_PREVIOUS)_ENCRYPTION_"))] | unique | join(" ")'

api_setting() { printf '.services["my-cms-api"].environment.%s' "$1"; }

# secret_file_is <description> <config> <secret> <path relative to the apps folder>
secret_file_is() {
  check "$1" "$2" ".secrets.$3.file" "$apps_dir/$4"
}

# Prints each part of a file that names an old key setting without "transition only". A part is
# a table row, a list item or a paragraph.
unmarked_old_settings() {
  awk '
    function finish() {
      if (part ~ /(BACKUP|AI|AI_PREVIOUS)_ENCRYPTION_KEY_(ID|FILE|SECRET_FILE)/ &&
          tolower(part) !~ /transition only/) print "line " start
      part = ""
    }
    /^[[:space:]]*$/ { finish(); next }
    /^[[:space:]]*([|]|[-*] |[0-9]+[.] )/ { finish() }
    { if (part == "") start = NR; part = part " " $0 }
    END { finish() }
  ' "$1"
}

old_settings_are_marked() {
  local unmarked
  unmarked="$(unmarked_old_settings "$1" | paste -sd ',')"
  if [[ -z "$unmarked" ]]; then
    pass "${1#"$repo_root"/} marks every old key setting \"transition only\""
  else
    fail "${1#"$repo_root"/} names an old key setting without \"transition only\" ($unmarked)"
  fi
}

old_values='BACKUP_ENCRYPTION_KEY_SECRET_FILE=./secrets/old-backup
BACKUP_ENCRYPTION_KEY_ID=old-backup-id
AI_ENCRYPTION_KEY_SECRET_FILE=./secrets/old-ai
AI_ENCRYPTION_KEY_ID=old-ai-id'

echo '== Base file'
base="$work_dir/base.json"
must_render 'base file renders' "$base" 'CMS_ENCRYPTION_KEY_SECRET_FILE=' "$base_file"
check 'declares one encryption key secret' "$base" "$declared_secrets" 'backup_instances cms_encryption_key'
check 'mounts one encryption key secret in the API' "$base" "$mounted_secrets" 'backup_instances cms_encryption_key'
check 'gives the API the key file path' "$base" "$(api_setting CMS_ENCRYPTION_KEY_FILE)" '/run/secrets/cms_encryption_key'
check 'has no old key setting' "$base" "$old_settings" ''
secret_file_is 'has a default host path for the key' "$base" cms_encryption_key secrets/cms_encryption_key

must_render 'base file renders with old values left in .env' "$base" \
  "CMS_ENCRYPTION_KEY_SECRET_FILE=./secrets/new-key
$old_values" "$base_file"
check 'ignores old values left in .env' "$base" "$old_settings" ''
secret_file_is 'uses CMS_ENCRYPTION_KEY_SECRET_FILE' "$base" cms_encryption_key secrets/new-key

echo '== Base file with the transition file'
transition="$work_dir/transition.json"
all_secrets='ai_encryption_key backup_encryption_key backup_instances cms_encryption_key'
must_render 'transition file renders' "$transition" "$old_values" "$base_file" "$transition_file"
check 'declares the new key and both old keys' "$transition" "$declared_secrets" "$all_secrets"
check 'mounts the new key and both old keys in the API' "$transition" "$mounted_secrets" "$all_secrets"
check 'keeps the new key as the active key' "$transition" "$(api_setting CMS_ENCRYPTION_KEY_FILE)" '/run/secrets/cms_encryption_key'
check 'sets only the two old pairs' "$transition" "$old_settings" \
  'AI_ENCRYPTION_KEY_FILE AI_ENCRYPTION_KEY_ID BACKUP_ENCRYPTION_KEY_FILE BACKUP_ENCRYPTION_KEY_ID'
check 'gives the old backup key file path' "$transition" "$(api_setting BACKUP_ENCRYPTION_KEY_FILE)" '/run/secrets/backup_encryption_key'
check 'gives the old backup key id' "$transition" "$(api_setting BACKUP_ENCRYPTION_KEY_ID)" 'old-backup-id'
check 'gives the old AI key file path' "$transition" "$(api_setting AI_ENCRYPTION_KEY_FILE)" '/run/secrets/ai_encryption_key'
check 'gives the old AI key id' "$transition" "$(api_setting AI_ENCRYPTION_KEY_ID)" 'old-ai-id'
secret_file_is 'uses the old backup host path' "$transition" backup_encryption_key secrets/old-backup
secret_file_is 'uses the old AI host path' "$transition" ai_encryption_key secrets/old-ai

must_render 'transition file renders without an AI key id' "$transition" \
  "$old_values
AI_ENCRYPTION_KEY_ID=" "$base_file" "$transition_file"
check 'defaults the old AI key id to ai-key-1' "$transition" "$(api_setting AI_ENCRYPTION_KEY_ID)" 'ai-key-1'

if render "$transition" "$old_values
BACKUP_ENCRYPTION_KEY_ID=" "$base_file" "$transition_file"; then
  fail 'stops when the old backup key id is not set: it rendered'
elif grep -q 'BACKUP_ENCRYPTION_KEY_ID.*remove' "$work_dir/stderr"; then
  pass 'stops with a clear message when the old backup key id is not set'
else
  fail "stops when the old backup key id is not set, but the message is: $(tail -n 1 "$work_dir/stderr")"
fi

if grep -qi 'transition only' "$transition_file" 2>/dev/null; then
  pass 'transition file is marked "transition only"'
else
  fail 'transition file is not marked "transition only"'
fi

echo '== Local test stack'
local_test="$work_dir/local-test.json"
must_render 'local test file renders' "$local_test" '' "$base_file" "$local_test_file"
check 'gives the API the local key file path' "$local_test" "$(api_setting CMS_ENCRYPTION_KEY_FILE)" '/run/local-secrets/cms_encryption_key'
check 'has no old key setting' "$local_test" "$old_settings" ''

echo '== Documents'
for document in "$env_example" "$repo_root/README.md" "$repo_root/deployments/docker-swarm/README.md"; do
  old_settings_are_marked "$document"
done

if ((failures > 0)); then
  printf 'encryption-key-compose: %d check(s) failed\n' "$failures"
  exit 1
fi
echo 'encryption-key-compose: all checks passed'
