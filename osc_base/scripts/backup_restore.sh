#!/usr/bin/env bash
set +x
set -euo pipefail
umask 077

usage() {
    printf '%s\n' 'Penggunaan:' \
        '  backup_restore.sh backup FILE.gpg [SOURCE_DB]' \
        '  backup_restore.sh restore FILE.gpg TARGET_DB'
}

if [[ ${1:-} == --help ]]; then usage; exit 0; fi
if (( $# < 2 || $# > 3 )); then usage >&2; exit 2; fi
action=$1
case $2 in
    /*) archive=$2 ;;
    *) archive=$PWD/$2 ;;
esac
database=${3:-}
if [[ $action != backup && $action != restore ]]; then usage >&2; exit 2; fi
if [[ $action == restore && -z $database ]]; then usage >&2; exit 2; fi
if [[ -n $database && ! $database =~ ^[a-zA-Z0-9_]{1,63}$ ]]; then
    printf '%s\n' 'Nama database tidak valid.' >&2
    exit 2
fi

repo_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
passphrase=${BACKUP_PASSPHRASE_FILE:-$repo_dir/secrets/backup_passphrase.txt}
if [[ ! -f $passphrase || ! -r $passphrase || ! -s $passphrase ]]; then
    printf '%s\n' 'Sediakan file passphrase backup yang dapat dibaca.' >&2
    exit 1
fi
case $passphrase in
    /*) ;;
    *) passphrase=$PWD/$passphrase ;;
esac

work_dir=$(mktemp -d)
pending_archive=''
cleanup() {
    if [[ -n $pending_archive ]]; then rm -f -- "$pending_archive"; fi
    if command -v gpgconf >/dev/null; then
        gpgconf --homedir "$work_dir" --kill gpg-agent >/dev/null 2>&1 || true
    fi
    rm -rf -- "$work_dir"
}
trap cleanup EXIT

cd -- "$repo_dir"
pg_command() {
    docker compose exec -T osc_base sh -eu -c '
        utility=$1
        database=$2
        shift 2
        PGPASSWORD="$(cat "${POSTGRES_PASSWORD_FILE:-/run/secrets/db_admin_password}")"
        export PGPASSWORD PGCONNECT_TIMEOUT=5
        exec "$utility" -w -h 127.0.0.1 -U "${POSTGRES_USER:-postgres}" \
            -d "${database:-${POSTGRES_DB:-omnisight_db}}" "$@"
    ' pg_command "$1" "$database" "${@:2}"
}

encrypt() {
    gpg --no-options --homedir "$work_dir" --batch --no-tty --pinentry-mode loopback \
        --no-symkey-cache --passphrase-fd 3 "$@" 3< "$passphrase"
}

if [[ $action == backup ]]; then
    pending_archive=$(mktemp -- "${archive}.tmp.XXXXXXXX")
    pg_command pg_dump --format=custom --compress=6 |
        encrypt --symmetric --cipher-algo AES256 --compress-algo none > "$pending_archive"
    # Publikasikan secara atomik, dengan error bila nama backup sudah dipakai.
    ln -T -- "$pending_archive" "$archive"
    printf 'Backup selesai: %s\n' "$archive"
else
    if [[ ! -f $archive || ! -r $archive ]]; then
        printf '%s\n' 'Arsip backup tidak dapat dibaca.' >&2
        exit 1
    fi

    # Verifikasi seluruh stream GPG sebelum pg_restore mengubah target.
    encrypt --decrypt < "$archive" > "$work_dir/verified.dump"
    target_empty=$(pg_command psql -X -At -v ON_ERROR_STOP=1 -c "
        SELECT NOT EXISTS (
            SELECT FROM pg_namespace n
            WHERE n.nspname NOT IN ('public', 'pg_catalog', 'information_schema')
                AND n.nspname NOT LIKE 'pg_%'
        ) AND NOT EXISTS (
            SELECT FROM pg_class WHERE relnamespace = 'public'::regnamespace
        ) AND NOT EXISTS (
            SELECT FROM pg_proc WHERE pronamespace = 'public'::regnamespace
        );")
    if [[ $target_empty != t ]]; then
        printf '%s\n' 'Restore membutuhkan database tujuan yang kosong.' >&2
        exit 1
    fi
    pg_command pg_restore --exit-on-error --single-transaction < "$work_dir/verified.dump"
    printf 'Restore selesai: %s\n' "$database"
fi
