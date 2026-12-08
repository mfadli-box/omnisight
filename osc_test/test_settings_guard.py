"""Regresi isolasi tenant dan integritas Settings pada deployment QA sintetis."""

from contextlib import ExitStack
from types import SimpleNamespace
from uuid import uuid4

import pytest

from osc_docs.conftest import require, uuid_field

COMPANIES = "companies"
AREAS = "areas"
COMPANY_ADMIN = "settings_company_admin"
SUPERADMIN = "settings_superadmin"


@pytest.fixture
def settings_login(qa):
    base = qa.rest_base()
    with ExitStack() as cleanup:

        def login(profile, *, company=None):
            scope = company or qa.company(profile)
            credentials = {
                **qa.credentials(profile),
                "recovery_password": qa.value("recovery_password", profile),
            }
            response = qa.rest("login", scope, payload=credentials)
            session, claims = qa.expect_session(response, scope)
            access = session["access_token"]

            def logout():
                qa.expect_status(qa.rest("logout", scope, access=access), 204)

            cleanup.callback(logout)

            def request(method, path, *, tenant=scope, body=None, params=None):
                return qa.request(
                    method,
                    f"{base}/api/v1/{path}",
                    json=body,
                    params=params,
                    headers={
                        "Authorization": f"Bearer {access}",
                        "X-Company-ID": tenant,
                    },
                )

            return SimpleNamespace(company=scope, user=claims["sub"], request=request)

        yield login


def expect_error(qa, response, status, code):
    qa.expect_status(response, status)
    require(qa.json(response) == {"error": code}, "Format penolakan Settings berbeda")


def companies(qa, actor):
    response = actor.request("GET", COMPANIES, params={"include_inactive": "true"})
    qa.expect_status(response, 200)
    try:
        rows = response.json()
    except ValueError:
        pytest.fail("Daftar perusahaan bukan JSON", pytrace=False)
    require(
        isinstance(rows, list)
        and all(isinstance(row, dict) and "company_id" in row for row in rows),
        "Bentuk daftar perusahaan tidak valid",
    )
    return rows


def areas(qa, actor, code):
    response = actor.request("GET", AREAS, params={"code": code, "page_size": 25})
    qa.expect_status(response, 200)
    data = qa.json(response)
    rows = data.get("items")
    require(
        isinstance(rows, list)
        and data.get("total") == len(rows)
        and all(
            isinstance(row, dict) and row.get("company_id") == actor.company
            for row in rows
        ),
        "Hasil pencarian area tidak sesuai cakupan sesi",
    )
    return rows


def get_area(qa, actor, code):
    matches = [row for row in areas(qa, actor, code) if row.get("area_code") == code]
    require(len(matches) == 1, "Kontrol positif area fixture gagal")
    return matches[0]


def test_non_superadmin_cannot_create_company(qa, settings_login):
    admin = settings_login(COMPANY_ADMIN)
    platform = settings_login(SUPERADMIN)
    require(admin.user != platform.user, "Fixture memerlukan dua pengguna berbeda")
    options = admin.request("GET", f"{COMPANIES}/options")
    qa.expect_status(options, 200)
    capabilities = qa.json(options)
    require(
        capabilities.get("can_create_company") is False
        and capabilities.get("can_create_area") is True,
        "Company Admin harus dapat membuat area dan dibatasi pada mutasi perusahaan",
    )
    scoped = companies(qa, admin)
    require(
        [row["company_id"] for row in scoped] == [admin.company],
        "Daftar Company Admin harus terbatas pada perusahaan sesi",
    )

    code = f"QA-{uuid4().hex[:20].upper()}"
    body = {"company_code": code, "company_name": "Perusahaan pengujian Settings"}
    expect_error(
        qa, admin.request("POST", COMPANIES, body=body), 403, "permission_denied"
    )
    rows = companies(qa, platform)
    require(
        {admin.company, platform.company} <= {row["company_id"] for row in rows}
        and admin.company != platform.company,
        "Kontrol positif daftar lintas perusahaan Super Admin gagal",
    )
    require(
        all(row.get("company_code") != code for row in rows),
        "Perusahaan terbentuk setelah permintaan ditolak",
    )


def test_company_admin_cannot_mutate_other_company_areas(qa, settings_login):
    admin = settings_login(COMPANY_ADMIN)
    platform = settings_login(SUPERADMIN)
    require(admin.company != platform.company, "Fixture memerlukan dua tenant")
    area_code = qa.value("foreign_area_code", "settings_guard")
    target = get_area(qa, platform, area_code)
    target_id = uuid_field(target.get("area_id"), "area tenant B")
    snapshots = {row["company_id"]: row for row in companies(qa, platform)}
    require(platform.company in snapshots, "Perusahaan B fixture tidak tersedia")

    expect_error(
        qa,
        admin.request(
            "PUT",
            f"{COMPANIES}/{platform.company}",
            body={"company_name": "Perubahan lintas perusahaan"},
        ),
        403,
        "permission_denied",
    )
    expect_error(
        qa,
        admin.request(
            "PUT",
            f"{COMPANIES}/{platform.company}",
            tenant=platform.company,
            body={"company_name": "Perubahan lintas perusahaan"},
        ),
        403,
        "company_access_denied",
    )
    code = f"QA-{uuid4().hex[:20].upper()}"
    body = {"area_code": code, "area_name": "Area pengujian Settings"}
    expect_error(
        qa,
        admin.request("POST", AREAS, tenant=platform.company, body=body),
        403,
        "company_access_denied",
    )
    expect_error(
        qa,
        admin.request("POST", AREAS, body={**body, "company_id": platform.company}),
        422,
        "invalid_request",
    )
    expect_error(
        qa,
        admin.request("PUT", f"{AREAS}/{target_id}", body={"area_name": "Di luar tenant"}),
        404,
        "not_found",
    )
    updated = {row["company_id"]: row for row in companies(qa, platform)}
    require(
        updated.get(platform.company) == snapshots[platform.company]
        and get_area(qa, platform, area_code) == target,
        "Metadata perusahaan atau area B berubah setelah permintaan ditolak",
    )
    require(
        not areas(qa, admin, code) and not areas(qa, platform, code),
        "Area terbentuk setelah permintaan ditolak",
    )


def test_cannot_delete_area_with_linked_stores(qa, settings_login):
    platform = settings_login(SUPERADMIN, company=qa.company(COMPANY_ADMIN))
    area_code = qa.value("linked_area_code", "settings_guard")
    store_code = qa.value("linked_store_code", "settings_guard")
    area = get_area(qa, platform, area_code)
    area_id = uuid_field(area.get("area_id"), "area terkait toko")
    path = f"{AREAS}/{area_id}"

    def get_linked_store():
        result = platform.request("GET", f"cmdb/stores/{store_code}")
        qa.expect_status(result, 200)
        store = qa.json(result)
        require(
            store.get("company_id") == platform.company
            and store.get("area_id") == area_id
            and store.get("store_code") == store_code
            and store.get("status") in {"ONLINE", "MAINTENANCE"},
            "Toko fixture harus aktif dan terhubung ke area yang diuji",
        )
        return store

    before = get_linked_store()
    require(area.get("is_active") is True, "Area fixture harus aktif")
    expect_error(
        qa,
        platform.request("PUT", path, body={"is_active": False}),
        409,
        "conflict",
    )
    deletion = platform.request("DELETE", path)
    if deletion.status_code == 405:
        methods = {item.strip() for item in deletion.headers.get("Allow", "").split(",")}
        require(
            "PUT" in methods and "DELETE" not in methods,
            "Metode HTTP yang tersedia untuk area berbeda",
        )
    else:
        expect_error(qa, deletion, 409, "conflict")
    require(
        get_area(qa, platform, area_code) == area and get_linked_store() == before,
        "Area atau relasi toko berubah setelah mutasi ditolak",
    )
