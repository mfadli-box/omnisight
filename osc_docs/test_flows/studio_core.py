"""Uji tampilan Studio Admin dengan akun CKU. Tidak mengirim perubahan data."""

import os
from pathlib import Path
import re
from playwright.sync_api import sync_playwright, expect


def check_layout(page, route):
    page.locator("h1").first.wait_for()
    page.evaluate("document.fonts.ready")
    overflow = page.evaluate("document.documentElement.scrollWidth - innerWidth")
    print(route, page.viewport_size["width"], "overflow", overflow, flush=True)
    assert overflow <= 1, route


def login_errors(page, origin):
    for path, count in [("/platform/login", 2), ("/login", 3)]:
        page.goto(origin + path)
        page.locator('form button[type="submit"]').click()
        expect(page.locator('[data-slot="field-error"]')).to_have_count(count)
        controls = page.locator('form [aria-invalid="true"]')
        expect(controls).to_have_count(count)
        assert controls.evaluate_all("""nodes => nodes.every(n =>
            document.getElementById(n.getAttribute('aria-describedby'))?.textContent)""")
        check_layout(page, path)


def check_tenant(page, origin):
    routes = ["dashboard", "telemetry", "settings/companies", "settings/areas",
              "settings/users", "settings/roles", "settings/audit-trail"]
    for width in (1366, 390):
        page.set_viewport_size({"width": width, "height": 860})
        page.emulate_media(color_scheme="dark" if width == 390 else "light")
        for route in routes:
            page.goto(f"{origin}/{route}")
            if route.startswith("settings/"):
                page.locator("table").first.wait_for()
            if route == "telemetry":
                page.locator("#telemetry-refresh").wait_for()
            check_layout(page, route)
            if width == 390:
                if route == "dashboard":
                    page.get_by_label("Buka navigasi").click()
                    page.get_by_role("dialog").wait_for()
                    page.keyboard.press("Escape")
                    if not page.locator("html.dark").count():
                        page.get_by_label("Ganti tema").first.click()
                    expect(page.locator("html")).to_have_class(re.compile(r"\bdark\b"))
                if route == "settings/companies":
                    edit = page.get_by_role("button", name=re.compile("^Edit "))
                    if edit.count():
                        edit.first.click()
                        page.get_by_role("dialog").get_by_role("switch").wait_for()
                        page.keyboard.press("Escape")
                        print("dialog edit company OK", flush=True)
            if route in ("settings/users", "settings/roles", "settings/areas"):
                add = page.get_by_role("button", name=re.compile("^Tambah", re.I))
                if add.count():
                    add.first.click()
                    dialog = page.get_by_role("dialog")
                    dialog.wait_for()
                    assert dialog.evaluate("node => node.scrollWidth <= node.clientWidth + 1"), route
                    toggle = dialog.get_by_role("switch")
                    if toggle.count():
                        before = toggle.first.get_attribute("aria-checked")
                        toggle.first.click()
                        expect(toggle.first).not_to_have_attribute("aria-checked", before)
                    if route == "settings/roles":
                        dialog.locator('button[type="submit"]').click()
                        dialog.locator('[data-slot="field-error"]').first.wait_for()
                    page.keyboard.press("Escape")
                    print("dialog", route, "OK", flush=True)
            if route == "settings/roles":
                menu = page.get_by_role("button", name=re.compile("Tindakan untuk"))
                if menu.count():
                    menu.first.click()
                    page.get_by_text(re.compile("matriks izin", re.I)).first.click()
                    page.get_by_role("dialog").get_by_role("checkbox").first.wait_for()
                    page.keyboard.press("Escape")
                    print("matrix OK", flush=True)
            if route == "settings/audit-trail":
                page.locator("#audit-module").select_option("MS01")
                page.get_by_role("button", name="Lihat perubahan").first.click()
                page.get_by_role("dialog").get_by_text("Kondisi baru").wait_for()
                page.keyboard.press("Escape")
                print("audit OK", flush=True)


def main():
    origin = "https://" + os.environ["OMNISIGHT_SITE_BIND_IP"] + ":36663"
    with sync_playwright() as pw:
        browser = pw.chromium.launch(args=["--ignore-certificate-errors-spki-list=" + os.environ["PIN"]])
        page = browser.new_page(viewport={"width": 390, "height": 844})
        page.set_default_timeout(10000)
        errors = []
        page.on("pageerror", lambda error: errors.append(error.name))
        login_errors(page, origin)
        status = page.evaluate("""async password => (await fetch('/api/proxy/auth/login', {
            method:'POST', headers:{'Content-Type':'application/json'},
            body:JSON.stringify({companyCode:'CKU',username:'cku.admin',password})
        })).status""", Path("osc_docs/secrets/cku_admin_password").read_text().strip())
        assert status == 200, status
        try:
            check_tenant(page, origin)
            assert not errors, errors
        finally:
            page.evaluate("fetch('/api/proxy/auth/logout',{method:'POST'}).then(r=>r.status)")
            browser.close()


if __name__ == "__main__":
    main()
