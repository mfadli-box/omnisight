"""Uji SM04 di PostgreSQL sementara. Tidak memakai volume atau akun produksi."""
import os
from pathlib import Path
import secrets
import subprocess
from tempfile import TemporaryDirectory
import time

ROOT = Path(__file__).resolve().parents[2]


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True).strip()


def run():
    with TemporaryDirectory(dir=ROOT / "osc_docs/secrets", prefix="sm04-") as directory:
        mounts = []
        passwords = {}
        for name in ("db_password", "admin"):
            file = Path(directory) / name
            passwords[name] = secrets.token_hex(24)
            file.write_text(passwords[name])
            file.chmod(0o444)
            mounts.extend(["-v", f"{file}:/run/secrets/{name}:ro"])
        db = docker("run", "--pull=never", "--rm", "-d", "-p", "127.0.0.1::5432",
                    *mounts, "-e", "POSTGRES_DB=omnisight",
                    "-e", "POSTGRES_PASSWORD_FILE=/run/secrets/admin",
                    os.getenv("SM04_TEST_IMAGE", "nax-base:sm04"), "postgres")
        try:
            for _ in range(60):
                if subprocess.run(["docker", "exec", db, "pg_isready", "-h", "127.0.0.1",
                                   "-d", "omnisight"], capture_output=True).returncode == 0:
                    break
                time.sleep(1)
            else:
                raise RuntimeError("PostgreSQL sementara tidak siap")
            for file in (ROOT / "osc_base/migrations/area-access-v1.sql",
                         ROOT / "osc_docs/test_guard/store_area.sql",
                         ROOT / "osc_docs/test_guard/store_ho.sql"):
                with file.open() as sql:
                    subprocess.run(["docker", "exec", "-i", db, "psql", "-X", "-q",
                                    "-v", "ON_ERROR_STOP=1", "-d", "omnisight",
                                    *(["-1"] if file.name.startswith("area-access") else []),
                                    "-f", "-"], stdin=sql, check=True)
            port = docker("port", db, "5432/tcp").rsplit(":", 1)[1]
            host = f"127.0.0.1:{port}/omnisight"
            env = dict(os.environ,
                       RBAC_TEST_ADMIN_URL=f"postgres://postgres:{passwords['admin']}@{host}",
                       RBAC_TEST_DATABASE_URL=f"postgres://omnisight_user:{passwords['db_password']}@{host}")
            subprocess.run(["cargo", "test", "--locked", "--offline", "--bin", "osc_rest",
                            "area_access_delegation", "--", "--ignored"],
                           cwd=ROOT / "osc_rest", env=env, check=True)
        finally:
            docker("stop", db)


if __name__ == "__main__":
    run()
