"""Uji regresi GW01 dan NM01 pada deployment QA terisolasi."""

import hashlib
import socket
import ssl
import time
from contextlib import ExitStack
from pathlib import Path
from types import SimpleNamespace

import pytest

from osc_docs.conftest import https_endpoint, require, uuid_field

TOOLS = "gateway/mcp/tools"
HOSTS = "gateway/nginx/hosts"
NGINX = "gateway/nginx"
INTERNAL_HOSTS = ("127.0.0.1", "169.254.169.254", "localhost", "0.0.0.0", "[::1]")


@pytest.fixture
def gateway_login(qa):
    base = qa.rest_base()
    with ExitStack() as cleanup:

        def login(profile):
            scope = qa.company(profile)
            response = qa.login(profile, recovery=True)
            session, claims = qa.expect_session(response, scope)
            token = session["access_token"]
            cleanup.callback(
                lambda: qa.expect_status(qa.rest("logout", scope, access=token), 204)
            )

            def request(method, path, *, company=scope, body=None):
                return qa.request(
                    method, f"{base}/api/v1/{path}", json=body,
                    headers={"Authorization": f"Bearer {token}", "X-Company-ID": company},
                )

            return SimpleNamespace(company=scope, user=claims["sub"], request=request)

        yield login


def policy_denied(qa, response, *, expected=403, code="permission_denied"):
    qa.expect_status(response, expected)
    require(qa.json(response) == {"error": code}, "Kode penolakan Gateway berbeda")


def rows(qa, actor, path):
    response = actor.request("GET", path)
    qa.expect_status(response, 200)
    page = qa.json(response)
    require(len(page["items"]) == page["total"], "Fixture Gateway harus muat satu halaman")
    return page["items"]


def tool_input(endpoint):
    return {"tool_name": "health_check", "endpoint_url": endpoint,
            "auth_type": "none", "rate_limit_per_min": 10}


def host_input(qa, *, domain=None, upstream=None):
    return {
        "domain_name": domain or qa.value("domain", "gateway_guard"),
        "upstream_url": upstream or qa.value("upstream", "gateway_guard"),
    }


@pytest.fixture
def owner_host(qa, gateway_login):
    owner = gateway_login("gateway_admin_b")
    data = host_input(qa)
    existing = next((row for row in rows(qa, owner, HOSTS)
                     if row["domain_name"] == data["domain_name"]), None)
    if existing is None:
        response = owner.request("POST", HOSTS, body=data)
        qa.expect_status(response, 201)
        existing = qa.json(response)
    require(existing["company_id"] == owner.company and existing["is_active"],
            "Kontrol positif host perusahaan B gagal")
    return owner, existing


def test_mcp_tool_ssrf_internal_ip_blocked(qa, gateway_login):
    owner = gateway_login("gateway_admin_b")
    before_tools = rows(qa, owner, TOOLS)
    before_hosts = rows(qa, owner, HOSTS)

    for authority in INTERNAL_HOSTS:
        response = owner.request("POST", TOOLS, body=tool_input(f"https://{authority}/mcp"))
        policy_denied(qa, response)
        response = owner.request("POST", HOSTS, body=host_input(qa, upstream=f"http://{authority}/"))
        policy_denied(qa, response)
    require(rows(qa, owner, TOOLS) == before_tools and rows(qa, owner, HOSTS) == before_hosts,
            "Pendaftaran yang ditolak mengubah katalog")

    # Record sintetis sengaja disiapkan di fixture untuk memeriksa ulang allowlist saat invoke.
    legacy = uuid_field(qa.value("unapproved_tool_id", "gateway_guard"), "tool fixture")
    args = f"{TOOLS}/{legacy}/invoke"
    policy_denied(qa, owner.request("POST", args, body={"endpoint_url": "https://127.0.0.1/mcp"}),
                  expected=422, code="invalid_request")
    policy_denied(qa, owner.request("POST", args, body={}),
                  expected=503, code="connector_unavailable")
    logs = rows(qa, owner, "gateway/mcp/logs")
    require(any(row["tool_id"] == legacy and row["response_status"] == 503 for row in logs),
            "Penolakan ulang saat invoke tidak tercatat")


def test_nginx_domain_command_injection_sanitization(qa, gateway_login):
    owner = gateway_login("gateway_admin_b")
    before = rows(qa, owner, HOSTS)
    domain = qa.value("domain", "gateway_guard")
    # Penanda inert menguji tata bahasa input tanpa menjalankan perintah.
    for suffix in (";qa_marker;", "|qa_marker", "\nqa_marker", "${qa_marker}"):
        response = owner.request("POST", HOSTS, body=host_input(qa, domain=domain + suffix))
        policy_denied(qa, response, expected=400, code="invalid_proxy_host")
    require(rows(qa, owner, HOSTS) == before, "Domain yang ditolak mengubah katalog")


def test_cross_tenant_mcp_and_proxy_access_denied(qa, gateway_login, owner_host):
    owner, host = owner_host
    other = gateway_login("gateway_admin_a")
    require(other.company != owner.company and other.user != owner.user,
            "Fixture memerlukan dua perusahaan dan dua pengguna")
    endpoint = qa.value("mcp_endpoint", "gateway_guard")
    tools = rows(qa, owner, TOOLS)
    tool = next((row for row in tools if row["endpoint_url"] == endpoint), None)
    if tool is None:
        response = owner.request("POST", TOOLS, body=tool_input(endpoint))
        qa.expect_status(response, 201)
        tool = qa.json(response)
    require(tool["company_id"] == owner.company,
            "Kontrol positif konektor perusahaan B gagal")
    actions = (
        ("POST", f"{TOOLS}/{tool['tool_id']}/invoke", {}),
        ("PUT", f"{HOSTS}/{host['host_id']}", {"is_active": False}),
    )
    before_logs = rows(qa, owner, "gateway/mcp/logs")
    for method, path, body in actions:
        policy_denied(qa, other.request(method, path, company=owner.company, body=body),
                      code="company_access_denied")
        policy_denied(qa, other.request(method, path, body=body), expected=404, code="not_found")
    require(host in rows(qa, owner, HOSTS) and rows(qa, owner, "gateway/mcp/logs") == before_logs,
            "Request lintas tenant mengubah host atau menjalankan tool")


@pytest.fixture
def nginx_instance(qa):
    root = Path(qa.value("nginx_fixture", "gateway_guard")).resolve()
    require((root / ".gateway-qa").is_file(), "Uji konfigurasi memerlukan direktori Nginx fixture bertanda")
    return root


def test_invalid_nginx_config_rejected_safely(qa, owner_host, nginx_instance):
    owner, host = owner_host
    domain = host["domain_name"]
    proxy = https_endpoint(qa.value("proxy_url", "gateway_guard"), "proxy_url", allow_loopback_http=True)
    marker = nginx_instance / "hosts" / "gateway-qa-invalid.conf"
    published = nginx_instance / "hosts" / f"omnisight-{host['host_id']}.conf"
    commands = nginx_instance / "commands"
    original = published.read_bytes()

    def probe():
        for _ in range(30):
            response = qa.request("GET", proxy, headers={"Host": domain})
            if response.status_code == 200:
                require(response.text.strip() == "upstream-ok", "Respons upstream fixture berubah")
                return
            time.sleep(0.1)
        pytest.fail("Nginx fixture tidak melayani host", pytrace=False)

    probe()
    initial_calls = commands.read_text().splitlines()
    pid = (nginx_instance / "nginx.pid").read_text()
    stream = marker.open("x", encoding="utf-8")
    try:
        with stream:
            stream.write("gateway_qa_invalid_directive;\n")
        for action in ("test-config", "reload"):
            policy_denied(qa, owner.request("POST", f"{NGINX}/{action}"),
                          expected=422, code="nginx_config_rejected")
            probe()
        policy_denied(qa, owner.request("PUT", f"{HOSTS}/{host['host_id']}", body={"is_active": False}),
                      expected=422, code="nginx_config_rejected")
        probe()
        require(commands.read_text().splitlines()[len(initial_calls):] == ["-t"] * 3,
                "Nginx menerima sinyal reload setelah validasi gagal")
        require(pid == (nginx_instance / "nginx.pid").read_text() and published.read_bytes() == original,
                "PID atau berkas Virtual Host berubah setelah konfigurasi ditolak")
        require(host in rows(qa, owner, HOSTS), "Transaksi host yang ditolak tidak dibatalkan")
    finally:
        marker.unlink()


def test_certbot_fixture_rotates_served_certificate(qa, owner_host, nginx_instance):
    owner, host = owner_host
    port = int(qa.value("proxy_tls_port", "gateway_guard"))
    endpoint = f"{HOSTS}/{host['host_id']}/ssl"
    # Sertifikat self-signed fixture diverifikasi dari fingerprint pada socket loopback.
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.check_hostname = False
    context.verify_mode = ssl.CERT_NONE

    def fingerprint():
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=2) as tcp:
                with context.wrap_socket(tcp, server_hostname=host["domain_name"]) as tls:
                    return hashlib.sha256(tls.getpeercert(binary_form=True)).hexdigest()
        except OSError:
            return None

    def issue(old=None):
        response = owner.request("POST", endpoint)
        qa.expect_status(response, 200)
        certificate = qa.json(response)
        require(certificate["host_id"] == host["host_id"] and certificate["ssl_enabled"],
                "Metadata sertifikat fixture berbeda")
        for _ in range(40):
            current = fingerprint()
            if current is not None and current != old:
                return current, certificate["ssl_cert_path"]
            time.sleep(0.1)
        if old is None:
            pytest.fail("Listener TLS fixture belum menyajikan sertifikat", pytrace=False)
        pytest.fail("Fingerprint TLS fixture tidak berubah setelah reload", pytrace=False)

    first, lineage = issue()
    second, renewed_lineage = issue(first)
    require(first != second and lineage == renewed_lineage, "Rotasi fixture mengganti lineage")
    require(any(row["host_id"] == host["host_id"] and row["ssl_enabled"]
                for row in rows(qa, owner, HOSTS)), "TLS host tidak aktif setelah rotasi")
