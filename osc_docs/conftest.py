"""Fixtures for opt-in tests against an isolated OmniSight deployment."""

import base64
import binascii
import json
import os
from pathlib import Path
from urllib.parse import urlsplit
from uuid import UUID

import pytest
import requests

AUTH_FIELDS = {"access_token", "refresh_token", "challenge_token"}
TOKEN_COOKIES = ("access_token", "refresh_token", "mfa_token", "company_id")


def require(condition, message):
    """Report a failed check without exposing local credentials or tokens."""
    if not condition:
        pytest.fail(message, pytrace=False)


def uuid_field(value, name):
    try:
        return str(UUID(value))
    except (TypeError, ValueError, AttributeError):
        pytest.fail(f"UUID tidak valid pada {name}", pytrace=False)


def https_endpoint(value, name, allow_loopback_http=False):
    try:
        url = urlsplit(value)
        loopback = url.hostname in {"localhost", "127.0.0.1", "::1"}
        scheme_ok = url.scheme == "https" or (
            allow_loopback_http and loopback and url.scheme == "http"
        )
        valid = scheme_ok and url.hostname and url.username is None and not url.fragment
    except ValueError:
        valid = False
    require(valid, f"URL fixture tidak valid pada {name}")
    return value


class OmniSightQA:
    def __init__(self, config, session):
        self.config = config
        self.session = session

    def value(self, name, section=None):
        source = self.config if section is None else self.config.get(section)
        if not isinstance(source, dict):
            pytest.fail(
                f"Bagian konfigurasi fixture belum tersedia: {section}", pytrace=False
            )
        value = source.get(name)
        label = f"{section}.{name}" if section else name
        require(
            isinstance(value, str) and bool(value),
            f"Konfigurasi fixture wajib diisi: {label}",
        )
        return value

    def company(self, section):
        return uuid_field(self.value("company_id", section), f"{section}.company_id")

    def request(self, method, url, **kwargs):
        try:
            return self.session.request(
                method, url, timeout=(3, 12), allow_redirects=False, **kwargs
            )
        except requests.RequestException as exc:
            pytest.fail(f"Request fixture gagal ({type(exc).__name__})", pytrace=False)

    def post(self, url, **kwargs):
        return self.request("POST", url, **kwargs)

    def rest_base(self):
        return https_endpoint(
            self.value("rest_url"), "rest_url", allow_loopback_http=True
        ).rstrip("/")

    def rest(self, route, company, *, payload=None, access=None):
        base = self.rest_base()
        headers = {"X-Company-ID": company}
        if access is not None:
            headers["Authorization"] = f"Bearer {access}"
        return self.post(
            f"{base.rstrip('/')}/api/v1/auth/{route}", headers=headers, json=payload
        )

    def login(self, section, *, recovery=False):
        payload = self.credentials(section)
        if recovery:
            payload["recovery_password"] = self.value("recovery_password", section)
        return self.rest("login", self.company(section), payload=payload)

    def credentials(self, section):
        return {name: self.value(name, section) for name in ("username", "password")}

    def bff(self, route, payload):
        base = https_endpoint(self.value("bff_url"), "bff_url").rstrip("/")
        url = urlsplit(base)
        return self.post(
            f"{base}/api/proxy/auth/{route}",
            json=payload,
            headers={"Origin": f"{url.scheme}://{url.netloc}"},
        )

    @staticmethod
    def expect_status(response, expected):
        require(
            response.status_code == expected,
            f"HTTP {expected} diharapkan, diterima HTTP {response.status_code}",
        )

    @staticmethod
    def json(response):
        try:
            value = response.json()
        except ValueError:
            pytest.fail("Respons fixture bukan JSON", pytrace=False)
        require(isinstance(value, dict), "Respons JSON harus berupa objek")
        return value

    def expect_no_tokens(self, data):
        require(AUTH_FIELDS.isdisjoint(data), "Respons memuat atribut token")

    @staticmethod
    def claims(token, company, kind):
        require(isinstance(token, str), "JWT tidak tersedia")
        parts = token.split(".")
        require(len(parts) == 3 and all(parts), "Format JWT tidak valid")
        try:
            decoded = base64.urlsafe_b64decode(parts[1] + "=" * (-len(parts[1]) % 4))
            payload = json.loads(decoded)
        except (ValueError, UnicodeError, binascii.Error):
            pytest.fail("Klaim JWT tidak dapat dibaca", pytrace=False)
        require(isinstance(payload, dict), "Klaim JWT harus berupa objek")
        require(
            payload.get("company_id") == company and payload.get("kind") == kind,
            "Klaim company atau jenis JWT tidak sesuai",
        )
        return payload

    def expect_session(self, response, company):
        self.expect_status(response, 200)
        data = self.json(response)
        require(data.get("status") == "authenticated", "Login belum menghasilkan sesi")
        access = self.claims(data.get("access_token"), company, "access")
        refresh = self.claims(data.get("refresh_token"), company, "refresh")
        for claim in ("sid", "sub"):
            uuid_field(access.get(claim), claim)
            require(access[claim] == refresh.get(claim), f"Klaim sesi berbeda: {claim}")
        return data, access

    def expect_encrypted_session(self, response):
        self.expect_status(response, 200)
        data = self.json(response)
        require(data.get("status") == "authenticated", "BFF belum menghasilkan sesi")
        self.expect_no_tokens(data)
        cookie = next((item for item in response.cookies if item.name == "omnisight_session"), None)
        require(
            cookie is not None and cookie.secure and cookie.path == "/" and bool(cookie.value),
            "Cookie sesi Secure Path=/ tidak tersedia",
        )
        attributes = {name.lower(): value for name, value in cookie._rest.items()}
        require(
            "httponly" in attributes and attributes.get("samesite", "").lower() == "lax",
            "Cookie sesi tidak memakai HttpOnly dan SameSite=Lax",
        )
        require(
            "." not in cookie.value and cookie.value not in response.text,
            "Respons BFF menampilkan nilai sesi atau format JWT mentah",
        )
        require(response.headers.get("Cache-Control") == "no-store", "Respons dapat di-cache")

    def expect_cookie_session(self, response, company):
        self.expect_status(response, 200)
        data = self.json(response)
        require(data.get("status") == "authenticated", "BFF belum menghasilkan sesi")
        self.expect_no_tokens(data)
        token_values = {}
        for name in ("access_token", "refresh_token"):
            cookie = next((c for c in response.cookies if c.name == name), None)
            require(
                cookie is not None and cookie.secure and bool(cookie.value),
                f"Cookie Secure tidak tersedia: {name}",
            )
            attributes = {key.lower(): value for key, value in cookie._rest.items()}
            require(
                "httponly" in attributes
                and attributes.get("samesite", "").lower() == "strict",
                f"Cookie harus memakai HttpOnly dan SameSite=Strict: {name}",
            )
            require(cookie.value not in response.text, "Nilai JWT muncul pada body BFF")
            token_values[name] = cookie.value
        self.claims(token_values["access_token"], company, "access")
        self.claims(token_values["refresh_token"], company, "refresh")
        require(
            response.cookies.get("company_id") == company,
            "Cookie company BFF tidak sesuai",
        )
        require(
            response.headers.get("Cache-Control") == "no-store",
            "Sesi BFF dapat tersimpan di cache",
        )
        return token_values

    def finish_bff_session(self):
        if self.session.cookies.get("access_token"):
            response = self.bff("logout", {})
            self.expect_status(response, 200)
            require(
                not any(c.name in TOKEN_COOKIES for c in self.session.cookies),
                "Cookie autentikasi tersisa setelah logout",
            )

    def telemetry_url(self):
        return https_endpoint(self.value("url", "telemetry"), "telemetry.url")

    def expect_audit(self, company, claims, expected):
        try:
            import psycopg
        except ImportError:
            pytest.fail("Audit PostgreSQL memerlukan psycopg", pytrace=False)
        dsn = self.value("audit_dsn")
        try:
            with psycopg.connect(
                dsn, connect_timeout=5, options="-c statement_timeout=5000"
            ) as conn:
                conn.execute("SET TRANSACTION READ ONLY")
                conn.execute(
                    "SELECT set_config('omnisight.company_id', %s, true)", (company,)
                )
                rows = conn.execute(
                    """
                    SELECT auth_method, outcome FROM public.log_hris_auth
                    WHERE company_id = %s AND user_id = %s AND correlation_id = %s
                    """,
                    (UUID(company), UUID(claims["sub"]), UUID(claims["sid"])),
                ).fetchall()
        except psycopg.Error as exc:
            pytest.fail(f"Pembacaan audit gagal ({type(exc).__name__})", pytrace=False)
        require(
            len(rows) == len(expected) and set(rows) == expected,
            "Jejak audit HRIS untuk sesi ini tidak sesuai",
        )


@pytest.fixture(scope="session")
def qa_config():
    path = os.getenv("OMNISIGHT_QA_CONFIG")
    if not path:
        pytest.skip("not run: OMNISIGHT_QA_CONFIG belum disediakan")
    try:
        config = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        pytest.fail(
            "Berkas OMNISIGHT_QA_CONFIG tidak dapat dibaca sebagai JSON", pytrace=False
        )
    require(isinstance(config, dict), "Konfigurasi harus berupa objek JSON")
    return config


@pytest.fixture
def qa(qa_config):
    with requests.Session() as session:
        session.trust_env = False
        session.verify = qa_config.get("ca_file") or True
        yield OmniSightQA(qa_config, session)
