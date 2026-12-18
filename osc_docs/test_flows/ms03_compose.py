"""Test Flight MS02–MS03 memakai image lokal bertag ms03a, tanpa port host atau tujuan eksternal."""

import base64
import hmac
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
        "site": service("site", {"OSC_REST_BASE_URL": "http://rest:8080"}),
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
        print("PASS identitas sampel unik dan telemetri terbaru terjaga", flush=True)
    finally:
        compose("down", "--volumes", "--timeout", "3")


if __name__ == "__main__":
    os.umask(0o077)
    with tempfile.TemporaryDirectory(dir="osc_docs/secrets", prefix="ms03-") as directory:
        flight(Path(directory).resolve())
