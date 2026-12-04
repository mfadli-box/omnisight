"""Pemeriksaan CM03; database harus khusus pengujian dan telah dimigrasi."""
import datetime
import gzip
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
import uuid

ROOT = Path(__file__).resolve().parents[2]


class HostRotation(unittest.TestCase):
    def test_rotation_compresses_and_expires_old_archives(self):
        binary = shutil.which('logrotate')
        if not binary:
            self.skipTest('logrotate tidak tersedia')
        config = (ROOT / 'osc_auto/deploy/logrotate.conf').read_text()
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            first = path / 'osc_auto.log'
            second = path / 'osc_rest.log'
            config = config.replace('/var/log/omnisight/osc_auto.log', str(first))
            config = config.replace('/var/log/omnisight/osc_rest.log', str(second))
            conf = path / 'logrotate.conf'
            conf.write_text(config)
            first.write_text('CM03 rotation test\n')
            old = path / 'osc_auto.log-20200101000000.gz'
            with gzip.open(old, 'wt') as stream:
                stream.write('expired\n')
            os.utime(old, (1, 1))
            subprocess.run([binary, '-f', '-s', str(path / 'status'), str(conf)],
                           check=True, capture_output=True, text=True)
            archives = list(path.glob('osc_auto.log-*.gz'))
            self.assertFalse(old.exists(), 'Arsip yang melampaui maxage belum dihapus')
            self.assertEqual(len(archives), 1)
            with gzip.open(archives[0], 'rt') as stream:
                self.assertEqual(stream.read(), 'CM03 rotation test\n')
            self.assertEqual(first.read_text(), '')


class Database(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        dsn = os.environ.get('CM03_TEST_DATABASE_URL')
        if not dsn or os.environ.get('CM03_DISPOSABLE_DATABASE') != 'yes':
            raise unittest.SkipTest('Siapkan CM03_TEST_DATABASE_URL dan CM03_DISPOSABLE_DATABASE=yes untuk database uji terisolasi')
        try:
            import psycopg
        except ImportError as exc:
            raise unittest.SkipTest('psycopg versi 3 belum tersedia') from exc
        cls.db = psycopg.connect(dsn)
        cls.addClassCleanup(cls.db.close)

    def tearDown(self):
        self.db.rollback()

    def test_monthly_partition_routes_current_and_next_month(self):
        with self.db.cursor() as cur:
            cur.execute("SELECT date_trunc('month', now() AT TIME ZONE 'UTC')::date")
            current = cur.fetchone()[0]
            for offset in (0, 1):
                year = current.year + (current.month - 1 + offset) // 12
                month = (current.month - 1 + offset) % 12 + 1
                timestamp = datetime.datetime(year, month, 1, tzinfo=datetime.timezone.utc)
                name = f'log_system_event_y{year}m{month:02d}'
                cur.execute("INSERT INTO log_system_event (subsystem, message, created_at) VALUES (%s, %s, %s) RETURNING tableoid::regclass::text", ('osc_docs', 'CM03 QA', timestamp))
                self.assertEqual(cur.fetchone()[0].split('.')[-1], name)

    def test_audit_trail_insert(self):
        marker = uuid.uuid4().hex
        with self.db.cursor() as cur:
            cur.execute("INSERT INTO trx_audit_trail (action, resource_name, resource_id) VALUES (%s, %s, %s) RETURNING id", ('CREATE', 'cm03_qa', marker))
            audit_id = cur.fetchone()[0]
            cur.execute('SELECT action, resource_name, resource_id FROM trx_audit_trail WHERE id = %s', (audit_id,))
            self.assertEqual(cur.fetchone(), ('CREATE', 'cm03_qa', marker))


if __name__ == '__main__':
    unittest.main()
