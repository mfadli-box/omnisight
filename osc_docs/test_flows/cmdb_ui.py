"""Uji CMDB dengan data simulasi di lingkungan ms02_ui.sh."""

from playwright.sync_api import expect


def check_stores(page, origin, company):
    area = "22222222-2222-4222-8222-222222222222"
    store = dict(company_id=company, area_id=area, area_code="QA", area_name="Utara",
                 store_code="QA01", store_name="Toko Uji", status="ONLINE", ip_address=None,
                 phone_type=None, phone_number=None, phone_imei=None,
                 created_at="2026-12-18T00:00:00Z", updated_at="2026-12-18T00:00:00Z")
    changes = []

    def mock(route):
        path = route.request.url.split("?")[0]
        if path.endswith("/options"):
            return route.fulfill(json=dict(areas=[dict(id=area, code="QA", name="Utara")],
                                           can_create=True, can_update=True, can_export=True,
                                           can_export_digisign=False))
        if route.request.method == "POST":
            return route.fulfill(status=409, json={"error": "duplicate_store"})
        if route.request.method == "PUT":
            changes.append(route.request.post_data_json)
            return route.fulfill(json=store)
        if path.endswith("/QA01"):
            return route.fulfill(json=dict(store, pos=[], accounts=[], edc=[], digisign=None))
        route.fulfill(json=dict(items=[store], total=1, page=1, page_size=10))

    page.route("**/api/proxy/cmdb/**", mock)
    for width in (1366, 390):
        page.set_viewport_size({"width": width, "height": 850})
        page.goto(origin + "/cmdb/stores")
        page.get_by_role("button", name="Tambah toko").click()
        dialog = page.get_by_role("dialog")
        submit = dialog.get_by_role("button", name="Tambah toko")
        submit.click()
        invalid = dialog.locator('[aria-invalid="true"]')
        expect(invalid).to_have_count(3)
        assert invalid.evaluate_all("""nodes => nodes.every(node =>
            document.getElementById(node.getAttribute('aria-describedby'))?.textContent)""")
        dialog.get_by_label("Kode toko").fill("QA01")
        dialog.get_by_label("Nama toko").fill("Toko Uji")
        dialog.get_by_role("button", name="Area toko", exact=False).click()
        page.get_by_role("option", name="QA · Utara").click()
        submit.click()
        expect(dialog.get_by_text("Kode toko sudah digunakan.")).to_be_visible()
        expect(dialog.get_by_label("Kode toko")).to_have_attribute("aria-invalid", "true")
        dialog.get_by_role("button", name="Batal").click()
        page.get_by_role("button", name="Filter area Semua Area").click()
        expect(page.get_by_placeholder("Cari Nama…")).to_be_visible()
        page.get_by_role("option", name="QA · Utara").click()
        page.get_by_role("button", name="Tambah toko").click()
        expect(dialog.get_by_role("button", name="Area toko QA · Utara")).to_be_visible()
        dialog.get_by_role("button", name="Batal").click()
        page.get_by_role("button", name="Tindakan untuk QA01").click()
        page.get_by_role("menuitem", name="Edit toko").click()
        expect(dialog.get_by_label("Kode toko")).not_to_be_editable()
        dialog.get_by_label("Nama toko").fill("Toko Baru")
        dialog.get_by_role("button", name="Simpan perubahan").click()
        expect(dialog).to_have_count(0)
        assert changes[-1] == {"store_name": "Toko Baru"}
        page.get_by_role("button", name="Tutup notifikasi").click()
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth + 1")
        page.get_by_role("link", name="QA01").click()
        expect(page.get_by_role("tab")).to_have_count(5)
        page.get_by_role("tab", name="POS Kasir").click()
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth + 1")
        print("PASS CMDB", width)
