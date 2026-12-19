"""Regresi dialog SM04 dengan REST simulasi melalui ms02_ui.sh."""
from playwright.sync_api import expect


def check_area_access(page, origin, company):
    target = "22222222-2222-4222-8222-222222222222"
    ho = "33333333-3333-4333-8333-333333333333"
    branch = "44444444-4444-4444-8444-444444444444"
    user = dict(user_id=target, username="qa.area", full_name="Petugas", email=None,
                is_hris_user=False, primary_company_id=None, primary_area_id=None, status="ACTIVE",
                created_at="2026-12-18T00:00:00Z", role_assignments=[])
    changes = []

    def mock(route):
        path = route.request.url.split("?")[0]
        if path.endswith("/options"):
            return route.fulfill(json=dict(actor_id=company, areas=[], roles=[], can_update=False,
                                           can_create=False, can_export=False, can_view_area_access=True,
                                           can_manage_area_access=True))
        if path.endswith("/area-access"):
            if route.request.method == "PATCH":
                assert route.request.headers["x-company-id"] == company
                changes.append(route.request.post_data_json)
                return route.fulfill(status=204)
            return route.fulfill(json=[
                dict(id=ho, code="QA-HO", name="Pusat", active=True, assigned=False, all_stores=True),
                dict(id=branch, code="CAB", name="Cabang", active=True, assigned=True, all_stores=False)])
        route.fulfill(json=dict(items=[user, dict(user, user_id=company, username="qa.self")],
                                total=2, page=1, page_size=10))

    page.route("**/api/proxy/users**", mock)
    for width in (1366, 390):
        page.set_viewport_size({"width": width, "height": 850})
        page.goto(origin + "/settings/users")
        page.get_by_role("button", name="Tindakan untuk qa.area").click()
        expect(page.get_by_role("button", name="Tindakan untuk qa.self")).to_have_count(0)
        page.get_by_role("menuitem", name="Akses Area").click()
        dialog = page.get_by_role("dialog")
        expect(dialog.get_by_text("Semua Store Perusahaan")).to_be_visible()
        save = dialog.get_by_role("button", name="Simpan Akses")
        expect(save).to_be_disabled()
        dialog.get_by_role("checkbox", name="QA-HO").click()
        dialog.get_by_label("Cari Area").fill("Cabang")
        dialog.get_by_role("checkbox", name="CAB").click()
        expect(dialog.get_by_text("Tambah akses ke QA-HO.")).to_be_visible()
        assert dialog.evaluate("e => e.scrollWidth <= e.clientWidth + 1")
        save.click()
        expect(dialog).to_have_count(0)
        assert changes[-1] == {"add": [ho], "remove": [branch]}
        print("PASS SM04", width)
