"""Uji test flight agen dan REST pada stack Docker serta volume PostgreSQL sementara."""

import hashlib
import hmac
import json
import os
from pathlib import Path
import ssl
import time
import unittest
from urllib.error import HTTPError, URLError
from urllib.request import HTTPSHandler, ProxyHandler, Request, build_opener
from uuid import uuid4

from osc_docs.db_test import check_database


class AgentTelemetryTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        project = os.environ.get("OMNISIGHT_DB_TEST_PROJECT", "")
        ca_file = os.environ.get("OMNISIGHT_TELEMETRY_CA_FILE")
        hmac_file = os.environ.get("OMNISIGHT_AGENT_HMAC_FILE")
        if not project.endswith("-check") or not ca_file or not hmac_file:
            raise unittest.SkipTest("Tentukan proyek basis data uji dan berkas CA serta HMAC uji")

        cls.url = "https://172.99.6.2:8443/api/v1/telemetry/ingest"
        cls.key = Path(hmac_file).read_bytes().strip()
        cls.http = build_opener(
            ProxyHandler({}),
            HTTPSHandler(context=ssl.create_default_context(cafile=ca_file)),
        )

    def test_agent_sample_and_scheduler(self):
        check_database("""
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT FROM public.dat_agent a
        JOIN public.trx_agent_telemetry history USING (agent_id, company_id)
        JOIN public.trx_telemetry_latest latest USING (agent_id)
        JOIN public.dat_company c ON c.id = a.company_id
        WHERE a.agent_id = 'flight-agent' AND c.code = 'QA-AUTO'
          AND a.status = 'ONLINE' AND a.last_seen_at >= now() - interval '2 minutes'
          AND history.payload->>'agent_id' = a.agent_id AND latest.payload->>'os' = 'linux'
          AND history.payload->>'hostname' <> 'signed-fixture'
    ) OR NOT EXISTS (
        SELECT FROM public.trx_summary_daily s JOIN public.dat_company c ON c.id = s.company_id
        WHERE c.code = 'QA-AUTO' AND s.metric_code = 'log.activity.count' AND s.metric_value > 0
    ) OR NOT EXISTS (
        SELECT FROM public.trx_summary_monthly s JOIN public.dat_company c ON c.id = s.company_id
        WHERE c.code = 'QA-AUTO' AND s.metric_code = 'log.activity.count' AND s.metric_value > 0
    ) OR EXISTS (SELECT FROM public.trx_summary_pending)
        OR NOT EXISTS (SELECT FROM public.dat_company WHERE code = 'QA-OTHER') THEN
        RAISE EXCEPTION 'Telemetri agen atau hasil pemeliharaan belum tersimpan';
    END IF;
    IF has_table_privilege('omnisight_maintenance', 'public.trx_agent_telemetry', 'SELECT')
        OR has_function_privilege('omnisight_user', 'public.run_database_maintenance()', 'EXECUTE')
        THEN RAISE EXCEPTION 'Hak role pemeliharaan atau REST terlalu luas';
    END IF;
END $$;
SELECT set_config('omnisight.company_id', id::text, true)
FROM public.dat_company WHERE code = 'QA-OTHER';
SET LOCAL ROLE omnisight_user;
DO $$
BEGIN
    IF EXISTS (SELECT FROM public.trx_agent_telemetry WHERE agent_id = 'flight-agent') THEN
        RAISE EXCEPTION 'Sampel agen terlihat dari perusahaan lain';
    END IF;
END $$;
""")

    def test_tls_signature_timestamp_and_replay(self):
        agent = "flight-agent"
        marker = uuid4().hex
        body = json.dumps({
            "agent_id": agent, "hostname": "signed-fixture", "os": "linux",
            "cpu_percent": 10, "memory_total_bytes": 100, "memory_used_bytes": 20,
            "disk_total_bytes": 100, "disk_used_bytes": 30, "interfaces": [],
            "test_flight_id": marker,
        }).encode()

        def signed_headers(timestamp, nonce, agent_id=agent):
            digest = hashlib.sha256(body).hexdigest()
            message = f"{agent_id}:{timestamp}:{nonce}:{digest}".encode()
            return {
                "Content-Type": "application/json",
                "X-Agent-ID": agent_id,
                "X-Timestamp": str(timestamp),
                "X-Nonce": str(nonce),
                "X-Signature": hmac.digest(self.key, message, "sha256").hex(),
            }

        def post(headers, payload=body):
            try:
                with self.http.open(Request(self.url, payload, headers), timeout=5) as response:
                    return response.status
            except HTTPError as error:
                with error:
                    return error.code

        untrusted = build_opener(ProxyHandler({}))
        with self.assertRaises(URLError) as error:
            untrusted.open(Request(self.url, body), timeout=5)
        self.assertIsInstance(error.exception.reason, ssl.SSLCertVerificationError)

        now = int(time.time())
        valid = signed_headers(now, uuid4())
        self.assertEqual(post({}), 401)
        self.assertEqual(post(signed_headers(now, uuid4(), "unknown-agent")), 401)
        self.assertEqual(post(signed_headers(now, uuid4()), body + b"\n"), 401)
        self.assertEqual(post(signed_headers(now - 600, uuid4())), 401)
        self.assertEqual(post(valid), 200)
        self.assertEqual(post(valid), 401)

        check_database(f"""
DO $$
BEGIN
    IF (SELECT count(*) FROM public.trx_agent_telemetry WHERE agent_id = 'flight-agent'
        AND payload->>'test_flight_id' = '{marker}') <> 1 THEN
        RAISE EXCEPTION 'Permintaan uji HMAC harus tersimpan tepat sekali';
    END IF;
END $$;
""")
