"""Uji batas rak AM02 dan alur API terhadap basis data uji terisolasi."""
import os
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def run_rust_test(*args):
    result = subprocess.run(
        ['cargo', 'test', '--offline', *args], cwd=ROOT / 'osc_rest',
        capture_output=True, text=True, timeout=300,
    )
    if result.returncode != 0 or '1 passed' not in result.stdout:
        raise AssertionError(result.stdout + result.stderr)


class RackUnit(unittest.TestCase):
    def test_rack_boundaries(self):
        run_rust_test('--lib',
                      'domain::asset::dcim_service::tests::validates_inclusive_positions_without_overflow',
                      '--', '--exact')


class RackIntegration(unittest.TestCase):
    def test_collision_and_power_audit(self):
        if (os.environ.get('AM02_DISPOSABLE_DATABASE') != 'yes'
                or not os.environ.get('AM02_TEST_DATABASE_URL')):
            self.skipTest('Memerlukan AM02_DISPOSABLE_DATABASE=yes dan AM02_TEST_DATABASE_URL untuk database uji ber-seed AM02')
        run_rust_test('--test', 'am02_racks', 'rack_placement_flow',
                      '--', '--exact', '--ignored')


if __name__ == '__main__':
    unittest.main()
