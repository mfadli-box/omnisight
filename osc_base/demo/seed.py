"""Provision one demo tenant in the local OmniSight Compose project."""

import argparse
import getpass
import subprocess
import sys
import warnings
from pathlib import Path


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Buat company DEMO dan akun demo.admin pada PostgreSQL Compose."
    )
    parser.parse_args()

    try:
        from argon2 import PasswordHasher
        from argon2.low_level import Type
    except ImportError:
        print("Pasang dependensi argon2-cffi. Lihat README.md.", file=sys.stderr)
        return 1

    if not sys.stdin.isatty():
        print("Jalankan skrip melalui terminal interaktif.", file=sys.stderr)
        return 1

    with warnings.catch_warnings():
        warnings.simplefilter("error", getpass.GetPassWarning)
        try:
            password = getpass.getpass("Kata sandi pemulihan demo.admin: ")
            confirmed = getpass.getpass("Ulangi kata sandi: ")
        except (EOFError, KeyboardInterrupt, getpass.GetPassWarning):
            print("\nSeed dibatalkan sebelum menghubungi database.", file=sys.stderr)
            return 1

    if password != confirmed or len(password) < 12 or len(password.encode("utf-8")) > 1024:
        print("Kata sandi harus cocok dan memiliki 12 karakter hingga 1024 byte.", file=sys.stderr)
        return 1

    try:
        password_hash = PasswordHasher(
            memory_cost=19_456, time_cost=2, parallelism=1, type=Type.ID
        ).hash(password)
    finally:
        del password, confirmed

    directory = Path(__file__).resolve().parent
    sql = (directory / "seed.sql").read_text(encoding="utf-8")
    command = [
        "docker", "compose", "exec", "-T", "osc_base",
        "psql", "-X", "-qAt", "-w", "-v", "ON_ERROR_STOP=1",
        "-U", "postgres", "-d", "omnisight_db",
    ]
    try:
        result = subprocess.run(
            command,
            cwd=directory.parents[1],
            input=f"\\set recovery_hash '{password_hash}'\n{sql}",
            text=True,
            capture_output=True,
            check=False,
        )
    except OSError:
        print("Gagal menjalankan Docker Compose.", file=sys.stderr)
        return 1

    if result.returncode:
        print(result.stderr.replace(password_hash, "[hash disembunyikan]").strip(), file=sys.stderr)
        print("Seed gagal. Periksa status osc_base dan pastikan DEMO/demo.admin belum ada.", file=sys.stderr)
        return 1

    print("Company DEMO dan akun demo.admin dibuat.")
    print(f"OMNISIGHT_COMPANIES='{result.stdout.strip()}'")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
