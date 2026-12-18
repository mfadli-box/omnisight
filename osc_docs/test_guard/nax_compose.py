"""Periksa konfigurasi stack baru tanpa membaca berkas kredensial atau menyalakan layanan."""
import json
import os
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[2]
env = dict(PATH=os.environ["PATH"], NAX_AGENT_ID="qa", NAX_AGENT_ENDPOINT="https://qa.invalid",
           NAX_SITE_BIND_IP="127.0.0.1")
compose = json.loads(subprocess.check_output(
    ["docker", "compose", "--env-file", "/dev/null", "-f", "compose.nax.yml", "config", "--format", "json"],
    env=env, cwd=root, text=True))
assert compose["name"] == "north_axis"
services = compose["services"]
for index, name in enumerate(["nax_base", "nax_rest", "nax_site", "nax_auto", "osc_main", "nax_safe"], 1):
    service = services[name]
    assert service["networks"]["blackbox"]["ipv4_address"] == f"172.99.6.{index}"
    assert "ALL" in service["cap_drop"]
    assert not service.get("privileged")
    assert all(not v["source"].endswith("docker.sock") for v in service.get("volumes", []))
    assert all(secret["source"] in compose["secrets"] for secret in service["secrets"])
assert "osc_site" in services["nax_site"]["networks"]["blackbox"]["aliases"]
assert services["osc_main"]["container_name"] == "osc_main"
assert set(services["osc_main"]["depends_on"]) == {"nax_site"}
assert set(services["nax_rest"]["depends_on"]) == {"nax_base", "nax_safe"}
assert services["nax_rest"]["environment"]["TELEMETRY_TLS_KEY_FILE"] == "/run/secrets/telemetry_key"
assert "ALERT_APPROVED_WEBHOOKS" not in services["nax_rest"]["environment"]
print("PASS north_axis, enam layanan, jaringan, dependensi, TLS dan webhook nonaktif")
