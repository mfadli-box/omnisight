"""Uji integrasi tanda tangan WAF dan pencatatan audit pada database uji."""
import sys
import unittest
import urllib.parse
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'test_flows'))
from cm01_support import CM01Case
from phase1_support import request


class ThreatGuard(CM01Case):
    def test_attack_signatures_and_audit(self):
        path = '/baas/v1/public/companies'
        cases = (
            ("' OR 1=1", 'SQLI_ATTEMPT', 'quoted boolean tautology'),
            ('<!DOCTYPE qa_fixture>', 'XXE_ATTEMPT', 'signature matched'),
            ('<script>qa_fixture</script>', 'XSS_ATTEMPT', 'signature matched'),
            ('../../qa_fixture', 'PATH_TRAVERSAL', 'parent path segment'),
        )
        for payload, event, pattern in cases:
            for location in ('query', 'json'):
                with self.subTest(event=event, location=location):
                    with self.db.cursor() as cur:
                        cur.execute('SELECT count(*) FROM log_security_guard WHERE request_uri=%s AND event_type=%s AND payload_dump=%s', (path, event, pattern))
                        before = cur.fetchone()[0]
                    if location == 'query':
                        status, _ = request(path + '?' + urllib.parse.urlencode({'filter': payload}))
                    else:
                        status, _ = request(path, payload={'comment': payload})
                    self.assertEqual(status, 403)
                    with self.db.cursor() as cur:
                        cur.execute('SELECT count(*) FROM log_security_guard WHERE request_uri=%s AND event_type=%s AND payload_dump=%s AND source_ip IS NOT NULL', (path, event, pattern))
                        self.assertGreater(cur.fetchone()[0], before, 'Insiden tidak tercatat dengan IP dan pola yang diharapkan')
        self.assertEqual(request(path + '?filter=OmniSight')[0], 200)

    def test_global_feed_requires_permission(self):
        self.assertEqual(request('/api/v1/se/threats')[0], 403)
        status, result = self.login()
        self.assertEqual(status, 200)
        self.assertEqual(request('/api/v1/se/threats', result['data']['access_token'])[0], 403)


if __name__ == '__main__':
    unittest.main()
