#!/bin/sh
set -eu

rest_dir=$(dirname "$0")
compose_file="$rest_dir/compose.yml"
storage_service=osc_safe
if [ "${1:-}" = "--north-axis" ]; then
    shift
    compose_file="$rest_dir/../compose.nax.yml"
    storage_service=nax_safe
    OMNISIGHT_RUSTFS_APP_ACCESS_KEY_FILE=${NAX_RUSTFS_APP_ACCESS_KEY_FILE:-}
    OMNISIGHT_RUSTFS_APP_SECRET_KEY_FILE=${NAX_RUSTFS_APP_SECRET_KEY_FILE:-}
fi
app_access=${OMNISIGHT_RUSTFS_APP_ACCESS_KEY_FILE:-$rest_dir/../osc_docs/secrets/rustfs_app_access_key}
app_secret=${OMNISIGHT_RUSTFS_APP_SECRET_KEY_FILE:-$rest_dir/../osc_docs/secrets/rustfs_app_secret_key}
access=$(cat "$app_access")
secret=$(cat "$app_secret")
case "$access" in
    ''|*[!a-zA-Z0-9]*) printf '%s\n' 'Access key aplikasi RustFS harus alfanumerik.' >&2; exit 1 ;;
esac
case "$secret" in
    ''|*[!a-zA-Z0-9]*) printf '%s\n' 'Secret key aplikasi RustFS harus alfanumerik.' >&2; exit 1 ;;
esac

printf '%s\n' "$access" "$secret" |
    docker compose -f "$compose_file" "$@" exec -T "$storage_service" sh -ec '
        IFS= read -r app_access
        IFS= read -r app_secret
        admin_access=$(cat /run/secrets/rustfs_admin_access_key)
        admin_secret=$(cat /run/secrets/rustfs_admin_secret_key)
        if [ "$app_access" = "$admin_access" ] || [ "$app_secret" = "$admin_secret" ]; then
            printf "%s\n" "Kredensial aplikasi RustFS harus berbeda dari kredensial admin." >&2
            exit 1
        fi
        config=$(mktemp -d)
        trap '"'"'rm -rf -- "$config"'"'"' EXIT
        export XDG_CONFIG_HOME="$config"
        rc --quiet alias set bootstrap http://127.0.0.1:9000 "$admin_access" "$admin_secret"
        rc --quiet bucket create --ignore-existing bootstrap/dms
        rc --quiet bucket create --ignore-existing bootstrap/reports
        rc --quiet admin policy create bootstrap omnisight-objects /etc/omnisight/rustfs-policy.json
        rc --quiet admin user add bootstrap "$app_access" "$app_secret" >/dev/null
        rc --quiet admin policy attach bootstrap omnisight-objects --user "$app_access" >/dev/null
    '
