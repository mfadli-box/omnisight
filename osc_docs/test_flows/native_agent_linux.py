"""Uji systemd pada host uji kosong. Jalankan sebagai root dengan argumen biner Linux."""

import hashlib
import hmac
import json
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import secrets
import ssl
import subprocess
import sys
import tempfile
import threading
import time

UNIT = "osc-agent.service"
BINARY = Path("/usr/local/bin/osc-agent")
CONFIG = Path("/etc/omnisight")
STATE = Path("/var/lib/osc-agent")
PRIVATE = Path("/var/lib/private/osc-agent")
QUEUE = STATE / "telemetry-v1.queue"


def run(*args):
    return subprocess.check_output(args, text=True, timeout=45).strip()


def wait_for_queue(minimum):
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        if QUEUE.exists():
            records = json.loads(QUEUE.read_bytes())
            if QUEUE.stat().st_mode & 0o077 or not isinstance(records, list):
                raise RuntimeError("Antrean tidak privat atau format salah")
            if len(records) >= minimum:
                return records
        time.sleep(.2)
    raise RuntimeError("Antrean tidak bertambah")


def main(source):
    if (run("systemctl", "show", UNIT, "-p", "LoadState", "--value") != "not-found"
            or any(p.exists() or p.is_symlink() for p in (BINARY, CONFIG, STATE, PRIVATE))):
        raise RuntimeError("Gunakan host kosong tanpa instalasi OmniSight native")
    key = secrets.token_hex(32).encode()
    received = threading.Event()
    reject = threading.Event()
    outage = threading.Event()
    fallback = threading.Event()
    replayed = threading.Event()
    both_down = threading.Event()
    unavailable = set()
    accepted_ids = set()
    nonces = set()
    duplicate = threading.Event()
    lock = threading.Lock()

    class Receiver(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = self.rfile.read(int(self.headers["Content-Length"]))
            signed = ":".join(["a2-test", self.headers["X-Timestamp"],
                               self.headers["X-Nonce"], hashlib.sha256(body).hexdigest()])
            expected = hmac.new(key, signed.encode(), hashlib.sha256).hexdigest()
            valid = (self.headers["X-Agent-ID"] == "a2-test"
                     and hmac.compare_digest(expected, self.headers["X-Signature"]))
            nonce = self.headers["X-Agent-Nonce"]
            canonical = "\n".join(("v1", "a2-test", "POST", self.path, self.headers["X-Agent-Timestamp"],
                                    nonce, hashlib.sha256(body).hexdigest()))
            auth = "HMAC-SHA256 " + hmac.new(key, canonical.encode(), hashlib.sha256).hexdigest()
            valid = valid and hmac.compare_digest(auth, self.headers["Authorization"])
            with lock:
                if nonce in nonces:
                    duplicate.set()
                nonces.add(nonce)
            data = json.loads(body)
            sample = data["sample_id"]
            backup = self.server is secondary
            valid = valid and data.get("endpoint_role") == ("secondary" if backup else "primary")
            valid = valid and data.get("active_endpoint") == f"https://127.0.0.1:{self.server.server_port}"
            if valid and (both_down.is_set() or (outage.is_set() and not backup)):
                if backup:
                    with lock:
                        unavailable.add(sample)
                self.send_response(503)
                self.end_headers()
                return
            accepted = valid and not reject.is_set()
            self.send_response(204 if accepted else 403)
            self.end_headers()
            if accepted:
                with lock:
                    if sample in accepted_ids:
                        duplicate.set()
                    accepted_ids.add(sample)
                if data.get("buffered"):
                    replayed.set()
                elif backup:
                    fallback.set()
                else:
                    received.set()

    def delivery():
        received.clear()
        if not received.wait(20):
            raise RuntimeError("Tidak ada sampel dengan HMAC valid")
        for _ in range(30):
            if Path("/run/osc-agent/health").exists():
                run(BINARY, "healthcheck")
                return
            time.sleep(.1)
        raise RuntimeError("Penanda kesehatan hilang")

    def pid():
        return int(run("systemctl", "show", UNIT, "-p", "MainPID", "--value"))

    with tempfile.TemporaryDirectory(dir="osc_docs/secrets") as tmp, HTTPServer(("127.0.0.1", 0), Receiver) as server, HTTPServer(("127.0.0.1", 0), Receiver) as secondary:
        cert = Path(tmp) / "ca.crt"
        private = Path(tmp) / "tls.key"
        run("openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
            "-nodes", "-days", "1", "-subj", "/CN=localhost", "-addext", "subjectAltName=IP:127.0.0.1",
            "-keyout", private, "-out", cert)
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert, private)
        for listener in (server, secondary):
            listener.socket = context.wrap_socket(listener.socket, server_side=True)
            threading.Thread(target=listener.serve_forever, daemon=True).start()
        CONFIG.mkdir(mode=0o755)
        installed = False
        try:
            (CONFIG / "ca.crt").write_bytes(cert.read_bytes())
            (CONFIG / "ca.crt").chmod(0o644)
            with (CONFIG / "hmac_key").open("xb") as f:
                Path(f.name).chmod(0o600)
                f.write(key)
            (CONFIG / "agent.env").write_text(
                "AGENT_ID=a2-test\nAGENT_INTERVAL_SECONDS=2\nSSL_CERT_FILE=/etc/omnisight/ca.crt\n"
                f"BACKEND_TELEMETRY_URL=https://127.0.0.1:{server.server_port}/ingest\n"
                f"BACKEND_TELEMETRY_BACKUP_URL=https://127.0.0.1:{secondary.server_port}/ingest\n")
            run(source, "--install")
            installed = True
            run("systemd-analyze", "verify", UNIT)
            if run("systemctl", "is-enabled", UNIT) != "enabled":
                raise RuntimeError("Unit belum aktif saat boot")
            run(BINARY, "--start")
            run(BINARY, "--status")
            delivery()
            old = pid()
            outage.set()
            if not fallback.wait(15):
                raise RuntimeError("Tidak ada sampel cadangan")
            both_down.set()
            wait_for_queue(1)
            outage.clear()
            both_down.clear()
            delivery()
            if not replayed.wait(12) or pid() != old:
                raise RuntimeError("Pemulihan atau pengiriman buffer gagal")
            print("PASS utama, cadangan, gangguan kedua listener, pemulihan dan buffer")
            both_down.set()
            before = wait_for_queue(1)
            with lock:
                pending = unavailable - accepted_ids
            if not pending:
                raise RuntimeError("Identitas sampel gangguan tidak ditemukan")
            run(BINARY, "--restart")
            if pid() == old:
                raise RuntimeError("Proses tidak berganti")
            after = wait_for_queue(len(before) + 1)
            if after[:len(before)] != before:
                raise RuntimeError("Antrean sebelum restart hilang")
            replayed.clear()
            both_down.clear()
            delivery()
            if not replayed.wait(12):
                raise RuntimeError("Pengiriman ulang setelah restart gagal")
            for _ in range(60):
                if not QUEUE.exists():
                    break
                time.sleep(.2)
            with lock:
                if QUEUE.exists() or duplicate.is_set() or not pending.issubset(accepted_ids):
                    raise RuntimeError("Antrean tersisa, sampel hilang atau pengiriman ganda")
            print("PASS antrean privat lintas restart systemd, sample_id dan nonce unik")
            run(BINARY, "--stop")
            if pid() or Path("/run/osc-agent/health").exists():
                raise RuntimeError("Proses atau penanda masih ada")
            reject.set()
            run(BINARY, "--start")
            time.sleep(4)
            if subprocess.run([BINARY, "healthcheck"]).returncode != 1:
                raise RuntimeError("Pengiriman gagal terdeteksi sehat")
            reject.clear()
            delivery()
            run("systemctl", "kill", "--signal=SIGTERM", UNIT)
            time.sleep(1)
            delivery()
            run(BINARY, "--stop")
        finally:
            server.shutdown()
            secondary.shutdown()
            if installed:
                run(BINARY, "--uninstall")
                if STATE.is_symlink() and STATE.resolve() == PRIVATE:
                    STATE.unlink()
                if PRIVATE.is_dir():
                    (PRIVATE / QUEUE.name).unlink(missing_ok=True)
                    PRIVATE.rmdir()
                if BINARY.read_bytes() == source.read_bytes():
                    BINARY.unlink()
            for name in ("agent.env", "ca.crt", "hmac_key"):
                (CONFIG / name).unlink(missing_ok=True)
            CONFIG.rmdir()
        if run("systemctl", "show", UNIT, "-p", "LoadState", "--value") != "not-found":
            raise RuntimeError("Unit masih terdaftar")
        print("PASS systemd, HTTPS/HMAC, restart, stop, HTTP 403, pemulihan, uninstall")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True))
