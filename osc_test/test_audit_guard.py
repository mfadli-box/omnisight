"""Regresi Audit Trail SM03 pada REST dan PostgreSQL fixture terisolasi."""

from contextlib import ExitStack, contextmanager
from dataclasses import dataclass, field
from datetime import datetime, timezone
from secrets import token_urlsafe
from time import monotonic, sleep
from uuid import uuid4

import pytest

from osc_docs.conftest import require, uuid_field


AUDIT = "audit-trail"
STORES = "cmdb/stores"
WORM_MESSAGE = "Audit trail records are immutable and cannot be updated or deleted"


@dataclass(frozen=True)
class Actor:
    company: str
    user: str
    token: str = field(repr=False)


class AuditFixture:
    def __init__(self, qa, cleanup):
        self.qa = qa
        self.cleanup = cleanup
        self.marker = f"omnisight-audit-qa/{uuid4().hex}"
        self.start = datetime.now(timezone.utc).isoformat()
        url = qa.value("rest_url").rstrip("/")
        self.base = url if url == "http://osc_rest:8080" else qa.rest_base()

    def request(self, method, path, expected, *, actor=None, company=None, body=None, params=None):
        headers = {"User-Agent": self.marker}
        if actor is not None:
            headers["Authorization"] = f"Bearer {actor.token}"
        if company is not None or actor is not None:
            headers["X-Company-ID"] = company if company is not None else actor.company
        response = self.qa.request(
            method, f"{self.base}/api/v1/{path}", headers=headers, json=body, params=params,
        )
        require(response.status_code == expected, f"{method} {path}: HTTP {expected} diharapkan, diperoleh {response.status_code}")
        return response

    def login(self, company, credentials):
        response = self.request("POST", "auth/login", 200, company=company, body={
            **credentials, "company_id": company,
        })
        data, claims = self.qa.expect_session(response, company)
        actor = Actor(company, claims["sub"], data["access_token"])
        self.cleanup.callback(self.request, "POST", "auth/logout", 204, actor=actor)
        return actor

    def configured_login(self, profile):
        credentials = self.qa.credentials(profile)
        credentials["recovery_password"] = self.qa.value("recovery_password", profile)
        return self.login(self.qa.company(profile), credentials)

    def call(self, actor, method, path, expected=200, *, body=None, params=None):
        response = self.request(method, path, expected, actor=actor, body=body, params=params)
        if expected != 204:
            return self.qa.json(response)

    def event(self, reader, *, action, module, user, resource, status):
        deadline = monotonic() + 10
        params = {
            "start_date": self.start, "action_type": action, "module_code": module,
            "user_id": user, "limit": 100,
        }
        while True:
            page = self.call(reader, "GET", AUDIT, params=params)
            items = page.get("items")
            require(isinstance(items, list), "Daftar audit tidak berisi items")
            require(all(row.get("company_id") == reader.company for row in items), "Daftar memuat tenant lain")
            for row in items:
                if (row.get("resource_id"), row.get("http_status"), row.get("user_agent")) == (
                    resource, status, self.marker,
                ):
                    require(row.get("action_type") == action and row.get("module_code") == module
                            and row.get("user_id") == user, "Atribut audit tidak cocok dengan transaksi")
                    return row
            if monotonic() >= deadline:
                pytest.fail(f"Worker belum menyimpan {module} {action} HTTP {status} untuk resource uji", pytrace=False)
            sleep(0.1)

    def detail(self, reader, row):
        log_id = uuid_field(row.get("log_id"), "audit.log_id")
        detail = self.call(reader, "GET", f"{AUDIT}/{log_id}")
        require(detail.get("log_id") == log_id and detail.get("company_id") == reader.company,
                "Identitas detail audit tidak sesuai")
        return detail

    def create_store(self, actor):
        code = f"QA{uuid4().hex[:12].upper()}"
        area = uuid_field(self.qa.value("area_id", "audit_admin_a"), "audit_admin_a.area_id")
        store = self.call(actor, "POST", STORES, 201, body={
            "area_id": area, "store_code": code, "store_name": "Toko audit QA",
            "status": "ONLINE", "ip_address": "192.0.2.45",
        })
        require(store.get("company_id") == actor.company and store.get("store_code") == code,
                "Kontrol positif pembuatan toko gagal")
        return code, area


@pytest.fixture
def audit(qa, require_profile):
    require_profile("audit_guard")
    with ExitStack() as cleanup:
        yield AuditFixture(qa, cleanup)


@contextmanager
def postgres(qa):
    try:
        import psycopg
    except ImportError:
        pytest.fail("Suite audit membutuhkan psycopg", pytrace=False)
    dsn = qa.value("owner_dsn", "audit_guard")
    try:
        with psycopg.connect(dsn, connect_timeout=5, options="-c statement_timeout=5000") as db:
            try:
                yield psycopg, db
            finally:
                db.rollback()
    except psycopg.Error as error:
        pytest.fail(f"Operasi fixture PostgreSQL gagal ({error.sqlstate or type(error).__name__})", pytrace=False)


def test_audit_log_immutability_update_delete_blocked(audit):
    company = audit.qa.company("audit_admin_a")
    log_id = uuid4()
    with postgres(audit.qa) as (psycopg, db):
        from psycopg import sql

        partition_oid, created_at = db.execute(
            """
            INSERT INTO public.log_audit_trail (log_id, company_id, action_type, module_code, resource_id)
            VALUES (%s, %s, 'CREATE', 'SM03', 'worm-qa')
            RETURNING tableoid, created_at
            """,
            (log_id, company),
        ).fetchone()
        partition = db.execute(
            "SELECT relname FROM pg_class WHERE oid = %s", (partition_oid,),
        ).fetchone()[0]
        require(partition.startswith("log_audit_trail_y"), "Kontrol positif partisi WORM gagal")
        required_trigger = db.execute(
            """
            SELECT EXISTS (SELECT FROM pg_trigger
                WHERE tgrelid = 'public.log_audit_trail'::regclass
                  AND tgname = 'trg_audit_log_immutability' AND tgenabled = 'A')
            """
        ).fetchone()[0]
        require(required_trigger, "Trigger WORM induk tidak aktif dalam semua mode")
        for relation in ("log_audit_trail", partition):
            for operation in (
                sql.SQL("UPDATE {} SET action_type = 'MODIFIED' WHERE log_id = %s AND created_at = %s"),
                sql.SQL("DELETE FROM {} WHERE log_id = %s AND created_at = %s"),
            ):
                with pytest.raises(psycopg.errors.RaiseException) as caught:
                    with db.transaction():
                        db.execute(operation.format(sql.Identifier("public", relation)), (log_id, created_at))
                require(caught.value.sqlstate == "P0001" and caught.value.diag.message_primary == WORM_MESSAGE,
                        "Perintah harus ditolak oleh trigger WORM")
                rows = db.execute(
                    "SELECT action_type, resource_id FROM public.log_audit_trail WHERE log_id = %s AND created_at = %s",
                    (log_id, created_at),
                ).fetchall()
                require(rows == [("CREATE", "worm-qa")], "Baris audit berubah setelah perintah ditolak")


def test_sensitive_transactions_logged_automatically(audit):
    admin = audit.configured_login("audit_admin_a")
    role = audit.call(admin, "POST", "roles", 201, body={
        "role_code": f"QA_AUDIT_{uuid4().hex}", "role_name": "Peran audit QA",
    })
    role_id = uuid_field(role.get("role_id"), "role_id")
    audit.cleanup.callback(audit.call, admin, "DELETE", f"roles/{role_id}", 204)

    options = audit.call(admin, "GET", "roles/options")
    section = next((item["id"] for group in options["modules"] for item in group["submodules"]
                    if item["code"] == "SM01"), None)
    permission = {
        "sub_module_id": uuid_field(section, "SM01"),
        "can_view": True, "can_create": False, "can_update": False,
        "can_delete": False, "can_export": False,
    }
    audit.request("PUT", f"roles/{role_id}/permissions", 200, actor=admin, body={"permissions": [permission]})
    username = f"qa_audit_{uuid4().hex}"
    password = token_urlsafe(32)
    user = audit.call(admin, "POST", "users", 201, body={
        "username": username, "full_name": "Pengguna audit QA", "password": password,
        "role_assignments": [{"company_id": admin.company, "role_id": role_id}],
    })
    user_id = uuid_field(user.get("user_id"), "user_id")
    audit.cleanup.callback(audit.call, admin, "DELETE", f"users/{user_id}", 204)
    member = audit.login(admin.company, {"username": username, "password": password})
    require(member.user == user_id, "Sesi login bukan pengguna yang baru dibuat")
    audit.request("POST", "users", 403, actor=member, body={})
    audit.request("GET", AUDIT, 403, actor=member)

    code, _ = audit.create_store(admin)
    audit.call(admin, "PUT", f"{STORES}/{code}", body={"status": "MAINTENANCE"})
    for action, module, actor, resource, status in (
        ("CREATE", "SM02", admin.user, role_id, 201),
        ("UPDATE", "SM02", admin.user, role_id, 200),
        ("CREATE", "SM01", admin.user, user_id, 201),
        ("LOGIN", "SM03", member.user, "/api/v1/auth/login", 200),
        ("CREATE", "SM01", member.user, "/api/v1/users", 403),
        ("CREATE", "AM05", admin.user, code, 201),
        ("UPDATE", "AM05", admin.user, code, 200),
    ):
        row = audit.event(admin, action=action, module=module, user=actor, resource=resource, status=status)
        detail = audit.detail(admin, row)
        require(password not in repr(detail) and member.token not in repr(detail),
                "Detail audit memuat kredensial fixture")
        if (action, module) == ("UPDATE", "SM02"):
            require(detail.get("old_state") == {"permissions": []}
                    and detail.get("new_state") == {"permissions": [permission]},
                    "Snapshot matriks RBAC tidak sesuai perubahan")
        if action == "LOGIN":
            require(detail.get("old_state") is None and detail.get("new_state") is None,
                    "Login harus mencatat metadata tanpa snapshot kredensial")


def test_cross_tenant_audit_log_isolation(audit):
    first = audit.configured_login("audit_admin_a")
    second = audit.configured_login("audit_admin_b")
    require(first.company != second.company and first.user != second.user,
            "Fixture membutuhkan dua pengguna dan dua perusahaan berbeda")
    for owner, other in ((first, second), (second, first)):
        own = audit.event(owner, action="LOGIN", module="SM03", user=owner.user,
                          resource="/api/v1/auth/login", status=200)
        foreign = audit.event(other, action="LOGIN", module="SM03", user=other.user,
                              resource="/api/v1/auth/login", status=200)
        require(audit.detail(owner, own).get("user_id") == owner.user, "Kontrol positif detail tenant gagal")
        audit.request("GET", f"{AUDIT}/{foreign['log_id']}", 404, actor=owner)
        audit.request("GET", AUDIT, 403, actor=owner, company=other.company)
        audit.request("GET", AUDIT, 403, actor=owner, params={"company_id": other.company})
        rows = audit.call(owner, "GET", AUDIT, params={"user_id": other.user})
        require(rows.get("items") == [] and rows.get("total") == 0,
                "Filter aktor tenant lain mengungkap rekaman atau total")
    audit.request("GET", AUDIT, 401, company=first.company)


def test_json_delta_diff_accuracy(audit):
    admin = audit.configured_login("audit_admin_a")
    code, area = audit.create_store(admin)
    audit.call(admin, "PUT", f"{STORES}/{code}", body={"ip_address": None, "status": "MAINTENANCE"})
    current = audit.call(admin, "GET", f"{STORES}/{code}")
    require(current.get("status") == "MAINTENANCE" and current.get("ip_address") is None,
            "Transaksi kontrol tidak menyimpan perubahan")
    row = audit.event(admin, action="UPDATE", module="AM05", user=admin.user, resource=code, status=200)
    detail = audit.detail(admin, row)
    before = {"area_id": area, "store_name": "Toko audit QA", "ip_address": "192.0.2.45", "status": "ONLINE"}
    after = {**before, "ip_address": None, "status": "MAINTENANCE"}
    require(row.get("old_state") == detail.get("old_state") == before
            and row.get("new_state") == detail.get("new_state") == after, "Snapshot toko tidak presisi")
    require(detail.get("diff") == [
        {"path": "/ip_address", "old_value": "192.0.2.45", "new_value": None},
        {"path": "/status", "old_value": "ONLINE", "new_value": "MAINTENANCE"},
    ], "Delta harus mencatat tepat dua perubahan termasuk null eksplisit")
