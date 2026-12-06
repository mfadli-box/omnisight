"""Pengujian AG02; integrasi memerlukan layanan dan database uji terisolasi."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import unittest
from urllib.parse import urlsplit
from urllib.request import Request

ROOT = Path(__file__).resolve().parents[2]


class Collector(unittest.TestCase):
    def test_collector_contract(self):
        subprocess.run(['go', 'test', './internal/worklog/...'], cwd=ROOT / 'osc_auto',
                       check=True, timeout=120)


class Registration(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        names = ('AG02_TEST_ENDPOINT', 'AG02_TEST_AGENT_ID', 'AG02_TEST_AGENT_TOKEN',
                 'AG02_TEST_DATABASE_URL', 'AG02_TEST_REPORT')
        if os.environ.get('AG02_DISPOSABLE_ENV') != 'yes' or any(not os.environ.get(n) for n in names):
            raise unittest.SkipTest('Siapkan lingkungan AG02 terisolasi dan variabel AG02_TEST_*')
        try:
            import psycopg
        except ImportError as exc:
            raise unittest.SkipTest('psycopg versi 3 belum tersedia') from exc
        cls.db = psycopg.connect(os.environ['AG02_TEST_DATABASE_URL'])
        cls.addClassCleanup(cls.db.close)

    def test_report_is_registered_in_queue(self):
        endpoint = os.environ['AG02_TEST_ENDPOINT']
        url = urlsplit(endpoint)
        self.assertEqual(url.scheme, 'https')
        self.assertEqual(url.path, '/api/v1/agent/work-log')
        self.assertFalse(url.username or url.password or url.query or url.fragment)
        report = Path(os.environ['AG02_TEST_REPORT'])
        self.assertRegex(report.name, r'^\d{8}-\d{3}\.md$')
        content = report.read_bytes()
        self.assertLessEqual(len(content), 512 * 1024)
        path = 'osc_note/' + report.name
        agent = os.environ['AG02_TEST_AGENT_ID']
        with self.db.cursor() as cursor:
            cursor.execute('SELECT count(*) FROM trx_ai_work_log l JOIN dat_server s ON s.server_id=l.source_server_id WHERE s.agent_node_id=%s AND l.doc_path=%s', (agent, path))
            self.assertEqual(cursor.fetchone()[0], 0, 'Gunakan laporan uji yang belum terdaftar')
        payload = json.dumps({'agent_id': agent, 'doc_path': path, 'filename': report.name,
                              'checksum_sha256': hashlib.sha256(content).hexdigest(),
                              'size_bytes': len(content)}).encode()
        request = Request(endpoint, data=payload, method='POST', headers={
            'Content-Type': 'application/json', 'Authorization': 'Bearer ' + os.environ['AG02_TEST_AGENT_TOKEN'],
            'X-Agent-ID': agent})
        # Jangan meneruskan kredensial pada redirect.
        from urllib.request import HTTPRedirectHandler, build_opener
        class NoRedirect(HTTPRedirectHandler):
            def redirect_request(self, *args, **kwargs):
                return None
        with build_opener(NoRedirect()).open(request, timeout=10) as response:
            self.assertTrue(200 <= response.status < 300)
        with self.db.cursor() as cursor:
            cursor.execute('SELECT count(*) FROM trx_ai_work_log l JOIN trx_directus_sync_queue q USING (log_id) JOIN dat_server s ON s.server_id=l.source_server_id WHERE s.agent_node_id=%s AND l.doc_path=%s', (agent, path))
            self.assertGreater(cursor.fetchone()[0], 0, 'Laporan belum tercatat dalam antrean')


if __name__ == '__main__':
    unittest.main()
