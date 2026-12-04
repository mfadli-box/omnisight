"""Jalankan rangkaian penerimaan Tahap 2 pada data dan objek Docker sementara."""
import subprocess
import sys
import uuid

from phase1_docker import ROOT, qa_database

SUITES = [
    "test_flows/MN01-F.py", "test_guard/MN01-G.py",
    "test_flows/MN02-F.py", "test_flows/NP01-F.py", "test_guard/NP01-G.py",
    "test_flows/CT01-F.py", "test_guard/CT01-G.py", "test_guard/CT02-G.py",
    "test_flows/phase2_contract.py",
]


def main():
    image = "omnisight-phase2-qa:" + uuid.uuid4().hex[:12]
    subprocess.run(["docker", "build", "-t", image, "-"], cwd=ROOT, check=True,
                   input='FROM alpine:3.23\nCMD ["sh","-c","echo omnisight-qa-container; exec sleep 3600"]\n', text=True)
    try:
        with qa_database() as env:
            env.update(MN02_TEST_DATABASE_URL=env["CM01_TEST_DATABASE_URL"], CT01_DISPOSABLE_DOCKER="yes",
                       CT01_TEST_IMAGE=image, NP01_ALLOWED_UPSTREAMS="127.0.0.1:8080")
            return max(subprocess.run([sys.executable, str(ROOT / "osc_docs" / suite)], env=env, cwd=ROOT).returncode
                       for suite in SUITES)
    finally:
        subprocess.run(["docker", "image", "rm", image], check=True, stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    sys.exit(main())
