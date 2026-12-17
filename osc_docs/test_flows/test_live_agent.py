"""Uji baca telemetri aktif dengan token tenant dari berkas lokal."""

import json
import os
from pathlib import Path
import time
import unittest
from urllib.parse import urlencode
from urllib.request import ProxyHandler, Request, build_opener
from uuid import UUID


class LiveAgentTest(unittest.TestCase):
    def test_delivery(self):
        token_file = os.getenv("OSC_TEST_TOKEN_FILE")
        if not token_file:
            self.skipTest("Token tenant uji belum dikonfigurasi")
        agent = os.environ["OSC_TEST_AGENT_ID"]
        server = UUID(os.environ["OSC_TEST_SERVER_ID"])
        request = Request(
            "http://172.99.6.2:8080/api/v1/telemetry/metrics?"
            + urlencode({"agent_id": agent}),
            headers={
                "Authorization": "Bearer " + Path(token_file).read_text().strip(),
                "X-Company-ID": str(UUID(os.environ["OSC_TEST_COMPANY_ID"])),
            },
        )
        client = build_opener(ProxyHandler({}))
        previous = None
        for _ in range(9):
            with client.open(request, timeout=5) as response:
                data = json.load(response)
            matches = [row for row in data["agents"] if row["agent_id"] == agent]
            self.assertEqual(len(matches), 1)
            row = matches[0]
            self.assertTrue("hmac_key" not in row)
            self.assertEqual(UUID(row["server_id"]), server)
            self.assertIs(row["credential_active"], True)
            self.assertEqual(row["status"], "ONLINE")
            if expected := os.getenv("OSC_TEST_ENDPOINT_ROLE"):
                self.assertEqual(row["endpoint_role"], expected)
                self.assertRegex(row["active_endpoint"], r"^https://[^/@?#\s]+$")
            self.assertTrue(data["samples"])
            latest = max(sample["received_at"] for sample in data["samples"])
            if previous and latest != previous:
                return
            previous = latest
            time.sleep(3)
        self.fail("Tidak ada sampel baru dalam jendela uji agen 10 detik")
