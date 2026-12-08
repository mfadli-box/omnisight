#!/usr/bin/env bash
set +x
set -euo pipefail

if [[ $# -eq 1 && $1 == --help ]]; then
    printf 'Penggunaan: %s\n' "$0"
    printf 'Atur kata sandi pemulihan superadmin dan cabut sesi lamanya di seluruh perusahaan.\n'
    exit 0
fi
if [[ $# -ne 0 ]]; then
    printf 'Jalankan %s tanpa argumen atau gunakan --help.\n' "$0" >&2
    exit 2
fi

root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
cd -- "$root"

if command -v python3 >/dev/null && python3 -c 'import argon2' >/dev/null 2>&1; then
    hash_python=(python3)
elif command -v uv >/dev/null; then
    hash_python=(uv run --no-project --with argon2-cffi python)
else
    printf 'Python dengan argon2-cffi atau uv diperlukan untuk membuat hash Argon2id.\n' >&2
    exit 1
fi

recovery_hash=$("${hash_python[@]}" - <<'PY'
from getpass import getpass

from argon2 import PasswordHasher
from argon2.low_level import Type

try:
    with open("/dev/tty", "w") as terminal:
        password = getpass("Kata sandi pemulihan baru: ", stream=terminal)
        if not 12 <= len(password.encode()) <= 1024:
            raise SystemExit("Gunakan kata sandi sepanjang 12–1024 byte.")
        if password != getpass("Ulangi kata sandi: ", stream=terminal):
            raise SystemExit("Kata sandi tidak cocok.")
except (OSError, EOFError, KeyboardInterrupt):
    raise SystemExit("Reset memerlukan terminal interaktif dan konfirmasi kata sandi.")

hasher = PasswordHasher(time_cost=2, memory_cost=19456, parallelism=1, type=Type.ID)
print(hasher.hash(password))
PY
)

{
    cat <<'SQL'
SET LOCAL lock_timeout = '5s';
SET LOCAL statement_timeout = '30s';
CREATE TEMP TABLE recovery_input (hash text NOT NULL) ON COMMIT DROP;
COPY recovery_input FROM STDIN;
SQL
    printf '%s\n' "$recovery_hash" '\.'
    cat <<'SQL'
DO $$
DECLARE
    account_id uuid;
BEGIN
    UPDATE public.dat_user
    SET backup_password_hash = (SELECT hash FROM recovery_input)
    WHERE username = 'superadmin'
    RETURNING id INTO account_id;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'Akun superadmin tidak ditemukan.';
    END IF;

    DELETE FROM public.trx_auth_session WHERE user_id = account_id;
END;
$$;
SQL
} | docker compose exec -T osc_base psql -Xw -q -U postgres -d omnisight_db \
    -v ON_ERROR_STOP=1 -v VERBOSITY=terse --single-transaction --file=-
unset recovery_hash

printf 'Kata sandi pemulihan superadmin tersimpan. Sesi lama telah dicabut.\n'
