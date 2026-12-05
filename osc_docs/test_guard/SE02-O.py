"""Pemeriksaan terbatas risiko OWASP pada API SE02; bukan sertifikasi Top 10."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'test_flows'))
from cm01_support import CM01Case
from phase1_support import request


class OwaspSE02(CM01Case):
    def test_broken_access_control_for_feed_and_ingest(self):
        feed = '/api/v1/se/threats'
        ingest = '/api/v1/se/siem/ingest'
        event = {'hostname': 'qa-host', 'facility': 1, 'severity': 4, 'message': 'qa fixture'}
        status, result = self.login()
        self.assertEqual(status, 200)
        token = result['data']['access_token']
        for credential in (None, token, 'invalid-token'):
            with self.subTest(credential='none' if credential is None else 'supplied'):
                self.assertIn(request(feed, credential)[0], (401, 403))
                self.assertIn(request(ingest, credential, event)[0], (401, 403))

    def test_injection_block_and_audit_redaction(self):
        path = '/baas/v1/public/companies'
        payload = "' OR 1=1 QA_OWASP_FIXTURE"
        self.assertEqual(request(path, payload={'comment': payload})[0], 403)
        with self.db.cursor() as cur:
            cur.execute("SELECT payload_dump FROM log_security_guard WHERE request_uri=%s AND event_type='SQLI_ATTEMPT' ORDER BY created_at DESC LIMIT 1", (path,))
            row = cur.fetchone()
        self.assertIsNotNone(row)
        self.assertEqual(row[0], 'quoted boolean tautology')
        self.assertNotIn(payload, row[0])


if __name__ == '__main__':
    unittest.main()
