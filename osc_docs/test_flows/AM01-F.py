"""Pengujian AM01 terhadap implementasi Rust dan integrasi database uji."""
import os
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def cargo_test(test, *args):
    result = subprocess.run(
        ['cargo', 'test', '--offline', *args, test, '--', '--exact'],
        cwd=ROOT / 'osc_rest', capture_output=True, text=True, timeout=300,
    )
    if result.returncode != 0 or '1 passed' not in result.stdout:
        raise AssertionError(result.stdout + result.stderr)


class AssetUnit(unittest.TestCase):
    def test_straight_line_and_residual_floor(self):
        cargo_test('domain::asset::hardware_service::tests::straight_line_with_residual_floor', '--lib')

    def test_authenticated_vault_encryption(self):
        cargo_test('domain::pam::vault::tests::seals_with_random_nonce_and_authenticated_scope', '--lib')


class AssetIntegration(unittest.TestCase):
    def test_inventory_and_merchant_vault(self):
        if os.environ.get('AM01_DISPOSABLE_DATABASE') != 'yes' or not os.environ.get('AM01_TEST_DATABASE_URL'):
            self.skipTest('Memerlukan AM01_DISPOSABLE_DATABASE=yes dan AM01_TEST_DATABASE_URL pada database uji ber-seed AM01')
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--test', 'am01_inventory',
             'store_inventory_and_vault', '--', '--exact', '--ignored'],
            cwd=ROOT / 'osc_rest', capture_output=True, text=True, timeout=300,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('1 passed', result.stdout)


if __name__ == '__main__':
    unittest.main()
