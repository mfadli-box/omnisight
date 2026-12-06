"""Verifikasi kontrak Tahap 2 dengan PostgreSQL dan daemon Docker uji."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import hmac
import io
import json
import os
import secrets
import subprocess
import tarfile
import unittest
import uuid
from datetime import datetime, timedelta, timezone

import websocket

from cm01_support import CM01Case
from phase1_support import request


class Phase2(CM01Case):
    def test_telemetry_uptime_proxy_and_container(self):
        agent = "qa-agent"
        server = uuid.uuid4()
        target = uuid.uuid4()
        host = uuid.uuid4()
        other_company = uuid.uuid4()
        self.addCleanup(self.remove_fixtures, server, other_company)
        for code in ("MN01", "MN02", "CT01", "CT02", "NP01"):
            self.db.execute("INSERT INTO dat_menu(group_code,sub_module_code,menu_name,route_path) VALUES (%s,%s,%s,%s)",
                            (code[:2], code, code, "/" + code.lower()))
        self.db.execute("INSERT INTO dat_permission(role_id,menu_id,can_create,can_read,can_update,can_execute) "
                        "SELECT %s,menu_id,true,true,true,true FROM dat_menu", (self.role,))
        self.db.execute("INSERT INTO dat_company(company_id,company_code,company_name) VALUES (%s,'QA2','QA 2')",
                        (other_company,))
        self.db.execute("INSERT INTO dat_server(server_id,company_id,area_id,server_hostname,ip_address,agent_node_id) "
                        "VALUES (%s,%s,%s,'QA Agent','192.0.2.22',%s)", (server, self.company, self.area, agent))
        self.db.execute("INSERT INTO dat_uptime_target(target_id,company_id,target_name,endpoint_url,probe_server_id) "
                        "VALUES (%s,%s,'QA Agent Probe','http://127.0.0.1',%s)", (target, self.company, server))
        self.db.execute("INSERT INTO dat_uptime_target(company_id,target_name,endpoint_url) "
                        "VALUES (%s,'Target perusahaan lain','http://127.0.0.1')", (other_company,))
        self.db.execute("INSERT INTO dat_docker_host(host_id,company_id,host_name,host_ip) VALUES (%s,%s,'Docker QA','192.0.2.22')",
                        (host, self.company))
        status, login = self.login()
        self.assertEqual(status, 200)
        token = login["data"]["access_token"]
        timestamp = datetime.now(timezone.utc)
        status, assignment = request("/api/v1/agent/tenant-context", self.agent_secret, headers={"X-Agent-ID": agent})
        self.assertEqual(status, 200)
        base = dict(cpu_percent=20, ram_used_bytes=100, ram_total_bytes=200, disk_used_percent=12)
        payload = [
            dict(assignment, timestamp=(timestamp - timedelta(seconds=1)).isoformat(),
                 metrics=dict(base, network_rx_bytes=100, network_tx_bytes=100, disk_read_bytes=100, disk_write_bytes=100)),
            dict(assignment, timestamp=timestamp.isoformat(),
                 metrics=dict(base, network_rx_bytes=200, network_tx_bytes=300, disk_read_bytes=400, disk_write_bytes=500)),
        ]
        self.assertEqual(self.signed("/api/v1/telemetry/agent", payload), 204)
        status, metrics = request("/api/v1/mn/agent-metrics", token)
        self.assertEqual(status, 200)
        self.assertEqual(metrics[0]["disk_write_bytes_per_second"], 400)
        self.assertEqual(metrics[0]["network_rx_bytes_per_second"], 100)
        report = {"agent_id": agent, "timestamp": timestamp.isoformat(), "results": [
            {"target_id": str(target), "status": "UP", "checked_at": timestamp.isoformat(),
             "latency_ms": 4, "http_status_code": 200}
        ]}
        self.assertEqual(self.signed("/api/v1/agent/probe-report", report), 204)
        self.assertEqual(self.signed("/api/v1/agent/probe-report", report), 409)
        status, uptime = request("/api/v1/mn/uptime", token)
        self.assertEqual(status, 200)
        self.assertEqual(len(uptime), 1)
        self.assertTrue(uptime[0]["is_up"])
        self.assertEqual(len(uptime[0]["last_24h"]), 24)
        self.assertEqual(len(uptime[0]["last_30d"]), 30)
        self.assertEqual(uptime[0]["last_24h"][-1]["successful"], 1)
        self.assertEqual(request(f"/api/v1/mn/uptime?company_id={other_company}", token)[0], 403)

        root = "/api/v1/np/vhosts"
        vhost = dict(domain_name=f"{secrets.token_hex(8)}.example.test",
                     forward_host="127.0.0.1", forward_port=8080, ssl_forced=True, hsts_enabled=True)
        self.assertEqual(request(root, token, vhost)[0], 201)
        self.assertEqual(request(root, token, vhost)[0], 409)
        status, rows = request(root, token)
        self.assertEqual(status, 200)
        self.assertEqual(rows[0]["certificate"]["status"], "PENDING")
        resource = root + "/" + rows[0]["vhost_id"]
        self.assertEqual(request(resource, token, dict(vhost, hsts_enabled=False), "PATCH")[0], 204)
        self.assertEqual(request(resource + "/renew", token, method="POST")[0], 202)

        stack = "/api/v1/ct/stacks/smoke"
        image = os.environ["CT01_TEST_IMAGE"]
        prefix = f"ct01_{self.company.hex}_smoke"
        self.addCleanup(self.remove_stack, prefix)
        self.assertEqual(request(stack + "/deploy", token, {"compose_yaml": f"services:\n  worker:\n    image: {image}\n"})[0], 204)
        status, hosts = request("/api/v1/ct/hosts", token)
        self.assertEqual(status, 200)
        self.assertEqual(hosts, [{"host_id": str(host), "host_name": "Docker QA", "host_ip": "192.0.2.22",
                                  "status": "ONLINE", "can_deploy": True}])
        deployment = {"host_id": str(host), "stack_name": "smoke",
                      "compose_content": f"services:\n  worker:\n    image: {image}\n"}
        for payload, expected in [
            ({"compose_content": deployment["compose_content"]}, 400),
            (dict(deployment, stack_name="other"), 400),
            (dict(deployment, host_id=str(uuid.uuid4())), 404),
        ]:
            self.assertEqual(request(stack + "/deploy", token, payload)[0], expected)
        self.db.execute("UPDATE dat_docker_host SET status='OFFLINE' WHERE host_id=%s", (host,))
        self.assertEqual(request("/api/v1/ct/hosts", token)[1][0]["status"], "OFFLINE")
        self.assertEqual(request(stack + "/deploy", token, deployment)[0], 412)
        self.db.execute("UPDATE dat_docker_host SET status='ONLINE' WHERE host_id=%s", (host,))
        self.assertEqual(request(stack + "/deploy", token, deployment)[0], 204)
        self.assertEqual(request(stack, token)[1]["services"][0]["state"], "running")
        self.assertEqual(request(stack + "/deploy", token,
                                 {"compose_yaml": f"services: {{worker: {{image: {image}, privileged: true}}}}"}
                                 )[0], 400)
        status, inventory = request("/api/v1/ct/images", token)
        self.assertEqual(status, 200)
        container = inventory["hosts"][0]["containers"][0]["container_id"]
        owned = self.make_dangling_image(self.company)
        foreign = self.make_dangling_image(other_company)
        self.assertEqual(request("/api/v1/ct/images/prune", token, {"host_id": str(uuid.uuid4())})[0], 404)
        status, pruned = request("/api/v1/ct/images/prune", token, {"host_id": str(host)})
        self.assertEqual(status, 200)
        self.assertGreater(pruned["reclaimed_bytes"], 0)
        self.assertNotEqual(subprocess.run(["docker", "image", "inspect", owned], capture_output=True).returncode, 0)
        self.assertEqual(subprocess.run(["docker", "image", "inspect", foreign], capture_output=True).returncode, 0)
        self.assertEqual(self.db.execute("SELECT reclaimed_bytes FROM trx_docker_prune_job WHERE host_id=%s",
                                         (host,)).fetchone()[0], pruned["reclaimed_bytes"])

        fresh = datetime.now(timezone.utc).isoformat()
        incident = dict(agent_id=agent, timestamp=fresh, container_id=container, action="restart", oom_killed=False)
        self.assertEqual(self.signed("/api/v1/agent/docker-incidents", incident), 204)
        self.assertEqual(self.signed("/api/v1/agent/docker-incidents", incident), 409)
        docker_metrics = dict(agent_id=agent, timestamp=fresh, containers=[
            dict(container_id=container, cpu_percent=10, memory_used_bytes=100, memory_limit_bytes=200)])
        self.assertEqual(self.signed("/api/v1/agent/docker-metrics", docker_metrics), 204)
        self.assertEqual(self.signed("/api/v1/agent/docker-metrics", docker_metrics), 409)

        self.stream(container, token, "logs")
        with ThreadPoolExecutor(max_workers=4) as pool:
            list(pool.map(lambda _: self.stream(container, token, "exec"), range(4)))
        rows = self.db.execute("SELECT executed_command, danger_reason FROM log_container_exec_audit "
                               "WHERE container_id=%s", (container,)).fetchall()
        self.assertTrue(all(command == "[REDACTED]" for command, _ in rows))
        self.assertGreaterEqual(len(rows), 8)
        self.assertIn("CHMOD_777", {reason for _, reason in rows})

    def stream(self, container, token, channel):
        ws = websocket.create_connection(f"ws://127.0.0.1:8080/ws/v1/containers/{container}/{channel}",
                                         header=[f"Authorization: Bearer {token}"], timeout=8)
        try:
            marker = "omnisight-qa-container"
            if channel == "exec":
                ws.send_binary(b'{"cols":100,"rows":30}')
                marker = secrets.token_hex(8)
                ws.send(f"chmod 0777 /tmp/{marker}-absent\n")
                ws.send(f"printf '%s%s\\n' '{marker[:8]}' '{marker[8:]}'\n")
            received = ""
            for _ in range(40):
                chunk = ws.recv()
                received += chunk.decode(errors="replace") if isinstance(chunk, bytes) else chunk
                if channel == "exec" and marker in received.splitlines() or channel == "logs" and marker in received:
                    break
            self.assertIn(marker, received if channel == "logs" else received.splitlines())
        finally:
            ws.close()

    def signed(self, route, payload):
        raw = json.dumps(payload).encode()
        signature = hmac.new(self.agent_secret.encode(), raw, hashlib.sha256).hexdigest()
        return request(route, payload=payload, headers={"X-Agent-ID": "qa-agent", "X-Agent-Signature": signature})[0]

    def make_dangling_image(self, company):
        content = secrets.token_bytes(4096)
        archive = io.BytesIO()
        with tarfile.open(fileobj=archive, mode="w") as tar:
            info = tarfile.TarInfo("omnisight-qa")
            info.size = len(content)
            tar.addfile(info, io.BytesIO(content))
        image = subprocess.check_output(["docker", "image", "import", "--change",
                                        f"LABEL omnisight.ct01.company={company}", "-"],
                                       input=archive.getvalue()).decode().strip()
        self.addCleanup(subprocess.run, ["docker", "image", "rm", image], capture_output=True)
        return image

    def remove_fixtures(self, server, other_company):
        self.db.execute("DELETE FROM log_agent_telemetry WHERE server_id=%s", (server,))
        self.db.execute("DELETE FROM dat_server WHERE server_id=%s", (server,))
        self.db.execute("DELETE FROM dat_company WHERE company_id=%s", (other_company,))

    def remove_stack(self, prefix):
        subprocess.run(["docker", "container", "rm", "-f", prefix + "_worker"], capture_output=True)
        subprocess.run(["docker", "network", "rm", prefix], capture_output=True)


if __name__ == "__main__":
    unittest.main()
