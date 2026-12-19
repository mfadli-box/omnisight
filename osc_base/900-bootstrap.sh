#!/bin/sh
set -eu

runtime_password=$(cat /run/secrets/db_password)
if [ -z "$runtime_password" ]; then
    printf '%s\n' 'Rahasia untuk role database aplikasi kosong.' >&2
    exit 1
fi

OMNISIGHT_RUNTIME_PASSWORD="$runtime_password" \
    psql -Xwq --single-transaction -v ON_ERROR_STOP=1 \
        --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" \
        --file /usr/local/share/omnisight/final-v1.sql \
        --file /usr/local/share/omnisight/platform-v1.sql \
        --file /usr/local/share/omnisight/site-v1.sql \
        --file /usr/local/share/omnisight/navigation-v1.sql \
        --file /usr/local/share/omnisight/status-page-v1.sql \
        --file /usr/local/share/omnisight/alert-management-v1.sql \
        --file /usr/local/share/omnisight/blacklist-archive-v1.sql \
        --file /usr/local/share/omnisight/area-access-v1.sql \
        --file /usr/local/share/omnisight/agent-identity-v1.sql --file - <<'SQL'
\getenv runtime_password OMNISIGHT_RUNTIME_PASSWORD
ALTER ROLE omnisight_user PASSWORD :'runtime_password';
\unset runtime_password
SQL
