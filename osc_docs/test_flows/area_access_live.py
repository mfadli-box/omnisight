"""Uji baca CKU setelah migrasi SM04. Tidak menyimpan perubahan pengguna atau Store."""
import base64
import hashlib
import os
from pathlib import Path
import subprocess
from ipaddress import ip_address
from playwright.sync_api import expect, sync_playwright


def run():
    folder = Path(__file__).resolve().parents[1] / "secrets"
    origin = f"https://{ip_address(os.environ['OMNISIGHT_SITE_BIND_IP'])}:36663"
    pub = subprocess.check_output(["openssl", "x509", "-in", folder / "site_tls.crt",
                                   "-noout", "-pubkey"])
    der = subprocess.check_output(["openssl", "pkey", "-pubin", "-outform", "der"], input=pub)
    pin = base64.b64encode(hashlib.sha256(der).digest()).decode()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(args=["--ignore-certificate-errors-spki-list=" + pin])
        page = browser.new_page()
        page.set_default_timeout(12000)
        assert page.goto(origin + "/login").ok
        assert page.url.startswith(origin + "/")
        status = page.evaluate("""async password => (await fetch('/api/proxy/auth/login', {
            method:'POST', headers:{'Content-Type':'application/json'},
            body:JSON.stringify({companyCode:'CKU',username:'cku.admin',password})
        })).status""", (folder / "cku_admin_password").read_text().strip())
        assert status == 200, status
        try:
            def get(path, expected=200):
                status, body = page.evaluate("""async path => {
                    const response = await fetch('/api/proxy/' + path);
                    return [response.status, await response.json()];
                }""", path)
                assert status == expected, status
                return body

            options = get("users/options")
            assert options["can_view_area_access"] and options["can_manage_area_access"]
            actor = options["actor_id"]
            get(f"users/{actor}/area-access", 403)
            target = next(u for u in get("users")["items"] if u["user_id"] != actor)
            access = get("users/" + target["user_id"] + "/area-access")
            assert any(a["code"] == "CKU-HO" and a["all_stores"] for a in access)
            stores = get("cmdb/stores/options")
            assert all(stores[k] for k in ("can_create", "can_update", "can_export"))
            assert {a["id"] for a in stores["areas"]} == {a["id"] for a in options["areas"]}
            print("PASS SM04, self 403, AM05, areas", len(stores["areas"]), "stores", get("cmdb/stores")["total"])
            for width in (1366, 390):
                page.set_viewport_size({"width": width, "height": 850})
                page.goto(origin + "/settings/users")
                page.get_by_role("button", name="Tindakan untuk " + target["username"], exact=True).click()
                page.get_by_role("menuitem", name="Akses Area").click()
                dialog = page.get_by_role("dialog")
                expect(dialog.get_by_text("Semua Store Perusahaan")).to_be_visible()
                expect(dialog.get_by_role("button", name="Simpan Akses")).to_be_disabled()
                page.keyboard.press("Escape")
                page.goto(origin + "/cmdb/stores")
                page.get_by_role("button", name="Tambah toko").click()
                dialog.get_by_role("button", name="Area toko").click()
                expect(page.get_by_role("option", name="CKU-HO")).to_be_visible()
                page.keyboard.press("Escape")
                page.keyboard.press("Escape")
                page.goto(origin + "/settings/audit-trail")
                page.locator("#audit-module").select_option("SM04")
                print("PASS SM04, Store, Audit Trail", width)
        finally:
            logout = page.evaluate("fetch('/api/proxy/auth/logout',{method:'POST'}).then(r=>r.status)")
            browser.close()
            assert logout == 200, logout
            print("PASS logout")


if __name__ == "__main__":
    run()
