"""Daftarkan Agent Compose pada tenant demo dan buat akun peninjau."""
import re
import secrets
import subprocess
import tempfile
from pathlib import Path

from argon2 import PasswordHasher


ROOT = Path(__file__).resolve().parents[2]


def main():
    agent_id = subprocess.check_output(
        ["docker", "compose", "exec", "-T", "osc_auto", "printenv", "OMNISIGHT_AGENT_ID"],
        cwd=ROOT, text=True,
    ).strip()
    if not re.fullmatch(r"[A-Za-z0-9_-]{1,64}", agent_id):
        raise SystemExit("Identitas Agent Compose tidak valid.")

    username = "demo_phase1_" + secrets.token_hex(4)
    password = secrets.token_urlsafe(24)
    password_hash = PasswordHasher().hash(password)
    with tempfile.NamedTemporaryFile(mode="w", prefix="omnisight-demo-", suffix=".txt",
                                     delete=False, encoding="utf-8") as output:
        password_file = Path(output.name)
        output.write("Perusahaan: PT OmniSight Holding Corp\n")
        output.write(f"Nama pengguna: {username}\nKata sandi: {password}\n")

    setup = (f"\\set demo_agent_id '{agent_id}'\n"
             f"\\set demo_username '{username}'\n"
             f"\\set demo_hash '{password_hash}'\n")
    try:
        subprocess.run(
            ["docker", "compose", "exec", "-T", "osc_base", "sh", "-c",
             'psql -X -q -U "$POSTGRES_USER" -d "$POSTGRES_DB" -v ON_ERROR_STOP=1 -1'],
            cwd=ROOT, input=setup + Path(__file__).with_suffix(".sql").read_text(),
            check=True, text=True,
        )
    except BaseException:
        password_file.unlink()
        raise
    print(f"Akun baca demo dibuat. Berkas kredensial lokal: {password_file}")


if __name__ == "__main__":
    main()
