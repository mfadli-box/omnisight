import sys
import unittest
import urllib.parse
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "test_flows"))
from cm01_support import CM01Case
from phase1_support import request


class ThreatGuard(CM01Case):
    def test_inert_xml_declaration_is_rejected_and_redacted(self):
        path = "/baas/v1/public/companies"
        query = urllib.parse.urlencode({"filter": "<!DOCTYPE qa_fixture>"})
        self.assertEqual(request(path + "?" + query)[0], 403)
        self.assertEqual(request(path, payload={"comment": "<script>qa_fixture</script>"})[0], 403)
        self.assertEqual(request(path + "?filter=OmniSight")[0], 200)
        with self.db.cursor() as cur:
            cur.execute("""SELECT event_type,payload_dump FROM log_security_guard
                WHERE request_uri=%s AND event_type IN ('XXE_ATTEMPT','XSS_ATTEMPT')""", (path,))
            events = set(cur.fetchall())
        self.assertIn(("XXE_ATTEMPT", "signature matched"), events)
        self.assertIn(("XSS_ATTEMPT", "signature matched"), events)

    def test_global_feed_requires_permission(self):
        self.assertEqual(request("/api/v1/se/threats")[0], 403)
        status, result = self.login()
        self.assertEqual(status, 200)
        self.assertEqual(request("/api/v1/se/threats", result["data"]["access_token"])[0], 403)


if __name__ == "__main__":
    unittest.main()
