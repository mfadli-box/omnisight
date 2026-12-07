"""Alur pengguna dan agen dengan identitas sintetis pada deployment QA."""

import hashlib
import hmac
import json
import secrets
import time
from datetime import datetime
from uuid import uuid4

from osc_docs.conftest import https_endpoint, require


def signed_sample(qa, *, age=0):
    agent = qa.value("agent_id", "telemetry")
    key = qa.value("key", "telemetry").strip().encode()
    require(len(key) >= 32, "Key HMAC fixture kurang dari 32 byte")
    timestamp = str(int(time.time()) - age)
    nonce = str(uuid4())
    body = json.dumps(
        {
            "agent_id": agent,
            "hostname": "qa-monitoring",
            "cpu_percent": 23.75,
            "memory_total_bytes": 4096,
            "memory_used_bytes": 1024,
            "disk_total_bytes": 16384,
            "disk_used_bytes": 4096,
            "interfaces": [{"name": "eth0", "bytes_received": 100, "bytes_sent": 200}],
        },
        separators=(",", ":"),
    ).encode()
    digest = hashlib.sha256(body).hexdigest()
    canonical = f"{agent}:{timestamp}:{nonce}:{digest}".encode()
    return body, {
        "Content-Type": "application/json",
        "X-Agent-ID": agent,
        "X-Timestamp": timestamp,
        "X-Nonce": nonce,
        "X-Signature": hmac.new(key, canonical, hashlib.sha256).hexdigest(),
    }


def bff_recovery(qa, profile):
    company = qa.company(profile)
    return qa.bff(
        "login",
        {
            "companyId": company,
            **qa.credentials(profile),
            "recoveryPassword": qa.value("recovery_password", profile),
        },
    )


def bff_metrics(qa, *, agent=None, company=None):
    url = https_endpoint(qa.value("bff_url"), "bff_url").rstrip("/")
    return qa.request(
        "GET",
        f"{url}/api/proxy/telemetry/latest",
        headers={"X-Company-ID": company} if company else {},
        params={"agent_id": agent} if agent else {},
    )


def parse_timestamp(value):
    if value is None:
        return None
    return datetime.fromisoformat(value.replace("Z", "+00:00"))


def test_login_hris_normal_and_invalid_credentials(qa, require_profile):
    require_profile("hris_normal")
    company = qa.company("hris_normal")
    denied = qa.rest(
        "login",
        company,
        payload={**qa.credentials("hris_normal"), "password": secrets.token_urlsafe(32)},
    )
    qa.expect_status(denied, 401)
    qa.expect_no_tokens(qa.json(denied))
    data, claims = qa.expect_session(qa.login("hris_normal"), company)
    try:
        require(claims.get("recovery") is False, "Login HRIS memakai mode pemulihan")
        require(data.get("fallback_notice") is False, "Notice fallback muncul saat HRIS sehat")
    finally:
        qa.expect_status(qa.rest("logout", company, access=data["access_token"]), 204)


def test_invalid_recovery_credentials_return_401(qa):
    profile = "recovery"
    denied = qa.rest(
        "login",
        qa.company(profile),
        payload={
            **qa.credentials(profile),
            "recovery_password": secrets.token_urlsafe(32),
        },
    )
    qa.expect_status(denied, 401)
    qa.expect_no_tokens(qa.json(denied))


def test_recovery_bff_cookie_then_telemetry_updates_last_seen(qa):
    profile = "recovery"
    company = qa.company(profile)
    agent = qa.value("agent_id", "telemetry")
    challenge = qa.bff("login", {"companyId": company, **qa.credentials(profile)})
    qa.expect_status(challenge, 200)
    challenge_data = qa.json(challenge)
    require(challenge_data.get("status") == "recovery_required", "HRIS tidak meminta pemulihan")
    require(challenge_data.get("fallback_notice") is True, "Flag notice belum tersedia")
    qa.expect_no_tokens(challenge_data)
    require("omnisight_session" not in challenge.cookies, "Sesi dibuat sebelum verifikasi recovery")

    login = bff_recovery(qa, profile)
    qa.expect_encrypted_session(login)
    require(qa.json(login).get("fallback_notice") is True, "Notice hilang setelah pemulihan")

    def metric_snapshot():
        response = bff_metrics(qa, agent=agent, company=company)
        qa.expect_status(response, 200)
        return qa.json(response)

    try:
        before = metric_snapshot()
        previous = next(item for item in before["agents"] if item["agent_id"] == agent)
        body, headers = signed_sample(qa)
        qa.expect_status(qa.post(qa.telemetry_url(), data=body, headers=headers), 200)
        after = metric_snapshot()
        current = next(item for item in after["agents"] if item["agent_id"] == agent)
        timestamp = parse_timestamp(current["last_seen_at"])
        previous_timestamp = parse_timestamp(previous["last_seen_at"])
        require(current["status"] == "ONLINE", "Status agen belum ONLINE")
        require(
            timestamp is not None and (previous_timestamp is None or timestamp > previous_timestamp),
            "last_seen_at belum diperbarui",
        )
        require(after["samples"][-1]["metrics"]["cpu_percent"] == 23.75, "Sampel baru belum tampil")
        require(
            parse_timestamp(after["samples"][-1]["received_at"]) == timestamp,
            "Waktu sampel berbeda dari last_seen_at",
        )
    finally:
        qa.expect_status(qa.bff("logout", {}), 200)
        require("omnisight_session" not in qa.session.cookies, "Cookie tersisa setelah logout")
