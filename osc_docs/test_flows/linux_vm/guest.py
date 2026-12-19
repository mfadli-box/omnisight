"""Dijalankan hanya di guest uji sekali pakai yang dibuat oleh run.sh."""
import hashlib
import hmac
import json
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import secrets
import ssl
import subprocess
import time

from native_agent_linux import BINARY, CONFIG, QUEUE, UNIT, run, wait_for_queue

BOOT = Path("/proc/sys/kernel/random/boot_id").read_text().strip()
PREVIOUS = Path("/root/before.json")
KEY = CONFIG / "hmac_key"
CERT = CONFIG / "server.crt"
TLS_KEY = Path("/root/osc_docs/secrets/server.key")
PORT = 18443


def prepare():
    CONFIG.mkdir()
    KEY.write_text(secrets.token_hex(32))
    KEY.chmod(0o600)
    run("openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
        "-nodes", "-days", "1", "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1",
        "-keyout", TLS_KEY, "-out", CERT)
    (CONFIG / "agent.env").write_text(
        f"AGENT_ID=boot-qa\nAGENT_INTERVAL_SECONDS=2\nSSL_CERT_FILE={CERT}\n"
        f"BACKEND_TELEMETRY_URL=https://127.0.0.1:{PORT}/ingest\n"
        f"BACKEND_TELEMETRY_BACKUP_URL=https://127.0.0.1:{PORT + 1}/ingest\n")
    run("/root/osc-agent", "--install")
    run(BINARY, "--start")
    if run("systemctl", "is-enabled", UNIT) != "enabled":
        raise RuntimeError("Startup otomatis belum aktif")
    record = wait_for_queue(1)[0]
    PREVIOUS.write_text(json.dumps({"boot": BOOT, "digest": hashlib.sha256(record.encode()).hexdigest()}))
    print("PASS sebelum reboot, unit aktif dan antrean tersedia", flush=True)


def after_boot():
    previous = json.loads(PREVIOUS.read_text())
    if BOOT == previous["boot"] or run("systemctl", "is-active", UNIT) != "active":
        raise RuntimeError("Boot tidak berubah atau layanan tidak aktif")
    records = wait_for_queue(1)
    if hashlib.sha256(records[0].encode()).hexdigest() != previous["digest"]:
        raise RuntimeError("Rekaman sebelum reboot hilang")
    print("PASS boot ID berubah, startup otomatis, rekaman lama tetap utuh", flush=True)
    deliveries = {}
    nonces = set()
    key = KEY.read_bytes()

    class Receiver(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            data = json.loads(body)
            nonce = self.headers["X-Agent-Nonce"]
            signed = "\n".join(["v1", "boot-qa", "POST", self.path, self.headers["X-Agent-Timestamp"],
                                nonce, hashlib.sha256(body).hexdigest()])
            expected = "HMAC-SHA256 " + hmac.new(key, signed.encode(), hashlib.sha256).hexdigest()
            if (not hmac.compare_digest(expected, self.headers["Authorization"])
                    or data["sample_id"] in deliveries or nonce in nonces):
                self.server.failed = True
                self.send_error(403)
                return
            deliveries[data["sample_id"]] = data.get("buffered", False)
            nonces.add(nonce)
            self.send_response(204)
            self.end_headers()

    with HTTPServer(("127.0.0.1", PORT), Receiver) as server:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(CERT, TLS_KEY)
        server.socket = ctx.wrap_socket(server.socket, server_side=True)
        server.timeout = 0.5
        server.failed = False
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline:
            server.handle_request()
            if server.failed:
                raise RuntimeError("HMAC salah atau pengiriman ganda")
            if (not QUEUE.exists() and sum(deliveries.values()) >= len(records)
                    and len(deliveries) - sum(deliveries.values()) >= 2):
                break
        else:
            raise RuntimeError("Pengiriman ulang belum lengkap")
    if next(iter(deliveries.values())):
        raise RuntimeError("Sampel langsung harus dikirim dahulu")
    run(BINARY, "healthcheck")
    print("PASS HTTPS/HMAC, sampel langsung dahulu, antrean habis, healthcheck", flush=True)


if __name__ == "__main__":
    if "nax.test_vm=1" not in Path("/proc/cmdline").read_text().split() or run("systemd-detect-virt", "--vm") not in ("kvm", "qemu"):
        raise RuntimeError("Hanya untuk VM uji")
    run("ip", "link", "set", "lo", "up")
    if PREVIOUS.exists():
        after_boot()
        print("PASS A3 REBOOT", flush=True)
        subprocess.run(["systemctl", "--no-block", "start", "poweroff.target"], check=True)
    else:
        prepare()
        subprocess.run(["systemctl", "--no-block", "start", "reboot.target"], check=True)
