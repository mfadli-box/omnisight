"""Regresi kebijakan RBAC untuk deployment QA dengan identitas sintetis."""

from contextlib import ExitStack
from secrets import token_urlsafe
from types import SimpleNamespace
from urllib.parse import urlsplit
from uuid import uuid4

import pytest
import requests

from osc_docs.conftest import OmniSightQA, https_endpoint, require, uuid_field


@pytest.fixture
def rbac(qa, require_profile):
    require_profile("rbac_admin")
    company = qa.company("rbac_admin")
    base = qa.rest_base()
    bff_base = https_endpoint(qa.value("bff_url"), "bff_url").rstrip("/")
    url = urlsplit(bff_base)
    origin = f"{url.scheme}://{url.netloc}"

    def request(method, path, *, token=None, scope=company, body=None):
        headers = {"X-Company-ID": scope} if scope is not None else {}
        if token is not None:
            headers["Authorization"] = f"Bearer {token}"
        return qa.request(method, f"{base}/api/v1/{path}", headers=headers, json=body)

    def expect(response, status, label, *, error=None):
        require(response.status_code == status, f"{label}: HTTP {status} diharapkan, diterima {response.status_code}")
        if error is not None:
            require(qa.json(response) == {"error": error}, f"{label}: bentuk penolakan berbeda")
        return response

    with requests.Session() as session, ExitStack() as cleanup:
        session.trust_env = False
        session.verify = qa.session.verify
        bff_qa = OmniSightQA(qa.config, session)

        def proxy(method, path, *, scope=company, body=None):
            headers = {"Origin": origin}
            if scope is not None:
                headers["X-Company-ID"] = scope
            return bff_qa.request(method, f"{bff_base}/api/proxy/{path}", headers=headers, json=body)

        def rest_login(scope, credentials):
            data, claims = qa.expect_session(qa.rest("login", scope, payload=credentials), scope)
            access = data["access_token"]

            def logout():
                expect(qa.rest("logout", scope, access=access), 204, "Logout REST fixture")

            cleanup.callback(logout)
            return access, claims

        def configured_login(profile):
            return rest_login(qa.company(profile), {
                **qa.credentials(profile),
                "recovery_password": qa.value("recovery_password", profile),
            })

        admin_token, _ = configured_login("rbac_admin")

        def admin(method, path, *, body=None):
            return request(method, path, token=admin_token, body=body)

        def local_role():
            response = admin("POST", "roles", body={
                "role_code": f"QA_{uuid4().hex}", "role_name": "Role pengujian RBAC",
            })
            role = qa.json(expect(response, 201, "Buat role fixture"))
            require(role.get("company_id") == company, "Role fixture harus lokal")
            role_id = uuid_field(role.get("role_id"), "role fixture")

            def remove_role():
                expect(admin("DELETE", f"roles/{role_id}"), 204, "Hapus role fixture")

            cleanup.callback(remove_role)
            return role_id

        options = qa.json(expect(admin("GET", "roles/options"), 200, "Katalog SM02"))
        modules = {
            sub["code"]: sub["id"]
            for group in options["modules"] if group["code"] == "SM"
            for sub in group["submodules"]
        }
        require({"SM01", "SM02"} <= modules.keys(), "Katalog fixture perlu SM01 dan SM02")

        def grants(role_id, *sections, export=()):
            matrix = [
                {
                    "sub_module_id": modules[section], "can_view": True,
                    "can_create": False, "can_update": False, "can_delete": False,
                    "can_export": section in export,
                }
                for section in sections
            ]
            response = admin("PUT", f"roles/{role_id}/permissions", body={"permissions": matrix})
            expect(response, 200, "Simpan matriks fixture")

        def actor(role_id):
            username = f"qa_rbac_{uuid4().hex}"
            recovery = token_urlsafe(24)
            response = admin("POST", "users", body={
                "username": username, "full_name": "Pengguna pengujian RBAC", "password": recovery,
                "role_assignments": [{"company_id": company, "role_id": role_id}],
            })
            user = qa.json(expect(response, 201, "Buat pengguna fixture"))
            user_id = uuid_field(user.get("user_id"), "pengguna fixture")

            def remove_user():
                expect(admin("DELETE", f"users/{user_id}"), 204, "Lepas pengguna fixture")

            cleanup.callback(remove_user)
            require(
                user.get("role_assignments") == [{"company_id": company, "role_id": role_id}],
                "Pengguna fixture harus memiliki tepat satu penugasan di tenant A",
            )
            credentials = {"username": username, "password": recovery, "recovery_password": recovery}
            access, claims = rest_login(company, credentials)
            require(claims["sub"] == user_id, "Sesi tidak memakai pengguna fixture")
            bff_qa.expect_encrypted_session(bff_qa.bff("login", {"companyId": company, **credentials}))

            def bff_logout():
                expect(bff_qa.bff("logout", {}), 200, "Logout BFF fixture")

            cleanup.callback(bff_logout)

            def rest(method, path, **kwargs):
                return request(method, path, token=access, **kwargs)

            return rest, proxy

        yield SimpleNamespace(
            company=company, request=request, expect=expect, admin=admin,
            local_role=local_role, grants=grants, actor=actor, login=configured_login,
        )


def test_unauthorized_submodule_access(rbac):
    expect = rbac.expect
    role = rbac.local_role()
    rbac.grants(role, "SM01")
    for client, error in zip(rbac.actor(role), ("permission_denied", "company_access_denied")):
        expect(client("GET", "users"), 200, "Kontrol positif SM01 View")
        expect(client("GET", "roles"), 403, "SM02 tanpa izin", error=error)
        expect(client("GET", f"roles/{role}/permissions"), 403, "Matriks SM02 tanpa izin", error=error)


def test_privilege_escalation_attempt(rbac):
    expect, admin = rbac.expect, rbac.admin
    roles = expect(admin("GET", "roles"), 200, "Katalog role awal").json()
    operators = [role for role in roles if role["role_code"] == "OPERATOR" and role["company_id"] is None]
    require(len(operators) == 1, "Fixture memerlukan role global OPERATOR")
    operator_id = uuid_field(operators[0]["role_id"], "OPERATOR")
    target = rbac.local_role()
    rbac.grants(target, "SM01")
    path = f"roles/{target}/permissions"
    before = expect(admin("GET", path), 200, "Matriks awal").json()
    username = f"qa_denied_{uuid4().hex}"
    for client, error in zip(rbac.actor(operator_id), ("permission_denied", "company_access_denied")):
        expect(client("GET", "protected/context"), 200, "Sesi OPERATOR aktif")
        body = {
            "username": username, "full_name": "Pengguna uji tertolak",
            "role_assignments": [{"company_id": rbac.company, "role_id": operator_id}],
        }
        expect(client("POST", "users", body=body), 403, "OPERATOR membuat akun", error=error)
        expect(client("PUT", path, body={"permissions": []}), 403, "OPERATOR mengubah matriks", error=error)

    users = expect(admin("GET", f"users?q={username}"), 200, "Periksa hasil penolakan").json()
    require(users["total"] == 0, "Request tertolak menghasilkan akun")
    require(expect(admin("GET", path), 200, "Matriks akhir").json() == before, "Request tertolak mengubah matriks")


def test_cross_tenant_company_header_spoofing(rbac, qa, require_profile):
    request, expect = rbac.request, rbac.expect
    require_profile("rbac_other_admin")
    other = qa.company("rbac_other_admin")
    require(rbac.company != other, "Fixture harus memiliki dua perusahaan berbeda")
    other_token, _ = rbac.login("rbac_other_admin")
    expect(request("GET", "users", token=other_token, scope=other), 200, "Kontrol positif tenant B")
    expect(request("GET", "users"), 401, "REST tanpa JWT", error="authentication_failed")
    role = rbac.local_role()
    rbac.grants(role, "SM01")
    rest, bff = rbac.actor(role)
    expect(rest("GET", "users", scope=None), 403, "REST tanpa header company", error="company_access_denied")
    expect(rest("GET", "users", scope="invalid"), 403, "Format header company", error="company_access_denied")
    for client in (rest, bff):
        expect(client("GET", "users"), 200, "Kontrol positif tenant A")
        expect(client("GET", "users", scope=other), 403, "Konteks tenant B dari sesi A", error="company_access_denied")
        expect(client("GET", "users"), 200, "Sesi A tetap aktif")


def test_granular_action_permission_enforcement(rbac, qa):
    expect = rbac.expect
    role = rbac.local_role()
    target = rbac.local_role()
    rbac.grants(role, "SM01", "SM02")
    clients = rbac.actor(role)
    for client, error in zip(clients, ("permission_denied", "company_access_denied")):
        expect(client("GET", "users"), 200, "SM01 View diizinkan")
        expect(client("GET", f"roles/{role}/permissions"), 200, "SM02 View diizinkan")
        for path in ("users/options", "roles/options"):
            data = qa.json(expect(client("GET", path), 200, path))
            require(data.get("can_export") is False, f"{path}: ekspor terlihat aktif tanpa izin")

        body = {"role_code": f"QA_DENIED_{uuid4().hex}", "role_name": "Role uji tertolak"}
        expect(client("POST", "roles", body=body), 403, "Create tanpa izin", error=error)
        expect(client("PUT", f"roles/{target}", body=body), 403, "Update tanpa izin", error=error)
        expect(client("DELETE", f"roles/{target}"), 403, "Delete tanpa izin", error=error)

    rbac.grants(role, "SM01", "SM02", export=("SM02",))
    for client in clients:
        for path, exported in (("users/options", False), ("roles/options", True)):
            data = qa.json(expect(client("GET", path), 200, path))
            require(data.get("can_export") is exported, f"{path}: flag ekspor tidak sesuai submodul")


def test_dynamic_role_permission_revocation(rbac):
    expect = rbac.expect
    role = rbac.local_role()
    rbac.grants(role, "SM01", "SM02")
    clients = rbac.actor(role)
    for client in clients:
        expect(client("GET", "users"), 200, "View SM01 sebelum pencabutan")

    rbac.grants(role, "SM02")
    for client, error in zip(clients, ("permission_denied", "company_access_denied")):
        expect(client("GET", "users"), 403, "Request berikutnya setelah pencabutan", error=error)
        expect(client("GET", "roles"), 200, "Sesi dan izin SM02 tetap berlaku")

    rbac.grants(role, "SM01", "SM02")
    for client in clients:
        expect(client("GET", "users"), 200, "Izin pulih dalam sesi yang sama")
