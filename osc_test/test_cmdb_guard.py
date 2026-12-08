"""Regresi integritas dan otorisasi CMDB pada deployment QA sintetis."""

import base64
from contextlib import ExitStack
from datetime import datetime
import re
from urllib.parse import urlsplit
from uuid import UUID, uuid4

import pytest
import requests

from osc_docs.conftest import OmniSightQA, https_endpoint, require

STORES = "cmdb/stores"
MELASTI = f"{STORES}/BAL0001"
ACCOUNT_TYPES = {"SHOPEE_FOOD", "GMAIL", "GRAB_MERCHANT", "GOBIZ"}
POS_TYPES = {"SS", "C1", "C2"}
EDC_BANKS = {"BCA", "MDR", "BRI"}
SENSITIVE_KEY = re.compile(r"password|secret|credential|ciphertext", re.IGNORECASE)


class CmdbSession:
    def __init__(self, company, user, rest, bff):
        self.company = company
        self.user = user
        self.channels = (rest, bff)


@pytest.fixture
def cmdb_login(qa, require_profile):
    with ExitStack() as cleanup:

        def login(profile):
            require_profile(profile)
            company = qa.company(profile)
            rest_url = qa.rest_base()
            bff_url = https_endpoint(qa.value("bff_url"), "bff_url").rstrip("/")
            url = urlsplit(bff_url)
            origin = f"{url.scheme}://{url.netloc}"
            recovery = qa.value("recovery_password", profile)
            data, claims = qa.expect_session(qa.login(profile, recovery=True), company)
            require(data.get("access_token"), "Sesi REST fixture belum tersedia")
            token = data["access_token"]

            def rest_logout():
                qa.expect_status(qa.rest("logout", company, access=token), 204)

            cleanup.callback(rest_logout)
            transport = cleanup.enter_context(requests.Session())
            transport.trust_env = False
            transport.verify = qa.session.verify
            bff_qa = OmniSightQA(qa.config, transport)
            bff_qa.expect_encrypted_session(
                bff_qa.bff(
                    "login",
                    {
                        "companyId": company,
                        **qa.credentials(profile),
                        "recoveryPassword": recovery,
                    },
                )
            )

            def bff_logout():
                qa.expect_status(bff_qa.bff("logout", {}), 200)

            cleanup.callback(bff_logout)

            def rest(method, path, *, scope=company, body=None, params=None):
                return qa.request(
                    method,
                    f"{rest_url}/api/v1/{path}",
                    json=body,
                    params=params,
                    headers={"Authorization": f"Bearer {token}", "X-Company-ID": scope},
                )

            def bff(method, path, *, scope=company, body=None, params=None):
                return bff_qa.request(
                    method,
                    f"{bff_url}/api/proxy/{path}",
                    json=body,
                    params=params,
                    headers={"Origin": origin, "X-Company-ID": scope},
                )

            return CmdbSession(company, claims["sub"], rest, bff)

        yield login


def checked(qa, response, expected):
    qa.expect_status(response, expected)
    return qa.json(response)


def assert_denied(qa, response, status, errors):
    data = checked(qa, response, status)
    require(
        data.keys() == {"error"} and data["error"] in errors,
        "Respons penolakan harus hanya berisi kode error",
    )


def fixture_query(qa, actor, statement, params=()):
    import psycopg

    options = "-c statement_timeout=5000"
    try:
        with psycopg.connect(
            qa.value("audit_dsn", "cmdb_storage"), connect_timeout=5, options=options
        ) as db:
            db.execute("SET TRANSACTION READ ONLY")
            db.execute(
                "SELECT set_config('omnisight.company_id', %s, true), set_config('omnisight.user_id', %s, true)",
                (actor.company, actor.user),
            )
            return db.execute(statement, params).fetchall()
    except psycopg.Error as error:
        pytest.fail(
            f"Pembacaan PostgreSQL fixture gagal ({type(error).__name__})",
            pytrace=False,
        )


def test_cross_tenant_store_asset_access_denied(qa, cmdb_login):
    owner = cmdb_login("cmdb_owner")
    other = cmdb_login("cmdb_other")
    require(
        owner.company != other.company and owner.user != other.user,
        "Isolasi memerlukan dua perusahaan dan dua pengguna fixture yang berbeda",
    )

    for authorized, outside in zip(owner.channels, other.channels):
        target = checked(qa, authorized("GET", MELASTI), 200)
        require(
            target.get("store_code") == "BAL0001"
            and target.get("company_id") == owner.company,
            "Kontrol positif toko dari perusahaan B gagal",
        )
        outside_page = checked(qa, outside("GET", STORES), 200)
        require(
            outside_page["total"] > 0
            and all(
                item["company_id"] == other.company for item in outside_page["items"]
            ),
            "Kontrol positif daftar perusahaan A gagal",
        )
        assert_denied(
            qa,
            outside("GET", MELASTI, scope=owner.company),
            403,
            {"company_access_denied"},
        )
        assert_denied(qa, outside("GET", MELASTI), 404, {"not_found"})
        page = checked(
            qa,
            outside(
                "GET", STORES, params={"area_id": target["area_id"], "q": "BAL0001"}
            ),
            200,
        )
        require(
            page["items"] == [] and page["total"] == 0,
            "Filter perusahaan A mengungkap toko atau area perusahaan B",
        )


def has_sensitive_key(value):
    if isinstance(value, dict):
        return any(
            SENSITIVE_KEY.search(key) or has_sensitive_key(child)
            for key, child in value.items()
        )
    if isinstance(value, list):
        return any(has_sensitive_key(child) for child in value)
    return False


def test_merchant_account_password_encryption_and_masking(
    qa, cmdb_login, require_profile
):
    from cryptography.exceptions import InvalidTag
    from cryptography.hazmat.primitives.ciphers.aead import AESGCM

    require_profile("cmdb_storage")
    owner = cmdb_login("cmdb_owner")
    canaries = qa.config["cmdb_storage"].get("canaries")
    require(
        isinstance(canaries, dict) and set(canaries) == ACCOUNT_TYPES,
        "Empat canary sintetis merchant diperlukan",
    )
    require(
        all(isinstance(value, str) and len(value) >= 24 for value in canaries.values()),
        "Canary merchant tidak valid",
    )
    try:
        key = AESGCM(
            base64.b64decode(qa.value("key_b64", "cmdb_storage"), validate=True)
        )
    except ValueError:
        pytest.fail("Kunci envelope AES-GCM fixture tidak valid", pytrace=False)

    rows = fixture_query(
        qa,
        owner,
        """
        SELECT a.account_id, a.account_type, a.password_encrypted
        FROM public.dat_store_account a JOIN public.dat_store s USING (store_code)
        WHERE s.store_code = %s AND s.company_id = %s
    """,
        ("BAL0001", UUID(owner.company)),
    )
    require(
        len(rows) == 4 and {entry[1] for entry in rows} == ACCOUNT_TYPES,
        "Empat row merchant fixture diperlukan",
    )
    markers = {value.encode() for value in canaries.values()}
    account_ids = set()
    for account_id, category, envelope in rows:
        account_ids.add(str(account_id))
        require(
            isinstance(envelope, bytes) and len(envelope) >= 29,
            "Envelope merchant tidak ditemukan",
        )
        expected = canaries[category].encode()
        try:
            decrypted = key.decrypt(envelope[:12], envelope[12:], account_id.bytes)
        except (InvalidTag, ValueError):
            pytest.fail(
                "Envelope merchant tidak lolos autentikasi AES-GCM", pytrace=False
            )
        require(
            decrypted == expected and expected not in envelope,
            "Envelope tidak melindungi canary merchant",
        )
        markers.update((base64.b64encode(envelope), envelope.hex().encode()))
    runtime_can_read = fixture_query(
        qa,
        owner,
        """SELECT has_column_privilege(
        'omnisight_user', 'public.dat_store_account', 'password_encrypted', 'SELECT')""",
    )
    require(
        runtime_can_read == [(False,)],
        "Role runtime dapat membaca kolom sensitif merchant",
    )

    bff_url = https_endpoint(qa.value("bff_url"), "bff_url").rstrip("/")
    for url in (f"{qa.rest_base()}/api/v1/{MELASTI}", f"{bff_url}/api/proxy/{MELASTI}"):
        response = qa.request("GET", url, headers={"X-Company-ID": owner.company})
        assert_denied(qa, response, 401, {"authentication_failed"})

    for channel in owner.channels:
        response = channel("GET", MELASTI)
        data = checked(qa, response, 200)
        require(
            {item["account_id"] for item in data["accounts"]} == account_ids,
            "Respons tidak memuat metadata keempat akun terenkripsi",
        )
        require(not has_sensitive_key(data), "Respons merchant memuat bidang rahasia")
        require(
            all(marker not in response.content for marker in markers),
            "Respons mengandung credential sintetis atau envelope",
        )


def object_schema(**fields):
    return {
        "type": "object",
        "properties": fields,
        "required": list(fields),
        "additionalProperties": False,
    }


def array_schema(items):
    return {"type": "array", "items": items}


TEXT = {"type": "string"}
NULLABLE_TEXT = {"type": ["null", "string"]}
ID = {"type": "string", "format": "uuid"}
DATE = {"type": "string", "format": "date-time"}
STORE_SCHEMA = object_schema(
    store_code={"type": "string", "pattern": r"^[A-Z0-9][A-Z0-9_-]{0,31}$"},
    company_id=ID,
    area_id=ID,
    area_code=TEXT,
    area_name=TEXT,
    store_name=TEXT,
    ip_address={
        "anyOf": [
            {"type": "null"},
            {"type": "string", "format": "ipv4"},
            {"type": "string", "format": "ipv6"},
        ]
    },
    phone_type=NULLABLE_TEXT,
    phone_number=NULLABLE_TEXT,
    phone_imei={"type": ["null", "string"], "pattern": r"^[0-9]{15}$"},
    status={"enum": ["ONLINE", "OFFLINE", "MAINTENANCE"]},
    created_at=DATE,
    updated_at=DATE,
    pos=array_schema(
        object_schema(
            pos_id=ID,
            pos_type={"enum": sorted(POS_TYPES)},
            hardware_model=TEXT,
            ram_capacity=NULLABLE_TEXT,
            printer_model=NULLABLE_TEXT,
            release_year={
                "type": ["integer", "null"],
                "minimum": 1970,
                "maximum": 9999,
            },
        )
    ),
    accounts=array_schema(
        object_schema(
            account_id=ID,
            account_type={"enum": sorted(ACCOUNT_TYPES)},
            username=TEXT,
            phone_number=NULLABLE_TEXT,
            sid=NULLABLE_TEXT,
            mid=NULLABLE_TEXT,
            merchant_uuid={"anyOf": [ID, {"type": "null"}]},
        )
    ),
    edc=array_schema(
        object_schema(
            edc_id=ID,
            bank_name={"enum": sorted(EDC_BANKS)},
            edc_model=TEXT,
            connection_type={"enum": ["LAN", "H2H"]},
            connected_to=NULLABLE_TEXT,
            mid=NULLABLE_TEXT,
            tid=TEXT,
        )
    ),
    digisign=object_schema(
        ds_id=ID,
        pc_model=TEXT,
        pc_serial_number=NULLABLE_TEXT,
        is_rented={"type": "boolean"},
        tv_count={"type": "integer", "minimum": 0},
        tv_units=array_schema(object_schema(brand=TEXT, serial_number=TEXT)),
    ),
)


def test_store_bal0109_full_schema_validation(qa, cmdb_login):
    from jsonschema import Draft7Validator, FormatChecker

    formats = FormatChecker()

    @formats.checks("uuid", raises=ValueError)
    def check_uuid(value):
        return not isinstance(value, str) or str(UUID(value)) == value.lower()

    @formats.checks("date-time", raises=ValueError)
    def check_date(value):
        return not isinstance(value, str) or (
            "T" in value
            and datetime.fromisoformat(value.replace("Z", "+00:00")).tzinfo is not None
        )

    validator = Draft7Validator(STORE_SCHEMA, format_checker=formats)
    owner = cmdb_login("cmdb_owner")
    for code in ("BAL0001", "BAL0109"):
        documents = [
            checked(qa, channel("GET", f"{STORES}/{code}"), 200)
            for channel in owner.channels
        ]
        for payload in documents:
            require(
                validator.is_valid(payload),
                f"Struktur JSON toko {code} berbeda dari kontrak CMDB",
            )
            require(
                payload["store_code"] == code
                and payload["company_id"] == owner.company,
                "Respons mengacu pada toko atau perusahaan yang berbeda",
            )
            require(
                len(payload["pos"]) == 3
                and {row["pos_type"] for row in payload["pos"]} == POS_TYPES,
                "Fixture membutuhkan POS SS, C1, dan C2",
            )
            require(
                len(payload["accounts"]) == 4
                and {row["account_type"] for row in payload["accounts"]}
                == ACCOUNT_TYPES,
                "Relasi empat layanan merchant tidak lengkap",
            )
            require(
                len(payload["edc"]) == 3
                and {row["bank_name"] for row in payload["edc"]} == EDC_BANKS,
                "Relasi EDC BCA, MDR, dan BRI tidak lengkap",
            )
            require(
                all(row["connected_to"] in POS_TYPES for row in payload["edc"]),
                "Terminal EDC tidak konsisten dengan POS",
            )
            require(
                payload["digisign"]["tv_count"]
                == len(payload["digisign"]["tv_units"])
                == 2,
                "Digisign harus menyatakan dan memuat tepat dua unit TV pada fixture",
            )
            if code == "BAL0001":
                require(
                    payload["store_name"] == "CK MELASTI"
                    and payload["area_code"] == "CKU-BAL"
                    and payload["digisign"]["pc_model"] == "BMax",
                    "Identitas fixture CK MELASTI berbeda",
                )
        require(
            documents[0] == documents[1],
            f"REST dan BFF memberi data berbeda untuk {code}",
        )


def test_rbac_read_only_user_cannot_mutate_cmdb(qa, cmdb_login, require_profile):
    require_profile("cmdb_storage")
    owner = cmdb_login("cmdb_owner")
    operator = cmdb_login("cmdb_operator")
    require(
        owner.company == operator.company and owner.user != operator.user,
        "Operator fixture harus anggota perusahaan toko",
    )
    grants = fixture_query(
        qa,
        operator,
        """
        SELECT r.code, m.sub_code, p.can_view, p.can_create, p.can_update, p.can_delete, p.can_export
        FROM public.trx_user_company_role assigned JOIN public.dat_role r ON r.id = assigned.role_id
        JOIN public.trx_role_permission p ON p.role_id = r.id
        JOIN public.dat_sub_module m ON m.sub_module_id = p.sub_module_id
        WHERE assigned.company_id = %s AND assigned.user_id = %s AND assigned.is_active
          AND m.sub_code IN ('CMDB01','CMDB02','CMDB03','CMDB04') ORDER BY m.sub_code
    """,
        (UUID(operator.company), UUID(operator.user)),
    )
    require(
        grants
        == [
            ("OPERATOR", code, True, False, False, False, False)
            for code in ("CMDB01", "CMDB02")
        ],
        "Operator fixture harus memiliki hanya View untuk CMDB01 dan CMDB02",
    )

    candidate = f"QA-{uuid4().hex[:20].upper()}"
    for authorized, read_only in zip(owner.channels, operator.channels):
        before = checked(qa, authorized("GET", MELASTI), 200)
        visible = checked(qa, read_only("GET", MELASTI), 200)
        require(
            visible["store_code"] == "BAL0001"
            and before["digisign"]
            and visible["digisign"] is None,
            "CMDB02 View harus dapat membaca toko dan menyembunyikan bagian CMDB04",
        )
        qa.expect_status(read_only("GET", "cmdb/servers"), 200)
        qa.expect_status(authorized("GET", "cmdb/ipam"), 200)
        assert_denied(
            qa,
            read_only("GET", "cmdb/ipam"),
            403,
            {"permission_denied", "company_access_denied"},
        )
        assert_denied(
            qa,
            read_only(
                "POST",
                STORES,
                body={
                    "store_code": candidate,
                    "store_name": "Toko QA tertolak",
                    "area_id": before["area_id"],
                },
            ),
            403,
            {"permission_denied", "company_access_denied"},
        )
        assert_denied(
            qa,
            read_only("PUT", MELASTI, body={"store_name": "Nama QA tertolak"}),
            403,
            {"permission_denied", "company_access_denied"},
        )
        require(
            checked(qa, authorized("GET", MELASTI), 200) == before,
            "PUT tertolak mengubah data toko",
        )
        assert_denied(
            qa, authorized("GET", f"{STORES}/{candidate}"), 404, {"not_found"}
        )
