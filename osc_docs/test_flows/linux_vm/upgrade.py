"""Uji upgrade paket Linux dengan systemctl simulasi di direktori sementara."""
import hashlib
from pathlib import Path
import subprocess
import tempfile
import zipfile

packages = Path(__file__).resolve().parents[3] / "osc_site/installers"


def exercise(root):
    binary = root / "installed"
    config = root / "agent.env"
    original = "AGENT_ID=qa\nAGENT_DEPLOYMENT=upgrade:72d8abc5-aac1-428e-9a63-638a3b2cbc70:A3.4\n"
    config.write_text(original)
    key = root / "hmac_key"
    key.write_text("dummy")
    with zipfile.ZipFile(packages / "NorthAxisAgent-A3.5-Setup-Linux-x64.zip") as previous:
        old = previous.read("osc-agent")
        binary.write_bytes(old)
    with zipfile.ZipFile(packages / "NorthAxisAgent-A3.6-Setup-Linux-x64.zip") as current:
        for line in current.read("SHA256SUMS.txt").decode().splitlines():
            digest, name = line.split()
            assert hashlib.sha256(current.read(name)).hexdigest() == digest
        new = current.read("osc-agent")
        (root / "osc-agent").write_bytes(new)
        script = current.read("setup-agent.sh").decode()
    script = script.replace("/etc/omnisight", str(root)).replace("/usr/local/bin/osc-agent", str(binary))
    script = script.replace("/usr/local/bin/.osc-agent", str(root / ".osc-agent"))
    script = script.replace("$EUID == 0", "1 == 1").replace("/run/systemd/system", str(root))
    script = script.replace("case ${1:-} in", """
timedatectl() { echo "NTPSynchronized=yes"; }
env() {
  [[ $1 == -i && $3 == BACKEND_TELEMETRY_URL=https://agent.example/api/v1/telemetry/ingest && $5 == --diagnose && $# == 5 ]] || return 1
  echo "PASS HTTPS simulasi"
}
systemctl() {
  echo "$1" >> "$dir/actions"
  if [[ $1 == start && -f $dir/fail ]]; then unlink "$dir/fail"; return 1; fi
  return 0
}
case ${1:-} in""")
    setup = root / "setup-agent.sh"
    setup.write_text(script)
    def upgrade():
        return subprocess.run(["bash", setup, "upgrade"], capture_output=True, text=True)
    (root / "fail").touch()
    assert upgrade().returncode != 0
    assert (root / "actions").read_text().endswith("stop\nstart\nstop\nstart\n")
    assert binary.read_bytes() == old and config.read_text() == original
    result = upgrade()
    assert result.returncode == 0, result.stderr
    assert binary.read_bytes() == new and binary.stat().st_mode & 0o777 == 0o755
    assert config.read_text().startswith("AGENT_ID=qa\nAGENT_DEPLOYMENT=upgrade:")
    assert config.read_text().endswith(":A3.5\n") and key.read_text() == "dummy"
    assert upgrade().returncode != 0
    with config.open("a") as settings:
        settings.write("BACKEND_TELEMETRY_URL=https://agent.example/api/v1/telemetry/ingest\n")
    # Batasi pemeriksaan penanda ke fixture sementara.
    setup.write_text(script.replace('  "$binary" healthcheck', '  test -e "$dir/health"'))
    (root / "health").touch()
    before = config.read_bytes()
    result = subprocess.run(["bash", setup, "diagnose"], capture_output=True, text=True)
    assert result.returncode == 0 and "PASS HTTPS simulasi" in result.stdout, result.stderr
    assert before == config.read_bytes() and key.read_text() == "dummy"
    assert (root / "actions").read_text().endswith("is-enabled\nis-active\n")
    print("PASS diagnostik Linux tanpa perubahan konfigurasi dan tanpa kunci")
    print("PASS simulasi upgrade Linux, rollback, konfigurasi dan penolakan versi asal salah")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp))
