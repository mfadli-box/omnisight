"""Uji migrasi dan integrasi Agent Tahap 3 dengan PostgreSQL Docker sementara."""
import hashlib
import hmac
import json
import os
import secrets
import subprocess
import sys
import tempfile
import time
import unittest
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import urlsplit

import psycopg

from cm01_support import CM01Case
from phase1_docker import ROOT, qa_database
from phase1_support import request


class Phase3Integration(CM01Case):
    def test_log_rotation_with_restricted_role(self):
        for _ in range(60):
            row = self.db.execute("""SELECT status,stderr_output FROM trx_job_execution
                WHERE job_name='cm03_log_rotation' ORDER BY started_at DESC LIMIT 1""").fetchone()
            if row:
                self.assertEqual(row, ("SUCCESS", None))
                return
            time.sleep(0.1)
        self.fail("CM03 tidak mencatat hasil rotasi.")


    def test_agent_enrollment(self):
        server, = self.db.execute("""INSERT INTO dat_server(company_id,area_id,server_hostname,ip_address)
            VALUES (%s,%s,'qa-enrollment','192.0.2.44') RETURNING server_id""",
                                  (self.company, self.area)).fetchone()
        self.addCleanup(self.db.execute, "DELETE FROM dat_server WHERE server_id=%s", (server,))
        bootstrap = secrets.token_hex(32)
        token_hash = hashlib.sha256(bootstrap.encode()).hexdigest()
        self.db.execute("""INSERT INTO dat_agent_enrollment(token_hash,server_id,expires_at)
            VALUES (%s,%s,now()+interval '15 min')""", (token_hash, server))
        route = "/api/v1/agent/register"
        payload = {"fingerprint": secrets.token_hex(32)}
        self.assertEqual(request(route, payload=payload)[0], 401)
        status, first = request(route, token=bootstrap, payload=payload)
        self.assertEqual(status, 200)
        self.assertEqual(request(route, token=bootstrap, payload=payload), (200, first))
        self.assertEqual(request(route, token=bootstrap, payload={"fingerprint": secrets.token_hex(32)})[0], 403)
        encrypted, = self.db.execute("SELECT hmac_secret_enc FROM dat_agent_config WHERE server_id=%s",
                                    (server,)).fetchone()
        self.assertTrue(encrypted.startswith("v1:"))
        self.assertNotEqual(encrypted, first["agent_token"])
        status, context = request("/api/v1/agent/tenant-context", token=first["agent_token"],
                                  headers={"X-Agent-ID": first["agent_id"]})
        self.assertEqual(status, 200)
        self.assertEqual(context["company_id"], str(self.company))
        self.db.execute("UPDATE dat_agent_enrollment SET expires_at=now() WHERE server_id=%s", (server,))
        self.assertEqual(request(route, token=bootstrap, payload=payload)[0], 401)

    def test_permission_matrix_role_boundaries(self):
        self.db.execute("""INSERT INTO dat_permission(role_id,menu_id,can_read,can_update)
            SELECT %s,menu_id,true,true FROM dat_menu WHERE sub_module_code='CM02'""", (self.role,))
        route = "/baas/v1/tenant/permission-matrix"
        token = self.login()[1]["data"]["access_token"]
        status, matrix = request(route, token=token)
        self.assertEqual(status, 200)
        self.assertEqual([(role["id"], role["editable"]) for role in matrix], [(str(self.role), False)])
        payload = {name: name == "can_read" for name in
                   ("can_create", "can_read", "can_update", "can_delete", "can_execute")}
        item = route + "/" + str(self.role) + "/AG02"
        self.assertEqual(request(item, token=token, method="PUT", payload=payload)[0], 403)

        admin, = self.db.execute("SELECT role_id FROM dat_role WHERE role_code='SUPERADMIN'").fetchone()
        self.db.execute("UPDATE dat_user SET is_superadmin=true WHERE user_id=%s", (self.user,))
        self.db.execute("UPDATE trx_user_company SET role_id=%s WHERE user_id=%s AND company_id=%s",
                        (admin, self.user, self.company))
        token = self.login()[1]["data"]["access_token"]
        status, matrix = request(route, token=token)
        self.assertEqual(status, 200)
        self.assertTrue(next(role for role in matrix if role["id"] == str(self.role))["editable"])
        self.assertEqual(request(item, token=token, method="PUT", payload=payload)[0], 204)
        self.assertEqual(request(route + "/" + str(admin) + "/AG02", token=token, method="PUT", payload=payload)[0], 403)
        self.db.execute("UPDATE dat_user SET is_superadmin=false WHERE user_id=%s", (self.user,))
        self.db.execute("UPDATE trx_user_company SET role_id=%s WHERE user_id=%s AND company_id=%s",
                        (self.role, self.user, self.company))

    def signed_report(self, route, payload):
        payload.update(agent_id="qa-agent", timestamp=datetime.now(timezone.utc).isoformat())
        signature = hmac.new(self.agent_secret.encode(), json.dumps(payload).encode(), hashlib.sha256).hexdigest()
        return request("/api/v1/agent/" + route, payload=payload,
                       headers={"X-Agent-ID": "qa-agent", "X-Agent-Signature": signature})[0]

    def check_sensor_and_work_log(self, server):
        self.assertEqual(self.signed_report("dcim-overheat", {
            "type": "CPU_OVERHEAT", "threshold_c": 85, "temperature_c": 91}), 204)
        self.assertEqual(self.signed_report("dcim-sensors", {
            "cpu_temperature_c": 91, "fan_rpm": 4400, "power_watts": 210}), 204)
        self.assertEqual(self.db.execute("""SELECT cpu_temperature_c,fan_rpm,power_watts,overheat_temperature_c
            FROM trx_dcim_sensor WHERE server_id=%s""", (server,)).fetchone(), (91, 4400, 210, 91))

        profile, = self.db.execute("""INSERT INTO dat_ai_agent_profile(agent_code,agent_name,role_description)
            VALUES ('qa-phase3','QA','QA') RETURNING agent_id""").fetchone()
        self.db.execute("INSERT INTO dat_worklog_agent(server_id,agent_id) VALUES (%s,%s)", (server, profile))
        directory = Path(os.environ["AG02_NOTE_DIR"]) / str(self.company)
        directory.mkdir()
        filename = "20261205-999.md"
        path = directory / filename
        for title in ("Laporan pertama", "Laporan diperbarui"):
            doc = json.dumps({"micro_prompt_code": "MP-AG02-QA", "task_title": title}) + "\n# Laporan QA\n"
            path.write_text(doc, encoding="utf8")
            encoded = doc.encode()
            payload = {"agent_id": "qa-agent", "filename": filename, "doc_path": "osc_note/" + filename,
                       "checksum_sha256": hashlib.sha256(encoded).hexdigest(), "size_bytes": len(encoded)}
            for _ in range(2):
                self.assertEqual(request("/api/v1/agent/work-log", token=self.agent_secret, payload=payload,
                                         headers={"X-Agent-ID": "qa-agent"})[0], 204)
            self.assertEqual(self.db.execute("""SELECT l.task_title,q.sync_status FROM trx_ai_work_log l
                JOIN trx_directus_sync_queue q USING(log_id) WHERE l.source_server_id=%s""", (server,)).fetchall(),
                             [(title, "PENDING")])
        self.db.execute("DELETE FROM dat_ai_agent_profile WHERE agent_id=%s", (profile,))

    def test_store_health_and_ipam(self):
        self.db.execute("INSERT INTO trx_user_area(user_id,company_id,area_id) VALUES (%s,%s,%s)",
                        (self.user, self.company, self.area))
        server, = self.db.execute("""INSERT INTO dat_server(company_id,area_id,server_hostname,ip_address,agent_node_id)
            VALUES (%s,%s,'qa-node','192.0.2.1','qa-agent') RETURNING server_id""",
                                  (self.company, self.area)).fetchone()
        store, = self.db.execute("""INSERT INTO dat_store(company_id,area_id,store_code,store_name)
            VALUES (%s,%s,'QA','QA') RETURNING store_id""", (self.company, self.area)).fetchone()
        pos, = self.db.execute("""INSERT INTO dat_store_pos(store_id,pos_slot,pc_model,ram_capacity,printer_model)
            VALUES (%s,'QA','PC','8 GB','QA') RETURNING id""", (store,)).fetchone()
        self.db.execute("""INSERT INTO dat_store_health_target(target_id,server_id,store_id,equipment_id,kind,reporter_id)
            VALUES ('qa-printer',%s,%s,%s,'PRINTER',%s)""", (server, store, pos, self.user))
        check = {"target_id": "qa-printer", "store_id": str(store), "equipment_id": str(pos), "kind": "PRINTER",
                 "latency_ms": 10, "status": "OFFLINE", "checked_at": datetime.now(timezone.utc).isoformat()}
        self.assertEqual(self.signed_report("store-health", {"results": [check]}), 204)
        self.assertEqual(self.signed_report("store-health", {"results": [check]}), 204)
        self.assertEqual(self.signed_report("store-health", {"results": [{**check, "target_id": "other"}]}), 403)
        self.assertEqual(self.db.execute(
            "SELECT count(*) FROM trx_ticket_issue WHERE store_id=%s AND status='OPEN'", (store,)).fetchone(), (1,))
        self.assertEqual(self.db.execute("SELECT status FROM trx_store_equipment_health WHERE target_id='qa-printer'").fetchone(),
                         ("OFFLINE",))
        self.db.execute("DELETE FROM trx_ticket_issue WHERE store_id=%s", (store,))
        self.assertEqual(self.signed_report("store-health", {"results": [
            {**check, "status": "ONLINE", "checked_at": datetime.now(timezone.utc).isoformat()}]}), 204)

        subnet, = self.db.execute("""INSERT INTO dat_ip_subnet(company_id,area_id,subnet_name,cidr_prefix,gateway_ip)
            VALUES (%s,%s,'QA','192.0.2.0/24','192.0.2.1') RETURNING subnet_id""",
                                  (self.company, self.area)).fetchone()
        self.db.execute("""INSERT INTO trx_ip_allocation(subnet_id,ip_address,mac_address)
            VALUES (%s,'192.0.2.10','02:00:00:00:00:01')""", (subnet,))
        observations = [{"subnet_id": str(subnet), "ip_address": ip, "mac_address": "02:00:00:00:00:10",
                         "reason": "UNKNOWN_IP"} for ip in ("192.0.2.10", "192.0.2.11", "198.51.100.3")]
        self.assertEqual(self.signed_report("ipam-observations", {"observations": observations}), 204)
        self.assertEqual(self.db.execute("""SELECT host(ip_address),event_type FROM log_ipam_audit
            WHERE source_server_id=%s ORDER BY ip_address""", (server,)).fetchall(),
                         [("192.0.2.10", "MAC_MISMATCH"), ("192.0.2.11", "UNKNOWN_IP")])
        self.db.execute("DELETE FROM trx_ip_allocation WHERE subnet_id=%s", (subnet,))
        self.db.execute("DELETE FROM dat_ip_subnet WHERE subnet_id=%s", (subnet,))
        self.check_sensor_and_work_log(server)
        self.db.execute("DELETE FROM dat_server WHERE server_id=%s", (server,))
        self.db.execute("DELETE FROM dat_store WHERE store_id=%s", (store,))


def main():
    with qa_database() as env:
        dsn = env["CM01_TEST_DATABASE_URL"]
        migrations = [ROOT / "osc_rest/src/infrastructure" / (name + ".sql") for name in ("cm03", "am02", "am03", "np02")]
        migrations.append(ROOT / "osc_base/init/P3-FIX.sql")
        with psycopg.connect(dsn, autocommit=True) as db:
            for migration in migrations:
                db.execute(migration.read_text())
            db.execute((ROOT / "osc_base/init/04_seed.sql").read_text())
            db.execute("""INSERT INTO trx_user_area(user_id,company_id,area_id)
                SELECT user_id,home_company_id,home_area_id FROM dat_employee ON CONFLICT DO NOTHING""")
            db.execute("""INSERT INTO dat_permission(role_id,menu_id,can_create,can_read,can_update,can_delete,can_execute)
                SELECT r.role_id,m.menu_id,true,true,true,true,true FROM dat_role r CROSS JOIN dat_menu m
                WHERE r.role_code='SUPERADMIN' ON CONFLICT DO NOTHING""")
        password = secrets.token_urlsafe(32)
        with (ROOT / "osc_base/script/cm03_ipam_rotation_role.sql").open() as script:
            subprocess.run(["docker", "exec", "-i", "-e", "ROTATION_PASSWORD",
                            env["CM01_TEST_DATABASE_CONTAINER"], "psql", "-X", "-q", "-U", "postgres",
                            "-v", "ON_ERROR_STOP=1"], env=dict(env, ROTATION_PASSWORD=password),
                           stdin=script, check=True)
        address = urlsplit(dsn).netloc.rsplit("@", 1)[1]
        env["CM03_ROTATION_DATABASE_URL"] = f"postgresql://omnisight_rotation:{password}@{address}/postgres"
        tests = ("am01_inventory", "am02_racks", "am03_equipment", "np02_ipam")
        for module in ("AM01", "AM02", "AM03", "NP02"):
            env[module + "_TEST_DATABASE_URL"] = env["CM01_TEST_API_DATABASE_URL"]
        api = ["cargo", "test", "--locked", "--manifest-path", "osc_rest/Cargo.toml"]
        for test in tests:
            api.extend(["--test", test])
        result = subprocess.run(api + ["--", "--ignored"], cwd=ROOT, env=env)
        with tempfile.TemporaryDirectory() as notes:
            os.environ.update(env, AG02_NOTE_DIR=notes)
            reports = unittest.TextTestRunner(verbosity=2).run(
                unittest.defaultTestLoader.loadTestsFromTestCase(Phase3Integration))
        return int(result.returncode != 0 or not reports.wasSuccessful())


if __name__ == "__main__":
    sys.exit(main())
