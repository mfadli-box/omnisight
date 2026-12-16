"""Jalankan uji SQL pada proyek Compose basis data yang dipilih secara eksplisit."""

import os
from pathlib import Path
import subprocess
import unittest


COMPOSE_FILE = Path(__file__).resolve().parents[1] / "osc_base/compose.yml"


def check_database(sql: str) -> None:
    project = os.environ.get("OMNISIGHT_DB_TEST_PROJECT")
    if not project:
        raise unittest.SkipTest("Tentukan proyek Compose uji melalui OMNISIGHT_DB_TEST_PROJECT")

    result = subprocess.run(
        [
            "docker", "compose", "--env-file", "/dev/null",
            "-f", str(COMPOSE_FILE), "-p", project, "exec", "-T", "osc_base",
            "psql", "-Xwq", "-U", "postgres", "-d", "omnisight",
            "-v", "ON_ERROR_STOP=1",
        ],
        input=f"BEGIN;\n{sql}\nROLLBACK;\n",
        text=True,
        capture_output=True,
        timeout=30,
    )
    if result.returncode:
        raise AssertionError(result.stderr)
