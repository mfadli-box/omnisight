"""Test Flight MS02–MS03 memakai image lokal bertag ms03a, tanpa port host atau tujuan eksternal."""

import base64
import hmac
import hashlib
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import time
import uuid


def flight(folder):
    company, version, monitor, slug = [uuid.uuid4() for _ in range(4)]
    master = secrets.token_bytes(32)
    data = b"omnisight.telemetry.agent.v1\0" + company.bytes + version.bytes + b"agent-qa"
    keys = {
        "pg": secrets.token_hex(24), "db_password": secrets.token_hex(24),
        "jwt_secret": base64.b64encode(secrets.token_bytes(32)).decode(),
        "mfa_key": base64.b64encode(secrets.token_bytes(32)).decode(),
        "telemetry_master_key": base64.b64encode(master).decode(),
        "hmac_key": hmac.digest(master, data, "sha256").hex(),
    }
    for name, value in keys.items():
        (folder / name).write_text(value)
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
                    "-subj", "/CN=rest", "-addext", "subjectAltName=DNS:rest", "-keyout", "key",
                    "-out", "cert"], cwd=folder, stderr=subprocess.DEVNULL, check=True)
    # Hanya direktori induk sementara (0700) yang dapat diakses pengguna penguji.
    for file in folder.iterdir():
        file.chmod(0o444)

    def service(name, env, files=()):
        image = os.environ.get("NAX_TEST_IMAGE_" + name.upper(), "omnisight-" + name + ":ms03a")
        return {"image": image, "pull_policy": "never", "environment": env,
                "volumes": [f"{folder / f}:/run/secrets/{f}:ro" for f in files]}

    target = "http://target:8181/health"
    services = {
        "db": {**service("base", {"POSTGRES_PASSWORD_FILE": "/run/secrets/pg", "POSTGRES_DB": "omnisight"},
                         ["pg", "db_password"]), "command": ["postgres"],
               "tmpfs": ["/var/lib/postgresql:uid=70,gid=70,mode=0700"]},
        "rest": service("rest", {"REST_BIND": "0.0.0.0:8080", "DB_HOST": "db",
                                "TELEMETRY_BIND": "0.0.0.0:8443",
                                "TELEMETRY_TLS_CERT_FILE": "/run/secrets/cert",
                                "TELEMETRY_TLS_KEY_FILE": "/run/secrets/key"},
                        ["db_password", "jwt_secret", "mfa_key", "telemetry_master_key", "cert", "key"]),
        "site": service("site", {"OSC_REST_BASE_URL": "http://rest:8080"}, ["cert"]),
        "target": {**service("site", {}), "command": ["node", "-e", """
            require('http').createServer((req,res)=>{
              res.statusCode = require('fs').existsSync('/tmp/down') ? 503 : 200;
              res.end();
            }).listen(8181,'0.0.0.0')
        """]},
        "agent": {**service("auto", {"AGENT_ID": "agent-qa", "AGENT_INTERVAL_SECONDS": "2",
                                    "AGENT_BUFFER_DIR": "/var/lib/osc-agent", "SSL_CERT_FILE": "/run/secrets/cert",
                                    "BACKEND_TELEMETRY_URL": "https://rest:8443/api/v1/telemetry/ingest",
                                    "AGENT_PROBE_ALLOWLIST": json.dumps([{"type": "http", "target_url": target}])},
                            ["cert", "hmac_key"]), "cap_drop": ["ALL"], "read_only": True,
                  "security_opt": ["no-new-privileges:true"], "tmpfs": ["/tmp"]},
    }
    services["agent"]["volumes"].append("agent_buffer:/var/lib/osc-agent")
    config = folder / "compose.json"
    config.write_text(json.dumps({"services": services, "volumes": {"agent_buffer": {}}, "networks": {"default": {"internal": True}}}))
    command = ["docker", "compose", "-p", "ms03-" + secrets.token_hex(5), "-f", str(config)]

    def compose(*args, check=True):
        result = subprocess.run(command + list(args), capture_output=True, text=True, timeout=90)
        if check and result.returncode:
            raise RuntimeError(result.stderr[-500:])
        return result.stdout.strip()

    def sql(query):
        return compose("exec", "-T", "db", "psql", "-XAtq", "-v", "ON_ERROR_STOP=1",
                       "-U", "postgres", "-d", "omnisight", "-c", query)

    def wait(label, predicate):
        end = time.monotonic() + 45
        while time.monotonic() < end:
            if predicate():
                print("PASS", label, flush=True)
                return
            time.sleep(1)
        raise TimeoutError(label)

    def status(value):
        code = f"""fetch('http://127.0.0.1:3000/api/proxy/monitoring/status-page/{slug}')
          .then(r=>r.json()).then(d=>console.log(JSON.stringify(d))).catch(()=>process.exit(1))"""
        result = compose("exec", "-T", "site", "node", "-e", code, check=False)
        return result and json.loads(result) == {"name": "Kasir QA", "status": value}

    def replay(payload, expected, skew=0):
        raw = json.dumps(payload)
        stamp, nonce = str(int(time.time()) + skew), str(uuid.uuid4())
        digest = hashlib.sha256(raw.encode()).hexdigest()
        canonical = f"agent-qa:{stamp}:{nonce}:{digest}".encode()
        signature = hmac.digest(keys["hmac_key"].encode(), canonical, "sha256").hex()
        headers = {"Content-Type": "application/json", "X-Agent-ID": "agent-qa",
                   "X-Timestamp": stamp, "X-Nonce": nonce, "X-Signature": signature}
        code = """const https = require('node:https');
        const req = https.request('https://rest:8443/api/v1/telemetry/ingest', {
          ca: require('node:fs').readFileSync('/run/secrets/cert'),
          method:'POST', headers: JSON.parse(process.argv[1])
        }, res => { console.log(res.statusCode); res.resume(); });
        req.end(process.argv[2]);"""
        result = compose("exec", "-T", "site", "node", "-e", code, json.dumps(headers), raw)
        assert result == str(expected), (result, expected)

    try:
        compose("up", "-d", "db", "target")
        wait("PostgreSQL", lambda: "accepting connections" in compose(
            "exec", "-T", "db", "pg_isready", "-h", "127.0.0.1", "-d", "omnisight", check=False))
        sql(f"""
          INSERT INTO dat_company(id,code,name) VALUES ('{company}','QA','QA');
          WITH server AS (
            INSERT INTO dat_server(company_id,hostname,ip_address)
            VALUES ('{company}','qa','192.0.2.50') RETURNING server_id
          ) INSERT INTO dat_agent(company_id,agent_id,server_id,credential_version)
            SELECT '{company}','agent-qa',server_id,'{version}' FROM server;
          INSERT INTO dat_monitors(company_id,monitor_id,name,type,target_url,interval_sec,timeout_sec)
            VALUES ('{company}','{monitor}','internal','http','{target}',2,1);
          INSERT INTO dat_monitor_publication(company_id,monitor_id,slug,label)
            VALUES ('{company}','{monitor}','{slug}','Kasir QA');
          INSERT INTO dat_alert_rules(company_id,monitor_id,metric_type,condition,threshold_value,duration_sec,max_sample_gap_sec)
            VALUES ('{company}','{monitor}','is_up','eq',0,0,10);
        """)
        compose("up", "-d", "rest", "site")
        wait("UNKNOWN", lambda: status("UNKNOWN"))
        compose("up", "-d", "agent")
        wait("UP", lambda: status("UP"))
        compose("exec", "-T", "target", "touch", "/tmp/down")
        wait("DOWN + TRIGGERED", lambda: status("DOWN") and sql("SELECT status FROM trx_incidents") == "TRIGGERED")
        compose("exec", "-T", "target", "unlink", "/tmp/down")
        wait("UP + RESOLVED", lambda: status("UP") and sql("SELECT status FROM trx_incidents") == "RESOLVED")
        assert sql("SELECT count(*) FROM log_monitor_checks WHERE status_code=503") != "0"
        compose("stop", "--timeout", "3", "rest")
        snapshot = folder / "encrypted.queue"

        def queued():
            compose("cp", "agent:/var/lib/osc-agent/telemetry-v1.queue", str(snapshot), check=False)
            return snapshot.exists() and len(json.loads(snapshot.read_bytes())) > 0

        wait("antrean terenkripsi saat REST mati", queued)
        compose("stop", "--timeout", "6", "agent")
        compose("up", "-d", "rest")
        wait("REST pulih", lambda: status("UP"))
        compose("up", "-d", "--force-recreate", "agent")
        wait("pengiriman ulang setelah kontainer diganti", lambda: sql(
            "SELECT count(*) FROM trx_agent_telemetry WHERE payload->>'buffered'='true'") != "0")
        assert sql("SELECT count(*)=count(DISTINCT payload->>'sample_id') FROM trx_agent_telemetry") == "t"
        assert sql("SELECT count(*) FROM trx_telemetry_latest WHERE payload->>'buffered'='true'") == "0"
        wait("antrean selesai", lambda: sql(
            "SELECT payload->>'queue_depth' FROM trx_telemetry_latest WHERE agent_id='agent-qa'") == "0")
        assert sql("SELECT count(*) FROM trx_agent_telemetry WHERE (payload->>'queue_depth')::int > 0") != "0"
        sample = json.loads(sql("SELECT payload FROM trx_telemetry_latest WHERE agent_id='agent-qa'"))
        info = sample.pop("agent_info")
        assert info["version"] == "A3.6" and info["mode"] == "container"
        assert info["primary"] == "https://rest:8443"
        assert abs(sample["clock_offset_seconds"]) <= 5
        assert sql("SELECT count(*) FROM log_audit_trail WHERE action_type='AGENT_VERSION_SEEN'") == "1"
        sample.pop("queue_depth")
        sample_id = str(uuid.uuid4())
        now = datetime.now(timezone.utc)
        sample.update(sample_id=sample_id, buffered=True, collected_at=(now - timedelta(hours=24)).isoformat())
        replay(sample, 200)
        replay(sample, 200)
        assert sql(f"SELECT count(*) FROM trx_agent_telemetry WHERE payload->>'sample_id'='{sample_id}'") == "1"
        assert sql("SELECT count(*) FROM trx_telemetry_latest WHERE payload->>'buffered'='true'") == "0"
        sample.update(sample_id=str(uuid.uuid4()), collected_at=(now - timedelta(hours=25)).isoformat())
        replay(sample, 400)
        for skew in (28, -28):
            ids = []
            sent = datetime.now(timezone.utc) + timedelta(seconds=skew)
            for age in (40, 30, 20, 10):
                sid = str(uuid.uuid4())
                ids.append(sid)
                sample.update(sample_id=sid, collected_at=(sent - timedelta(seconds=age)).isoformat())
                replay(sample, 200, skew)
            values = ",".join(f"'{sid}'" for sid in ids)
            assert sql(f"""SELECT count(*)=4 AND max(received_at)<=now()
                AND array_agg(payload->>'sample_id' ORDER BY received_at)=ARRAY[{values}]
                FROM trx_agent_telemetry WHERE payload->>'sample_id' IN ({values})""") == "t"
        replay(sample, 401, 360)
        print("PASS selisih jam +/-28 detik dan penolakan tanda waktu di luar batas", flush=True)
        print("PASS sampel 24 jam, deduplikasi dan penolakan 25 jam", flush=True)
        compose("stop", "--timeout", "6", "agent")
        sample.pop("buffered")
        sample["agent_info"] = info
        info["mode"] = "windows_service"
        for marker, action in [(f"install:{uuid.uuid4()}", "AGENT_INSTALL"),
                               (f"upgrade:{uuid.uuid4()}:A3.5", "AGENT_UPGRADE")]:
            info["deployment"] = marker
            for _ in range(2):
                sample.update(sample_id=str(uuid.uuid4()), collected_at=datetime.now(timezone.utc).isoformat())
                replay(sample, 200)
            assert sql(f"SELECT count(*) FROM log_audit_trail WHERE action_type='{action}'") == "1"
        info["secondary"] = "https://backup.example"
        for route in ("secondary", "secondary", "primary"):
            sample.update(sample_id=str(uuid.uuid4()), collected_at=datetime.now(timezone.utc).isoformat(),
                          active_endpoint=info[route], endpoint_role=route)
            replay(sample, 200)
        assert sql("""SELECT string_agg((old_state->>'role') || '>' || (new_state->>'role'), ',' ORDER BY created_at)
            FROM log_audit_trail WHERE action_type='AGENT_ENDPOINT_CHANGED'
            AND old_state->>'role' IS NOT NULL""") == "primary>secondary,secondary>primary"
        print("PASS riwayat simulasi perpindahan dan pemulihan endpoint", flush=True)
        info["secondary"] = "http://bad.example"
        replay(sample, 400)
        latest = sql("SELECT payload FROM trx_telemetry_latest WHERE agent_id='agent-qa'")
        event = {"agent_id": "agent-qa", "event": "uninstall", "deployment": f"install:{uuid.uuid4()}"}
        replay(event, 400)
        event["deployment"] = marker
        replay(event, 200)
        replay(event, 200)
        assert sql("SELECT count(*) FROM log_audit_trail WHERE action_type='AGENT_UNINSTALL'") == "1"
        assert sql("SELECT status='OFFLINE' AND credential_version IS NOT NULL FROM dat_agent WHERE agent_id='agent-qa'") == "t"
        assert sql("SELECT payload FROM trx_telemetry_latest WHERE agent_id='agent-qa'") == latest
        print("PASS penghapusan, deduplikasi dan penolakan penanda instalasi lain", flush=True)
        actor, role = uuid.uuid4(), uuid.uuid4()
        assert sql(f"""
            INSERT INTO dat_user(id, username, display_name) VALUES ('{actor}', 'qa-ms01', 'QA MS01');
            INSERT INTO dat_role(id, company_id, code, name) VALUES ('{role}', '{company}', 'QA', 'QA');
            INSERT INTO trx_user_company_access(user_id, company_id) VALUES ('{actor}', '{company}');
            INSERT INTO trx_user_company_role(user_id, company_id, role_id)
                VALUES ('{actor}', '{company}', '{role}');
            INSERT INTO trx_role_permission(role_id, sub_module_id, can_view, can_delete)
                SELECT '{role}', sub_module_id, true, true FROM dat_sub_module WHERE sub_code='MS01';
            SELECT public.change_agent_identity('{actor}', '{company}', 'agent-qa', NULL, NULL, 'revoke');
        """) == "t"
        info.pop("secondary")
        sample.update(sample_id=str(uuid.uuid4()), collected_at=datetime.now(timezone.utc).isoformat())
        replay(sample, 401)
        replay(event, 401)
        assert sql("SELECT count(*) FROM log_audit_trail WHERE action_type='AGENT_REVOKE' AND resource_id='agent-qa'") == "1"
        assert sql("SELECT status='OFFLINE' AND credential_version IS NULL FROM dat_agent WHERE agent_id='agent-qa'") == "t"
        assert sql("SELECT payload FROM trx_telemetry_latest WHERE agent_id='agent-qa'") == latest
        print("PASS pencabutan kredensial QA dan penolakan HTTP 401 untuk metrik serta uninstall", flush=True)
        print("PASS versi, selisih jam, instalasi, upgrade dan penolakan endpoint HTTP", flush=True)
        print("PASS identitas sampel unik dan telemetri terbaru terjaga", flush=True)
    finally:
        compose("down", "--volumes", "--timeout", "3")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir="osc_docs/secrets", prefix="ms03-") as directory:
        flight(Path(directory).resolve())
