"""A3.7 di VM Ubuntu sekali pakai, tanpa antarmuka jaringan eksternal."""
import hashlib
import hmac
import json
import secrets
import ssl
import subprocess
import threading
import time
import zipfile
from contextlib import ExitStack
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

from native_agent_linux import BINARY, CONFIG, QUEUE, UNIT, run, wait_for_queue

BOOT = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
PREVIOUS = Path("/root/before.json")
SECRET = Path("/root/osc_docs/secrets")
SOURCE = SECRET / "hmac_key"
CERT = Path("/etc/ssl/certs/ca-certificates.crt")
KEY = SECRET / "server.key"
PORT = 18443
INGEST = "/api/v1/telemetry/ingest"
SETUP = "/root/new/setup-agent.sh"


def extract(name, digest):
    archive = Path(f"/root/{name}.zip")
    assert hashlib.sha256(archive.read_bytes()).hexdigest() == digest
    dest = Path("/root") / name
    with zipfile.ZipFile(archive) as package:
        assert sorted(package.namelist()) == ["README.md", "SHA256SUMS.txt", "osc-agent", "setup-agent.sh"]
        package.extractall(dest)
        for line in package.read("SHA256SUMS.txt").decode().splitlines():
            checksum, filename = line.split()
            assert hashlib.sha256((dest / filename).read_bytes()).hexdigest() == checksum
    (dest / "osc-agent").chmod(0o755)


def prepare():
    extract("old", "22eb38b44a88da1f0191232ee51ba4f0bb7e242ca2552e065f14b1a09ca09b6c")
    extract("new", "9cc3f497d767f3d556e03554569c47386b27114667d58a11132a3f5ab6db9e95")
    SOURCE.write_text(secrets.token_hex(32))
    SOURCE.chmod(0o600)
    CERT.parent.mkdir(parents=True, exist_ok=True)
    run("openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
        "-nodes", "-days", "1", "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1",
        "-keyout", KEY, "-out", CERT)
    run("bash", "/root/old/setup-agent.sh", "install", "boot-qa", SOURCE,
        f"https://127.0.0.1:{PORT}{INGEST}", f"https://127.0.0.1:{PORT+1}{INGEST}")
    assert run(BINARY, "--version") == "A3.5"
    print("PASS instalasi dan start A3.5")
    record = wait_for_queue(1)[0]
    print("PASS antrean A3.5 tersedia")
    run("bash", SETUP, "upgrade")
    assert run(BINARY, "--version") == "A3.6"
    print("PASS biner A3.6")
    assert run("systemctl", "is-enabled", UNIT) == "enabled"
    assert SOURCE.read_bytes() == (CONFIG / "hmac_key").read_bytes()
    assert wait_for_queue(2)[0] == record
    assert subprocess.run([BINARY, "healthcheck"]).returncode != 0
    PREVIOUS.write_text(json.dumps({"boot": BOOT, "digest": hashlib.sha256(record.encode()).hexdigest()}))
    print("PASS instalasi A3.5, upgrade A3.6 offline, kunci dan antrean bertahan")


def after_boot():
    previous = json.loads(PREVIOUS.read_text())
    assert BOOT != previous["boot"] and run("systemctl", "is-active", UNIT) == "active"
    records = wait_for_queue(2)
    assert hashlib.sha256(records[0].encode()).hexdigest() == previous["digest"]
    print("PASS reboot Ubuntu, unit otomatis aktif dan antrean lama utuh")
    key = SOURCE.read_bytes()
    deployment = next(s.split("=", 1)[1] for s in (CONFIG / "agent.env").read_text().splitlines()
                      if s.startswith("AGENT_DEPLOYMENT="))
    assert deployment.startswith("upgrade:") and deployment.endswith(":A3.5")
    received, nonces, failures, events = {}, set(), [], []
    primary_up = threading.Event()

    class Receiver(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_HEAD(self):
            self.send_error(405)

        def do_POST(self):
            try:
                body = self.rfile.read(int(self.headers["Content-Length"]))
                data = json.loads(body)
                nonce = self.headers["X-Agent-Nonce"]
                canonical = "\n".join(("v1", "boot-qa", "POST", INGEST, self.headers["X-Agent-Timestamp"],
                                       nonce, hashlib.sha256(body).hexdigest()))
                expected = "HMAC-SHA256 " + hmac.digest(key, canonical.encode(), "sha256").hex()
                assert self.path == INGEST and data["agent_id"] == "boot-qa"
                assert nonce and nonce not in nonces and hmac.compare_digest(expected, self.headers["Authorization"])
                nonces.add(nonce)
                primary = self.server.server_port == PORT
                if primary and not primary_up.is_set():
                    self.send_error(503)
                    return
                if data.get("event") == "uninstall":
                    assert data["deployment"] == deployment and primary
                    events.append("uninstall")
                else:
                    assert data["sample_id"] not in received
                    assert data["endpoint_role"] == ("primary" if primary else "secondary")
                    if not data.get("buffered"):
                        info = data["agent_info"]
                        assert info["version"] == "A3.6" and info["mode"] == "systemd"
                        assert info["deployment"] == deployment
                    received[data["sample_id"]] = data
                self.send_response(204)
                self.end_headers()
            except Exception as exc:
                failures.append(type(exc).__name__)
                self.send_error(403)

    def wait(predicate):
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            assert not failures, failures
            if predicate(list(received.values())):
                return
            time.sleep(.25)
        raise RuntimeError("Batas waktu pengiriman terlampaui")

    with ExitStack() as stack:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(CERT, KEY)
        for port in (PORT, PORT+1):
            server = stack.enter_context(HTTPServer(("127.0.0.1", port), Receiver))
            server.socket = ctx.wrap_socket(server.socket, server_side=True)
            threading.Thread(target=server.serve_forever, daemon=True).start()
            stack.callback(server.shutdown)
        wait(lambda rows: rows and not QUEUE.exists() and sum(bool(x.get("buffered")) for x in rows) >= len(records))
        first = next(iter(received.values()))
        assert not first.get("buffered") and first["endpoint_role"] == "secondary"
        assert first["queue_depth"] == sum(bool(x.get("buffered")) for x in received.values())
        print("PASS utama 503, cadangan menerima sampel langsung lalu antrean tanpa duplikasi")
        primary_up.set()
        wait(lambda rows: any(x["endpoint_role"] == "primary" and x.get("queue_depth") == 0 for x in rows))
        assert "A3.6" in run("bash", SETUP, "status")
        assert run("bash", SETUP, "diagnose").count("HEAD HTTP 405") == 2
        print("PASS kembali ke utama, antrean nol, status dan diagnostik TLS dua jalur")
        run("bash", SETUP, "uninstall")
        assert events == ["uninstall"] and not failures
        assert not BINARY.exists() and not CONFIG.exists() and SOURCE.exists()
        assert run("systemctl", "show", UNIT, "-p", "LoadState", "--value") == "not-found"
        print("PASS uninstall bertanda tangan, unit dan kunci lokal dibersihkan")


if __name__ == "__main__":
    if not __debug__ or "nax.test_vm=1" not in Path("/proc/cmdline").read_text().split() or run(
            "systemd-detect-virt", "--vm") not in ("kvm", "qemu"):
        raise RuntimeError("Khusus guest uji sekali pakai")
    run("ip", "link", "set", "lo", "up")
    if PREVIOUS.exists():
        after_boot()
        print("PASS A3.7 LINUX", flush=True)
        run("systemctl", "--no-block", "start", "poweroff.target")
    else:
        prepare()
        run("systemctl", "--no-block", "start", "reboot.target")
