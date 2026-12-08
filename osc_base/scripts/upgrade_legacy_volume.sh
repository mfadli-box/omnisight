#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 1 ]]; then
    printf 'Penggunaan: %s /path/backup-sebelum-upgrade.gpg\n' "$0" >&2
    exit 2
fi

archive=$1
[[ $archive == /* ]] || archive="$PWD/$archive"
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
cd -- "$root"

psql=(docker compose exec -T osc_base psql -Xw -U postgres -d omnisight_db -v ON_ERROR_STOP=1)
ready=$("${psql[@]}" -Atqc "SELECT EXISTS (SELECT FROM pg_available_extensions WHERE name = 'postgis')
    AND to_regrole('omnisight_user') IS NOT NULL
    AND to_regclass('public.dat_company') IS NOT NULL
    AND to_regclass('public.trx_auth_session') IS NOT NULL
    AND to_regclass('public.log_activity') IS NOT NULL")
if [[ $ready != t ]]; then
    printf 'Image PostGIS dan skema dasar OmniSight harus tersedia sebelum upgrade.\n' >&2
    exit 1
fi

"$root/osc_base/scripts/backup_restore.sh" backup "$archive"

migrations=$root/osc_base/migrations
{
    printf '%s\n' "SET LOCAL lock_timeout = '5s';" "SET LOCAL statement_timeout = '90s';" \
        'CREATE EXTENSION IF NOT EXISTS postgis;'
    # Psql membungkus seluruh migrasi berikut dalam satu transaksi.
    sed '/^BEGIN;$/d; /^COMMIT;$/d' "$migrations/004_auth_role_claims.sql" \
        "$migrations/005_log_activity_audit_payload.sql"
    cat <<'SQL'
DO $$
BEGIN
    IF (to_regclass('public.dat_agent') IS NULL) <> (to_regclass('public.trx_agent_telemetry') IS NULL) THEN
        RAISE EXCEPTION 'Skema telemetri terpasang sebagian.';
    END IF;
END;
$$;
SELECT to_regclass('public.dat_agent') IS NULL AS add_telemetry \gset
\if :add_telemetry
SQL
    sed '/^BEGIN;$/d; /^COMMIT;$/d' "$migrations/006_agent_telemetry_ingest.sql"
    printf '%s\n' '\endif'
    sed '/^BEGIN;$/d; /^COMMIT;$/d' "$migrations/007_telemetry_read_grants.sql" \
        "$migrations/008_privileged_access_module_code.sql" \
        "$migrations/011_telemetry_module_code.sql"
    cat <<'SQL'
SELECT to_regclass('public.dat_sub_module') IS NULL AS add_rbac \gset
\if :add_rbac
SQL
    sed '/^BEGIN;$/d; /^COMMIT;$/d' "$migrations/002_create_rbac_schema.sql"
    printf '%s\n' '\endif'
    sed '/^BEGIN;$/d; /^COMMIT;$/d' "$root/osc_base/seeds/002_rbac_seed.sql" \
        "$migrations/010_rbac_runtime_access.sql"
    cat <<'SQL'
SELECT to_regprocedure('public.cmdb_grant_runtime()') IS NULL AS add_cmdb \gset
\if :add_cmdb
SQL
    sed '/^BEGIN;$/d; /^COMMIT;$/d' "$migrations/001_create_cmdb_schema.sql"
    printf '%s\n' '\endif'
} | "${psql[@]}" --single-transaction --file=-

printf 'PostGIS, skema RBAC dan CMDB, serta kode modul terbaru tersedia pada volume yang sama.\n'
