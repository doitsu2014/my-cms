#!/usr/bin/env bash
# Local coverage, same command as CI (.github/workflows/ci-my-cms.yml, job rust).
# Needs Docker (testcontainers) and cargo-llvm-cov (`cargo install cargo-llvm-cov`,
# `rustup component add llvm-tools-preview`). The real-stack backup tests also need
# BACKUP_IT_DB_URL, BACKUP_IT_STORAGE_URL, BACKUP_IT_SERVICE_KEY and PostgreSQL 15 client
# tools first on PATH; without them they print "skipped: BACKUP_IT_..." and pass.
# See docs/development/dependencies.md.
set -euo pipefail
cd "$(dirname "$0")"
cargo llvm-cov --workspace --all-features --no-fail-fast --lcov --output-path lcov.info -- --include-ignored
