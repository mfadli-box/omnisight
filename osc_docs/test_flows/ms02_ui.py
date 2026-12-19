"""Uji UI dengan site lokal sementara dan REST simulasi. Tidak menyentuh data tenant."""

import os
from zipfile import ZipFile
from playwright.sync_api import sync_playwright, expect

origin = "http://127.0.0.1:" + str(int(os.environ["MS02_TEST_PORT"]))
slug = "11111111-1111-4111-8111-111111111111"


def check_archives(page):
    files = [dict(archive_id=slug, first_at="2026-12-18T00:00:00Z", last_at="2026-12-18T08:00:00Z",
                  created_at="2026-12-19T00:00:00Z", row_count=3, sha256="a" * 64)]

    def archive(route):
        if route.request.method == "DELETE":
            assert route.request.url.endswith("/" + slug)
            files.clear()
            route.fulfill(status=204)
        elif route.request.url.endswith("/download"):
            route.fulfill(body=b"PK", content_type="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet")
        else:
            route.fulfill(json=dict(items=files, total=len(files)))

    page.route("**/api/proxy/siem/blacklist-archives**", archive)
    page.goto(origin + "/gateway/nginx")
    expect(page.locator(".studio-section-heading.studio-dashboard-heading h1")).to_be_visible()
    page.get_by_role("tab", name="Arsip Blacklist").click()
    for width in (390, 1920):
        page.set_viewport_size({"width": width, "height": 920})
        page.get_by_role("button", name="Hapus", exact=True).click()
        page.get_by_role("button", name="Batal").click()
        assert files and page.evaluate("document.documentElement.scrollWidth <= innerWidth + 1")
    with page.expect_download() as download:
        page.get_by_role("button", name="Unduh", exact=True).click()
    assert download.value.suggested_filename == "blacklist-" + slug + ".xlsx"
    page.get_by_role("button", name="Hapus", exact=True).click()
    page.get_by_role("button", name="Hapus permanen").click()
    expect(page.get_by_text("Belum ada arsip blacklist.")).to_be_visible()
    assert not files
    print("PASS arsip blacklist")


def check_table_width(page):
    options = dict(can_create_company=False, can_update_company=False, can_create_area=False,
                   can_update_area=False, can_export=False)
    record = dict(company_id=slug, company_code="QA", company_name="Toko QA", hris_link=None,
                  is_active=True, created_at="2026-12-18T00:00:00Z", updated_at="2026-12-18T00:00:00Z")
    page.route("**/api/proxy/companies**", lambda route: route.fulfill(
        json=options if route.request.url.endswith("/options") else [record]))
    page.goto(origin + "/settings/companies")
    page.get_by_text("Toko QA", exact=True).wait_for()
    page.evaluate("document.fonts.ready")
    for width in (1920, 2560, 390):
        page.set_viewport_size({"width": width, "height": 1080})
        frame, header, row, overflow = page.locator("table").evaluate("""table => {
            const right = tr => tr.cells[tr.cells.length - 1].getBoundingClientRect().right
              - tr.cells[0].getBoundingClientRect().left;
            return [table.parentElement.clientWidth, right(table.tHead.rows[0]),
                right(table.tBodies[0].rows[0]), document.documentElement.scrollWidth - innerWidth];
        }""")
        print("DataTable", width, frame, header, row, flush=True)
        assert overflow <= 1 and abs(header - row) <= 1
        if width > 390:
            assert abs(row - frame) <= 1
        else:
            assert row > frame


def check_datatable(page, monitor):
    # Emoji keluarga terdiri dari beberapa code point dan dihitung sebagai satu karakter.
    prefix = "W" * 99 + "👨‍👩‍👧‍👦"
    monitor["name"] = prefix
    page.reload()
    cell = page.locator("tbody td").first
    expect(cell).to_have_text(prefix)
    expect(cell.locator("[tabindex]")).to_have_count(0)
    monitor["name"] += "Z"
    page.reload()
    preview = cell.locator("[aria-describedby], [tabindex]").first
    expect(preview).to_have_text(prefix + "…")
    assert page.locator("table :is(th,td)").evaluate_all(
        'cells => cells.every(c => getComputedStyle(c).whiteSpace === "nowrap")')
    frame = page.locator('div[role="region"]:has(> table)')
    assert frame.evaluate("""el => {
        el.scrollLeft = 70;
        return el.scrollLeft > 0 && document.documentElement.scrollWidth <= innerWidth + 1;
    }""")
    preview.focus()
    tooltip = page.get_by_role("tooltip")
    expect(tooltip).to_have_text(monitor["name"])
    expect(tooltip).to_be_in_viewport()
    assert tooltip.evaluate("el => el.getBoundingClientRect().right <= innerWidth && el.scrollWidth <= el.clientWidth")
    page.keyboard.press("Escape")
    expect(tooltip).to_have_count(0)
    page.mouse.move(0, 0)
    preview.hover()
    expect(tooltip).to_be_visible()
    page.mouse.move(0, 0)
    expect(tooltip).to_have_count(0)
    page.get_by_label("Cari semua data").fill("tanpa-hasil")
    expect(cell).to_have_text("Tidak ada data yang cocok.")
    page.get_by_label("Cari semua data").fill("Z")
    expect(cell).to_have_text(prefix + "…")
    for fmt in ("JSON", "CSV", "XLSX"):
        page.get_by_label("Export Data").click()
        with page.expect_download() as event:
            page.get_by_role("menuitem", name=fmt, exact=True).click()
        path = event.value.path()
        if fmt == "XLSX":
            with ZipFile(path) as archive:
                assert any(monitor["name"].encode() in archive.read(n) for n in archive.namelist())
        else:
            assert monitor["name"] in path.read_text()
    monitor["name"] = "Layanan dengan spasi dan baris baru\n" * 30
    page.reload()
    expect(preview).to_have_text(monitor["name"][:100] + "…")
    tops = preview.evaluate("el => Array.from(el.getClientRects(), rect => rect.top)")
    assert len(set(tops)) == 1, tops
    preview.tap()
    expect(tooltip).to_be_in_viewport()
    assert tooltip.text_content() == monitor["name"]
    page.touchscreen.tap(4, 4)
    expect(tooltip).to_have_count(0)
    print("PASS DataTable", page.viewport_size["width"])


def test_uptime(page):
    page.set_default_timeout(6000)
    response = page.request.get(origin + "/api/proxy/monitoring/status-page/" + slug)
    assert response.json() == {"name": "Kasir", "status": "UP"}
    page.goto(origin + "/status/" + slug)
    expect(page.get_by_text("Kasir")).to_be_visible()
    auth = page.request.post(origin + "/api/proxy/auth/login",
                             headers={"Origin": origin.replace("http:", "https:")},
                             data={"companyId": slug, "username": "fixture", "password": "fixture"})
    assert auth.ok, auth.status
    from area_access_ui import check_area_access
    check_area_access(page, origin, slug)
    from platform_hris_ui import check_hris
    check_hris(page, origin)
    check_archives(page)
    check_table_width(page)
    monitor = dict(monitor_id=slug, company_id=slug, name="Layanan uji", type="https",
                   target_url="https://example.test", interval_sec=60, timeout_sec=10, is_active=True)
    publication = None
    updates = []

    def mock(route):
        nonlocal publication
        path = route.request.url.split("?")[0]
        if path.endswith("/metrics"):
            return route.fulfill(json=dict(publication=publication, check_count=0, up_count=0, history=[]))
        if path.endswith("/publication"):
            body = route.request.post_data_json
            publication = dict(slug=slug, label=body["label"]) if body["publish"] else None
            return route.fulfill(json=publication or {})
        if route.request.method == "PUT":
            updates.append(route.request.post_data_json)
            return route.fulfill(json=monitor)
        if path.endswith("/alert-rules"):
            return route.fulfill(json={"items": [dict(rule_id=slug, monitor_id=slug)], "has_more": False})
        if path.endswith("/incidents"):
            return route.fulfill(json={"items": [dict(rule_id=slug, incident_id=slug, status="TRIGGERED",
                                                      triggered_at="2026-12-18T00:00:00Z")], "has_more": False})
        return route.fulfill(json={"items": [monitor], "total": 1})

    page.route("**/api/proxy/monitoring/**", mock)
    for width in (1366, 390):
        page.set_viewport_size({"width": width, "height": 860})
        page.goto(origin + "/monitoring/uptime")
        page.get_by_text("Layanan uji", exact=True).first.wait_for()
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth + 1")
        page.get_by_role("button", name="Tambah monitor").click()
        page.get_by_role("button", name="Simpan", exact=True).click()
        expect(page.locator('form [aria-invalid=true]')).to_have_count(2)
        page.keyboard.press("Escape")
        page.get_by_role("button", name="Ubah", exact=True).first.click()
        page.get_by_role("button", name="Simpan", exact=True).click()
        expect(page.get_by_role("dialog")).to_have_count(0)
        assert updates[-1] == {k: v for k, v in monitor.items() if not k.endswith("_id")}
        page.get_by_role("button", name="Detail", exact=True).first.click()
        expect(page.get_by_text("TRIGGERED")).to_be_visible()
        page.get_by_label("Nama publik").fill("Kasir")
        page.get_by_role("button", name="Terbitkan status").click()
        expect(page.get_by_text("Buka halaman publik")).to_have_attribute("href", "/status/" + slug)
        page.get_by_role("button", name="Cabut tautan").click()
        expect(page.get_by_text("Buka halaman publik")).to_have_count(0)
        print("PASS MS02", width)
        check_datatable(page, monitor)
        monitor["name"] = "Layanan uji"


    from ms03_ui import check_alerts
    check_alerts(page, origin, slug)
    from cmdb_ui import check_stores
    check_stores(page, origin, slug)

if __name__ == "__main__":
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch()
        test_uptime(browser.new_page(has_touch=True))
        browser.close()
