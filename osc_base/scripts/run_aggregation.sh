#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."
docker compose exec -T osc_base sh -eu -c '
    PGPASSWORD="$(cat "${POSTGRES_PASSWORD_FILE:-/run/secrets/db_admin_password}")"
    export PGPASSWORD PGCONNECT_TIMEOUT=5
    exec psql -X -w -h 127.0.0.1 -U "${POSTGRES_USER:-postgres}" \
        -d "${POSTGRES_DB:-omnisight_db}" -v ON_ERROR_STOP=1 -Atc \
        "SET lock_timeout = 5000; SET statement_timeout = 90000;
         SELECT public.fn_refresh_pending_summaries(20)"
'
