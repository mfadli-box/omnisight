"""Jalankan QA Tahap 1 dengan PostgreSQL Docker sementara dan API lokal."""
import base64
import os
import secrets
import subprocess
import sys
import time
import uuid
from contextlib import contextmanager
from pathlib import Path

import psycopg

ROOT = Path(__file__).resolve().parents[2]
SUITES = [
    "test_flows/CM00-F.py",
    "test_flows/CM01-F.py",
    "test_guard/CM01-G.py",
    "test_flows/CM02-F.py",
    "test_guard/CM02-G.py",
    "test_guard/SE01-G.py",
    "test_flows/MN01-F.py",
    "test_guard/MN01-G.py",
    "test_guard/SE02-G.py",
]


@contextmanager
def qa_database():
    container = "omnisight-phase1-qa-" + uuid.uuid4().hex[:10]
    password = secrets.token_urlsafe(32)
    app_password = secrets.token_urlsafe(32)
    environment = dict(os.environ, POSTGRES_PASSWORD=password, POSTGRES_APP_PASSWORD=app_password)
    init = ROOT / "osc_base/init"
    mounts = [
        (init / "00_bootstrap.sh", "/docker-entrypoint-initdb.d/00_bootstrap.sh"),
        (init / "P1-FIX.sql", "/opt/omnisight/init/P1-FIX.sql"),
        (init / "P2-FIX.sql", "/opt/omnisight/init/P2-FIX.sql"),
        *[(init / filename, f"/opt/omnisight/init/{filename}")
          for filename in ("01_dat.sql", "02_tsx.sql", "03_log.sql", "P3-FIX.sql")],
        *[(ROOT / "osc_rest/src/infrastructure" / filename, f"/opt/omnisight/init/{filename}")
          for filename in ("cm03.sql", "am02.sql", "am03.sql", "np02.sql")],
    ]
    command = ["docker", "run", "--rm", "-d", "--name", container,
               "-p", "127.0.0.1::5432", "--tmpfs", "/var/lib/postgresql",
               "-e", "POSTGRES_PASSWORD", "-e", "POSTGRES_APP_PASSWORD"]
    for source, target in mounts:
        command.extend(["-v", f"{source}:{target}:ro"])
    subprocess.run(command + ["postgres:18-alpine"], env=environment,
                   stdout=subprocess.DEVNULL, check=True)
    try:
        endpoint = subprocess.check_output(
            ["docker", "port", container, "5432/tcp"], text=True).strip()
        dsn = f"postgresql://postgres:{password}@{endpoint}/postgres"
        for _ in range(90):
            try:
                with psycopg.connect(dsn, connect_timeout=1) as db:
                    db.execute("SELECT 1 FROM trx_store_equipment_health LIMIT 0")
                break
            except psycopg.Error:
                time.sleep(1)
        else:
            raise RuntimeError("PostgreSQL sementara belum siap.")
        env = dict(os.environ, CM01_TEST_DATABASE_URL=dsn, CM01_DISPOSABLE_DATABASE="yes",
                   CM01_TEST_DATABASE_CONTAINER=container,
                   CM01_TEST_API_DATABASE_URL=f"postgresql://omnisight_app:{app_password}@{endpoint}/postgres",
                   PAM_ENCRYPTION_KEY=base64.b64encode(secrets.token_bytes(32)).decode())
        yield env
    finally:
        subprocess.run(["docker", "stop", container], stdout=subprocess.DEVNULL, check=True)


def main():
    with qa_database() as env:
        return max(subprocess.run([sys.executable, str(ROOT / "osc_docs" / suite)], env=env).returncode
                   for suite in SUITES)


if __name__ == "__main__":
    sys.exit(main())
