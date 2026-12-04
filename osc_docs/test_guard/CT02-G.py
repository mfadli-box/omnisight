"""Uji klasifikasi dan pencatatan audit perintah terminal CT02."""
import json
import os
from pathlib import Path
import secrets
import subprocess
import time
import tempfile
import unittest
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[2]


class TerminalAudit(unittest.TestCase):
    def test_classifier_in_isolation(self):
        with tempfile.TemporaryDirectory(prefix='ct02-qa-') as directory:
            binary = str(Path(directory) / 'classifier-test')
            subprocess.run(['rustc', '--test', str(ROOT / 'osc_rest/src/domain/container/terminal_handler.rs'),
                            '-o', binary], check=True, timeout=60)
            subprocess.run([binary], check=True, timeout=60)

    def test_backend_fragmented_command_classification(self):
        result = subprocess.run(['cargo', 'test', '--lib', '--offline', '--manifest-path',
                                 str(ROOT / 'osc_rest/Cargo.toml'), 'fragmented_and_edited_commands'],
                                check=True, timeout=300, capture_output=True, text=True)
        self.assertIn('1 passed', result.stdout, 'Pengujian klasifikasi tidak terdaftar atau tidak dijalankan')

    def test_database_audit_for_terminal_commands(self):
        base = os.environ.get('CT02_TEST_WS_BASE', '').rstrip('/')
        container = os.environ.get('CT02_TEST_CONTAINER', '')
        dsn = os.environ.get('CT02_TEST_DATABASE_URL', '')
        if os.environ.get('CT02_DISPOSABLE_ENV') != 'yes' or not base or not container or not dsn:
            self.skipTest('Siapkan CT02 terisolasi, WebSocket, container, dan CT02_TEST_DATABASE_URL')
        url = urlsplit(base)
        self.assertTrue(url.scheme in ('ws', 'wss') and url.hostname and not
                        (url.username or url.password or url.query or url.fragment or url.path.strip('/')))
        self.assertRegex(container, r'^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}$')
        try:
            import websocket
        except ImportError:
            self.fail('Paket websocket-client diperlukan untuk uji integrasi CT02')
        env = os.environ.copy()
        env['PGDATABASE'] = dsn
        def query(sql):
            return subprocess.run(['psql', '-X', '-qAt', '-v', 'ON_ERROR_STOP=1', '-c', sql],
                                  env=env, check=True, capture_output=True, text=True, timeout=10).stdout.strip()
        start = query('SELECT clock_timestamp()::text')
        marker = 'ct02_' + secrets.token_hex(12)
        token = os.environ.get('CT02_TEST_TOKEN', '')
        cookie = os.environ.get('CT02_TEST_COOKIE', '')
        headers = ([f'Authorization: Bearer {token}'] if token else []) + ([f'Cookie: {cookie}'] if cookie else [])
        ws = websocket.create_connection(f'{base}/ws/v1/containers/{container}/exec', header=headers, timeout=10)
        try:
            # Path acak tidak ada; mkfs --help tidak memformat perangkat.
            for command in (f'rm -rf /tmp/{marker}', 'mkfs --help', f"printf '%s%s\\n' '{marker[:len(marker)//2]}' '{marker[len(marker)//2:]}'"):
                ws.send(command + '\n')
            deadline = time.monotonic() + 15
            output = ''
            while marker not in output and time.monotonic() < deadline:
                ws.settimeout(max(0.1, deadline - time.monotonic()))
                part = ws.recv()
                if not part:
                    break
                output += part.decode('utf-8', 'replace') if isinstance(part, bytes) else part
            self.assertIn(marker, output, 'Sesi terminal tidak memproses input')
        finally:
            ws.close()
        # Nilai container dan timestamp telah dibatasi atau dihasilkan PostgreSQL sendiri.
        sql = ("SELECT row_to_json(t) FROM (SELECT executed_command, is_flagged_danger, danger_reason "
               "FROM log_container_exec_audit WHERE container_id = '" + container + "' "
               "AND created_at >= '" + start.replace("'", "''") + "'::timestamptz) t")
        deadline = time.monotonic() + 10
        rows = []
        while time.monotonic() < deadline:
            rows = [json.loads(line) for line in query(sql).splitlines()]
            reasons = {row['danger_reason'] for row in rows if row['is_flagged_danger']}
            if {'RM_RECURSIVE_FORCE', 'MKFS'} <= reasons:
                break
            time.sleep(0.25)
        self.assertTrue(any(row['is_flagged_danger'] and row['danger_reason'] == 'RM_RECURSIVE_FORCE' for row in rows), 'Audit rm -rf tidak ditemukan')
        self.assertTrue(any(row['is_flagged_danger'] and row['danger_reason'] == 'MKFS' for row in rows), 'Audit mkfs tidak ditemukan')
        self.assertTrue(any(not row['is_flagged_danger'] for row in rows), 'Audit perintah biasa tidak ditemukan')


if __name__ == '__main__':
    unittest.main()
