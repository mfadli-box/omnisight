import hashlib
import hmac
import json
import secrets
import time
from datetime import datetime, timezone

import pytest
import requests


def signed_fixture(qa, sent_at):
    # Hanya gunakan ID dan secret agen sintetis yang terdaftar pada server fixture.
    agent = qa.value("agent_id", "telemetry")
    key = qa.value("key", "telemetry").strip().encode("utf-8")
    if len(key) < 32:
        pytest.fail("Secret fixture agen perlu minimal 32 byte", pytrace=False)
    url = qa.telemetry_url()
    body = json.dumps(
        {
            "agent_id": agent,
            "hostname": "qa-fixture",
            "os": "linux",
            "collected_at": datetime.fromtimestamp(sent_at, timezone.utc).isoformat(),
            "cpu_percent": 0,
            "memory_total_bytes": 1024,
            "memory_used_bytes": 128,
            "disk_total_bytes": 2048,
            "disk_used_bytes": 256,
            "interfaces": [],
            "processes": {
                "total": 0,
                "running": 0,
                "sleeping": 0,
                "stopped": 0,
                "other": 0,
                "inaccessible": 0,
            },
        },
        separators=(",", ":"),
    ).encode("utf-8")
    nonce = secrets.token_hex(32)
    timestamp = str(sent_at)
    uri = requests.Request("POST", url).prepare().path_url
    canonical = "\n".join(
        (
            "v1",
            agent,
            "POST",
            uri,
            timestamp,
            nonce,
            hashlib.sha256(body).hexdigest(),
        )
    ).encode("utf-8")
    signature = hmac.new(key, canonical, hashlib.sha256).hexdigest()
    headers = {
        "Content-Type": "application/json",
        "X-Agent-ID": agent,
        "X-Agent-Nonce": nonce,
        "X-Agent-Timestamp": timestamp,
        "Authorization": f"HMAC-SHA256 {signature}",
    }
    return url, body, headers


@pytest.mark.parametrize("case", ["missing", "invalid", "expired"])
def test_telemetry_rejects_unauthorized_requests(qa, case):
    now = int(time.time())
    url, body, headers = signed_fixture(qa, now - 330 if case == "expired" else now)
    if case == "missing":
        headers.pop("Authorization")
    elif case == "invalid":
        signature = headers["Authorization"].removeprefix("HMAC-SHA256 ")
        first = "1" if signature[0] == "0" else "0"
        headers["Authorization"] = f"HMAC-SHA256 {first}{signature[1:]}"
    qa.expect_status(qa.post(url, data=body, headers=headers), 401)


def test_telemetry_accepts_fresh_nonce_only_once(qa):
    url, body, headers = signed_fixture(qa, int(time.time()))
    response = qa.post(url, data=body, headers=headers)
    assert (
        200 <= response.status_code < 300
    ), "Telemetri fixture yang sah harus diterima"
    qa.expect_status(qa.post(url, data=body, headers=headers), 401)
