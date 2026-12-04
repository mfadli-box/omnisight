"""Uji penerimaan MN02 terhadap implementasi poller Rust.

Untuk uji PostgreSQL terisolasi, set MN02_TEST_DATABASE_URL ke database uji
yang penggunanya dapat membuat dan menghapus database sementara sqlx.
"""
import os
from pathlib import Path
import shutil
import subprocess
import unittest


ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "osc_rest" / "Cargo.toml"


class MN02Acceptance(unittest.TestCase):
    def run_rust_test(self, name, ignored=False, database_url=None):
        command = ["cargo", "test", "--manifest-path", str(MANIFEST), "--locked",
                   "--offline", "--lib", name, "--", "--exact"]
        if ignored:
            command.append("--ignored")
        environment = os.environ.copy()
        if database_url:
            environment["DATABASE_URL"] = database_url
        result = subprocess.run(command, cwd=ROOT, env=environment, text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                timeout=600, check=False)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertRegex(result.stdout, r"test result: ok\. 1 passed; 0 failed",
                         "Uji Rust tidak dijalankan tepat sekali:\n" + result.stdout)

    def test_http_and_tcp(self):
        self.run_rust_test("service::uptime_checker::tests::probes_http_and_tcp_with_no_redirects")

    @unittest.skipUnless(shutil.which("ping"), "Utilitas ping tidak tersedia")
    def test_ping_loopback(self):
        self.run_rust_test("service::uptime_checker::tests::icmp_loopback", ignored=True)

    def test_certificate_expiry_and_thresholds(self):
        self.run_rust_test("service::uptime_checker::tests::reads_expiry_from_der")
        self.run_rust_test("domain::telemetry::uptime_poller::tests::classifies_certificate_at_configured_boundaries")

    @unittest.skipUnless(os.environ.get("MN02_TEST_DATABASE_URL"),
                         "MN02_TEST_DATABASE_URL untuk PostgreSQL terisolasi belum diatur")
    def test_persistence_and_ssl_notification(self):
        self.run_rust_test("service::uptime_checker::tests::persists_uptime_and_signals_tls_changes",
                           ignored=True, database_url=os.environ["MN02_TEST_DATABASE_URL"])


if __name__ == "__main__":
    unittest.main()
