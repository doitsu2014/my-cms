FROM rust:1.97 AS build

WORKDIR /usr/local/my-cms

COPY . .

# Build the workspace; only the `my-cms-api` bin is shipped to the
# runtime image. The gateway binary depends on every `domain_*` crate
# so the workspace build is required; the `--bin my-cms-api` filter
# prevents cargo from building any other `[[bin]]` target that may exist
# in workspace members (e.g. the `domain_auth` placeholder bin).
# Short commit sha, baked in at compile time and reported in MCP `serverInfo.version`.
ARG MY_CMS_BUILD_SHA
ENV MY_CMS_BUILD_SHA=$MY_CMS_BUILD_SHA
RUN cargo build --release --workspace --bin my-cms-api


FROM rust:1.97-slim
WORKDIR /app

# PostgreSQL client tools for backup/restore (pg_dump, pg_restore, psql).
# The major version MUST match the Supabase Postgres (15, supabase/postgres:15.14.1.132):
# pg_dump refuses a newer server and a newer client writes dumps an older server may not read.
# Do not bump this without bumping the Supabase image. Debian's own postgresql-client
# is a different major, hence the PGDG repository.
# Pre-create the staging root with mode 0700 (BACKUP_STORAGE_ROOT must be exactly 0700);
# a named volume mounted there inherits this mode and owner on first use.
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl gnupg \
 && install -d /usr/share/keyrings \
 && curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc \
      | gpg --dearmor -o /usr/share/keyrings/postgresql.gpg \
 && echo "deb [signed-by=/usr/share/keyrings/postgresql.gpg] https://apt.postgresql.org/pub/repos/apt $(. /etc/os-release && echo "$VERSION_CODENAME")-pgdg main" \
      > /etc/apt/sources.list.d/pgdg.list \
 && apt-get update \
 && apt-get install -y --no-install-recommends postgresql-client-15 \
 && apt-get purge -y --auto-remove curl gnupg \
 && rm -rf /var/lib/apt/lists/* \
 && pg_dump --version | grep -q ' 15\.' \
 && install -d -m 0700 /var/lib/my-cms/backup-staging

COPY --from=build /usr/local/my-cms/target/release/my-cms-api .

EXPOSE 8989
CMD ["/app/my-cms-api"]
