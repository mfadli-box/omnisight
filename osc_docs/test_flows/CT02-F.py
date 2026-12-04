"""Uji streaming terminal CT02 pada container pengujian yang terisolasi."""
import concurrent.futures
import os
import re
import secrets
import time
import unittest
from urllib.parse import urlsplit


class TerminalStreaming(unittest.TestCase):
    def test_concurrent_interactive_streaming(self):
        base = os.environ.get('CT02_TEST_WS_BASE', '').rstrip('/')
        container = os.environ.get('CT02_TEST_CONTAINER', '')
        if os.environ.get('CT02_DISPOSABLE_ENV') != 'yes' or not base or not container:
            self.skipTest('Siapkan lingkungan CT02 terisolasi, CT02_TEST_WS_BASE, dan CT02_TEST_CONTAINER')
        url = urlsplit(base)
        self.assertTrue(url.scheme in ('ws', 'wss') and url.hostname and not
                        (url.username or url.password or url.query or url.fragment or url.path.strip('/')))
        self.assertRegex(container, r'^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$')
        try:
            import websocket
        except ImportError:
            self.fail('Paket websocket-client diperlukan untuk uji integrasi CT02')
        token = os.environ.get('CT02_TEST_TOKEN', '')
        cookie = os.environ.get('CT02_TEST_COOKIE', '')
        headers = ([f'Authorization: Bearer {token}'] if token else []) + ([f'Cookie: {cookie}'] if cookie else [])

        def session(index):
            marker = 'ct02_' + secrets.token_hex(12) + '_' + str(index)
            ws = websocket.create_connection(f'{base}/ws/v1/containers/{container}/exec',
                                             header=headers, timeout=10, http_proxy_host=None)
            try:
                # Banyak input dan output kecil menguji pemisahan frame dan integritas stream.
                for number in range(20):
                    ws.send(f"printf '%s%s\\n' '{marker[:len(marker)//2]}' '{marker[len(marker)//2:]}_{number:02d}'\n")
                received = ''
                deadline = time.monotonic() + 30
                while time.monotonic() < deadline and not all(f'{marker}_{i:02d}' in received for i in range(20)):
                    ws.settimeout(max(0.1, deadline - time.monotonic()))
                    chunk = ws.recv()
                    if not chunk:
                        break
                    received += chunk.decode('utf-8', 'replace') if isinstance(chunk, bytes) else chunk
                    if len(received) > 1024 * 1024:
                        raise AssertionError('Output terminal melebihi batas pengujian')
                missing = [i for i in range(20) if not re.search(re.escape(marker) + f'_{i:02d}', received)]
                if missing:
                    raise AssertionError(f'Output terminal hilang: {missing}')
            finally:
                ws.close()

        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
            list(pool.map(session, range(4)))


if __name__ == '__main__':
    unittest.main()
