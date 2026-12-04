"""Uji endpoint HMAC dan replay dengan database uji terisolasi."""
import datetime
import hashlib
import hmac
import json
import sys
import unittest
import uuid
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'test_flows'))
from cm01_support import CM01Case
from phase1_support import request


class TelemetryGuard(CM01Case):
    def test_invalid_signature_and_replay(self):
        server = uuid.uuid4()
        self.addCleanup(self.cleanup_agent, server)
        with self.db.cursor() as cur:
            cur.execute("""INSERT INTO dat_server(server_id,company_id,area_id,server_hostname,ip_address,agent_node_id)
                           VALUES (%s,%s,%s,'QA server','192.0.2.20','qa-agent')""",
                        (server, self.company, self.area))
        status, assignment = request('/api/v1/agent/tenant-context', self.agent_secret,
                                     headers={'X-Agent-ID': 'qa-agent'})
        self.assertEqual(status, 200)
        now = datetime.datetime.now(datetime.timezone.utc)
        payload = dict(assignment, timestamp=now.isoformat(),
                       metrics=dict(cpu_percent=12, ram_used_bytes=1000, ram_total_bytes=2000,
                                    disk_used_percent=20, network_rx_bytes=45, network_tx_bytes=60))

        def send(body, signature=None):
            if signature is None:
                signature = hmac.new(self.agent_secret.encode(), json.dumps(body).encode(), hashlib.sha256).hexdigest()
            return request('/api/v1/telemetry/agent', payload=body,
                           headers={'X-Agent-Signature': signature})[0]

        self.assertEqual(send(payload, '00' * 32), 401)
        self.assertEqual(send(payload, 'invalid'), 401)
        old = dict(payload, timestamp=(now - datetime.timedelta(minutes=6)).isoformat())
        self.assertEqual(send(old), 400)
        with self.db.cursor() as cur:
            cur.execute('SELECT count(*) FROM log_agent_telemetry WHERE server_id=%s', (server,))
            self.assertEqual(cur.fetchone(), (0,))
        self.assertEqual(send(payload), 204)
        self.assertEqual(send(payload), 409)
        with self.db.cursor() as cur:
            cur.execute('SELECT count(*) FROM log_agent_telemetry WHERE server_id=%s', (server,))
            self.assertEqual(cur.fetchone(), (1,))

    def cleanup_agent(self, server):
        with self.db.cursor() as cur:
            cur.execute('DELETE FROM log_agent_telemetry WHERE server_id=%s', (server,))
            cur.execute('DELETE FROM dat_server WHERE server_id=%s', (server,))


if __name__ == '__main__':
    unittest.main()
