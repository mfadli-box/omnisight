import datetime
import hashlib
import hmac
import json
import unittest
import uuid

from cm01_support import CM01Case
from phase1_support import request


class AgentTelemetry(CM01Case):
    def test_assignment_ingestion_and_replay(self):
        server = uuid.uuid4()
        self.addCleanup(self.cleanup_agent, server)
        with self.db.cursor() as cur:
            cur.execute("""INSERT INTO dat_server(server_id,company_id,area_id,server_hostname,ip_address,agent_node_id)
                VALUES (%s,%s,%s,'QA server','192.0.2.20','qa-agent')""",
                        (server, self.company, self.area))
        path = "/api/v1/agent/tenant-context"
        headers = {"X-Agent-ID": "qa-agent"}
        self.assertEqual(request(path, headers=headers)[0], 401)
        status, assignment = request(path, self.agent_secret, headers=headers)
        self.assertEqual(status, 200)
        self.assertEqual(assignment["company_id"], str(self.company))
        self.assertEqual(assignment["area_id"], str(self.area))
        payload = dict(assignment, timestamp=datetime.datetime.now(datetime.timezone.utc).isoformat(),
                       metrics=dict(cpu_percent=12, ram_used_bytes=1000, ram_total_bytes=2000,
                                    disk_used_percent=20, network_rx_bytes=45, network_tx_bytes=60))
        path = "/api/v1/telemetry/agent"

        def send(body):
            signature = hmac.new(self.agent_secret.encode(), json.dumps(body).encode(), hashlib.sha256)
            return request(path, payload=body, headers={"X-Agent-Signature": signature.hexdigest()})[0]

        self.assertEqual(send(dict(payload, area_id=str(uuid.uuid4()))), 403)
        self.assertEqual(send(payload), 204)
        self.assertEqual(send(payload), 409)
        with self.db.cursor() as cur:
            cur.execute("SELECT count(*) FROM log_agent_telemetry WHERE server_id=%s", (server,))
            self.assertEqual(cur.fetchone(), (1,))
            cur.execute("SELECT status FROM trx_agent_heartbeat WHERE server_id=%s", (server,))
            self.assertEqual(cur.fetchone(), ("ONLINE",))

    def cleanup_agent(self, server):
        with self.db.cursor() as cur:
            cur.execute("DELETE FROM log_agent_telemetry WHERE server_id=%s", (server,))
            cur.execute("DELETE FROM dat_server WHERE server_id=%s", (server,))


if __name__ == "__main__":
    unittest.main()
