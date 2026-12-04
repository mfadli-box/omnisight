"""Uji pembatasan Compose dan payload injeksi pada endpoint CT01 terisolasi."""
import json
import os
from pathlib import Path
import subprocess
import unittest
from urllib.error import HTTPError
from urllib.parse import quote, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener

ROOT = Path(__file__).resolve().parents[2]


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


class Validation(unittest.TestCase):
    def test_backend_compose_validator(self):
        subprocess.run(['cargo', 'test', '--lib', '--offline', '--manifest-path', str(ROOT / 'osc_rest/Cargo.toml'),
                        'compose_accepts_only_supported_service_fields'], check=True, timeout=300)

    def test_malicious_requests_rejected(self):
        base = os.environ.get('CT01_TEST_BASE_URL', '')
        token = os.environ.get('CT01_TEST_TOKEN', '')
        if os.environ.get('CT01_DISPOSABLE_API') != 'yes' or not base or not token:
            self.skipTest('Siapkan API CT01 terisolasi, CT01_TEST_BASE_URL, dan CT01_TEST_TOKEN dengan izin EXECUTE')
        url = urlsplit(base)
        self.assertIn(url.scheme, ('http', 'https'))
        self.assertTrue(url.hostname and not (url.username or url.password or url.query or url.fragment or url.path.strip('/')))
        opener = build_opener(NoRedirect())
        cases = [
            ('bad;id', 'services: {web: {image: alpine}}'),
            ('qa-test', "services: {web: {image: 'alpine;id'}}"),
            ('qa-test', "services: {web: {image: 'alpine$(id)'}}"),
            ('qa-test', "services: {web: {image: alpine, command: 'id'}}"),
            ('qa-test', "services: {web: {image: alpine, entrypoint: 'sh'}}"),
            ('qa-test', "services: {web: {image: alpine, container_name: 'web;id'}}"),
            ('qa-test', "services: {'web;id': {image: alpine}}"),
        ]
        for name, compose in cases:
            with self.subTest(name=name, compose=compose):
                request = Request(base.rstrip('/') + '/api/v1/ct/stacks/' + quote(name, safe='') + '/deploy',
                                  data=json.dumps({'compose_yaml': compose}).encode(), method='POST',
                                  headers={'Content-Type': 'application/json', 'Authorization': 'Bearer ' + token})
                try:
                    with opener.open(request, timeout=10) as response:
                        status = response.status
                except HTTPError as exc:
                    status = exc.code
                self.assertEqual(status, 400, 'Payload harus ditolak oleh validasi CT01')


if __name__ == '__main__':
    unittest.main()
