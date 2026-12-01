import ctypes
import os
import subprocess
import warnings
from getpass import GetPassWarning, getpass

warnings.simplefilter("error", GetPassWarning)
password = getpass("Kata sandi baru admin_omni: ").encode()
if not password or password != getpass("Ulangi kata sandi baru: ").encode():
    raise SystemExit("Kata sandi kosong atau konfirmasi berbeda.")

argon2 = ctypes.CDLL("libargon2.so.1")
encode = argon2.argon2id_hash_encoded
encode.argtypes = (
    ctypes.c_uint32, ctypes.c_uint32, ctypes.c_uint32,
    ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t,
    ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t,
)
salt = os.urandom(16)
encoded = ctypes.create_string_buffer(256)
if encode(3, 65536, 1, password, len(password), salt, len(salt), 32, encoded, len(encoded)):
    raise SystemExit("Pembuatan hash Argon2id gagal.")

sql = rf"""
BEGIN;
CREATE TEMP TABLE reset_hash (value text) ON COMMIT DROP;
COPY reset_hash FROM STDIN;
{encoded.value.decode("ascii")}
\.
UPDATE public.dat_user
SET password_hash = (SELECT value FROM reset_hash)
WHERE username = 'admin_omni' AND is_active AND is_superadmin;
COMMIT;
"""
subprocess.run(
    ["docker", "exec", "-i", "osc_base", "sh", "-c",
     'psql -X -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB"'],
    input=sql, text=True, check=True,
)