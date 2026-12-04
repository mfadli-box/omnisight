"""Uji generator NP01; validasi sintaks memerlukan nginx dan openssl lokal."""
from pathlib import Path
import shutil
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]


class NP01Flow(unittest.TestCase):
    def run_rust_test(self, name, ignored=False):
        command = ["cargo", "test", "--manifest-path", str(ROOT / "osc_rest/Cargo.toml"),
                   "--locked", "--offline", "--lib", name, "--", "--exact"]
        if ignored:
            command.append("--ignored")
        result = subprocess.run(command, cwd=ROOT, text=True, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, timeout=600, check=False)
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertRegex(result.stdout, r"test result: ok\. 1 passed; 0 failed", result.stdout)

    def test_validation_failure_restores_previous_configuration(self):
        self.run_rust_test("service::nginx_generator::tests::failed_validation_restores_previous_config_and_skips_reload")

    def test_validation_precedes_reload(self):
        self.run_rust_test("service::nginx_generator::tests::successful_validation_precedes_reload")

    @unittest.skipUnless(shutil.which("nginx") and shutil.which("openssl"),
                         "nginx dan openssl diperlukan untuk pemeriksaan sintaks")
    def test_nginx_accepts_generated_vhost(self):
        self.run_rust_test("service::nginx_generator::tests::nginx_accepts_generated_config", ignored=True)


if __name__ == "__main__":
    unittest.main()
