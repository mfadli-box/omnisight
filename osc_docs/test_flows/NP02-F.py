"""Uji IPAM NP02; integrasi database memerlukan database uji disposable."""
import os
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class IPAMTests(unittest.TestCase):
    def test_rogue_detection_and_signed_report(self):
        env = os.environ.copy()
        env.setdefault('GOCACHE', '/tmp/omnisight-np02-qa-go-cache')
        result = subprocess.run(
            ['go', 'test', './internal/ipam', '-run',
             '^(TestARPAndNDPDiscovery|TestWorkerSignedReportAndFastScan|TestSubnet24ComparisonUnderFiveSeconds)$', '-count=1'],
            cwd=ROOT / 'osc_auto', env=env, capture_output=True, text=True, timeout=120)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_postgresql_cidr_inet(self):
        if not os.environ.get('NP02_TEST_DATABASE_URL'):
            self.skipTest('Memerlukan NP02_TEST_DATABASE_URL dan psql untuk kalkulasi PostgreSQL')
        sql = """
SELECT network('192.0.2.5/29'::inet)::text,
       broadcast('192.0.2.5/29'::inet)::text,
       host('192.0.2.1'::inet + 1),
       '192.0.2.7'::inet <<= '192.0.2.0/29'::cidr,
       '192.0.2.8'::inet <<= '192.0.2.0/29'::cidr,
       host('2001:db8::1'::inet + 1),
       '2001:db8::2'::inet <<= '2001:db8::/127'::cidr;
"""
        result = subprocess.run(['psql', '-X', '-A', '-t', '-v', 'ON_ERROR_STOP=1'],
                                input=sql, capture_output=True, text=True, timeout=30,
                                env={**os.environ, 'PGDATABASE': os.environ['NP02_TEST_DATABASE_URL']})
        self.assertEqual(result.returncode, 0, 'Kueri PostgreSQL gagal; periksa koneksi dan ketersediaan psql')
        self.assertEqual(result.stdout.strip(), '192.0.2.0/29|192.0.2.7/29|192.0.2.2|t|f|2001:db8::2|f')

    def test_allocation_api_and_concurrent_claims(self):
        if os.environ.get('NP02_DISPOSABLE_DATABASE') != 'yes' or not os.environ.get('NP02_TEST_DATABASE_URL'):
            self.skipTest('Memerlukan NP02_DISPOSABLE_DATABASE=yes dan NP02_TEST_DATABASE_URL pada database uji ber-seed dan migrasi NP02')
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--manifest-path', 'osc_rest/Cargo.toml',
             '--test', 'np02_ipam', '--', '--ignored'],
            cwd=ROOT, capture_output=True, text=True, timeout=300)
        self.assertEqual(result.returncode, 0, 'Uji integrasi alokasi gagal; periksa konfigurasi database uji dan hasil cargo secara lokal')

    def test_rogue_report_end_to_end(self):
        self.skipTest('Laporan observasi Agent diuji oleh phase3_docker.py dengan PostgreSQL sementara')


if __name__ == '__main__':
    unittest.main()
