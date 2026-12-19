"""Uji unduhan MS01 CKU. Intersepsi penerbitan di browser agar tidak mengubah kunci."""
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
        assert page.evaluate("fetch('/api/proxy/telemetry/installers/windows').then(r => r.status)") == 401
        assert page.url.startswith(origin + "/")
        status = page.evaluate("""async password => (await fetch('/api/proxy/auth/login', {
            method:'POST', headers:{'Content-Type':'application/json'},
            body:JSON.stringify({companyCode:'CKU',username:'cku.admin',password})
        })).status""", (folder / "cku_admin_password").read_text().strip())
        assert status == 200, status
        try:
            issued = []

            def simulate(route):
                req = route.request
                if req.method == "GET":
                    route.continue_()
                    return
                if req.method == "DELETE":
                    issued.append((req.url, "DELETE"))
                    route.fulfill(status=204)
                    return
                if req.method != "POST":
                    route.abort()
                    return
                issued.append((req.url, req.post_data_json))
                if req.url.endswith("/endpoint-plan"):
                    route.fulfill(status=204)
                    return
                route.fulfill(status=200, content_type="application/octet-stream", body="0" * 64)

            page.route("**/api/proxy/telemetry/agents**", simulate)
            for width in (1366, 390):
                page.set_viewport_size({"width": width, "height": 850})
                page.goto(origin + "/telemetry")
                expect(page.get_by_role("heading", name="Antrean Terakhir Dilaporkan")).to_be_visible()
                expect(page.get_by_role("heading", name="Sinkronisasi Terakhir")).to_be_visible()
                agents = page.evaluate("""async () => (await (await fetch(
                    '/api/proxy/telemetry/latest')).json()).agents""")
                assert any(a.get("queue_depth") == 0 and a.get("last_sync_at") for a in agents), "Agen A3.2 belum sinkron"
                print("PASS indikator antrean dan waktu sinkronisasi", width)
                page.get_by_role("button", name="Daftarkan Agen", exact=True).click()
                dialog = page.get_by_role("dialog")
                dialog.locator(".select-search-trigger").click()
                page.get_by_role("option", name="172.27.22.103").click()
                field = dialog.get_by_label("ID Agen")
                field.fill("invalid.agent")
                button = dialog.get_by_role("button", name="Daftarkan Dan Unduh Kunci")
                expect(button).to_be_disabled()
                field.fill("qa-ui")
                with page.expect_download() as event:
                    button.click()
                assert event.value.suggested_filename == "hmac_key"
                assert event.value.path().read_bytes() == b"0" * 64
                assert issued[-1][1]["agent_id"] == "qa-ui"
                page.locator(".telemetry-controls .select-search-trigger").click()
                windows = next(a for a in agents if a["agent_id"] == "SVR-022103")
                page.locator('[role="option"][data-value="option:SVR-022103"]').click()
                if windows.get("queue_depth") is None:
                    expect(page.get_by_text("Belum tersedia", exact=True).first).to_be_visible()
                page.get_by_role("button", name="Rotasi Kunci", exact=True).click()
                expect(dialog.get_by_label("ID Agen")).to_have_value("SVR-022103")
                with page.expect_download() as event:
                    dialog.get_by_role("button", name="Rotasi Dan Unduh Kunci").click()
                assert event.value.path().read_bytes() == b"0" * 64
                assert issued[-1][0].endswith("/SVR-022103/rotate")
                assert issued[-1][1] == {"server_id": issued[-2][1]["server_id"]}
                print("PASS unduhan simulasi dan rotasi", width)
                page.get_by_role("button", name="Nonaktifkan Agen", exact=True).click()
                dialog.get_by_role("button", name="Cabut Kredensial").click()
                expect(dialog).not_to_be_visible()
                assert issued[-1][0].endswith("/SVR-022103") and issued[-1][1] == "DELETE"
                print("PASS simulasi konfirmasi pencabutan", width)
                page.get_by_role("button", name="Manajemen Agen", exact=True).click()
                expect(page.get_by_role("heading", name="Daftar Agen", exact=True)).to_be_visible()
                expect(page.get_by_text(windows["agent_info"]["version"], exact=True).first).to_be_visible()
                expect(page.get_by_role("heading", name="Detail Agen · SVR-022103")).to_be_visible()
                expect(page.get_by_text("Perubahan Endpoint", exact=True).first).to_be_visible()
                assert isinstance(windows["delivery_age_seconds"], int)
                expect(page.get_by_role("heading", name="Kesehatan Pengiriman")).to_be_visible()
                expect(page.get_by_role("heading", name="Sinkronisasi Waktu")).to_be_visible()
                if windows["agent_info"]["version"] == "A3.5":
                    expect(page.get_by_text("A3.6 · Upgrade Tersedia", exact=True)).to_be_visible()
                toggle = page.get_by_role("button", name="Perpindahan Endpoint")
                toggle.click()
                expect(toggle).to_have_attribute("aria-pressed", "true")
                if toggle.inner_text().endswith("(0)"):
                    expect(page.get_by_text("Perubahan Endpoint", exact=True)).to_have_count(0)
                toggle.click()
                print("PASS umur laporan, versi, indikator waktu dan filter perpindahan", width)
                panels = page.locator(".agent-panel")
                expect(panels).to_have_count(2)
                assert panels.evaluate_all("""els => els.every(el => {
                  const css = getComputedStyle(el);
                  return ['Top','Bottom','Left','Right'].every(side => parseFloat(css['padding'+side]) >= 16);
                })""")
                if windows["status"] == "OFFLINE" and not windows.get("uninstalled") and windows.get("credential_active"):
                    notice = page.get_by_text("Agen offline.", exact=False)
                    expect(notice).to_have_count(1)
                    expect(notice).to_have_css("text-align", "center")
                    assert notice.evaluate("""el => {
                      const [list, detail] = document.querySelectorAll('.agent-panel');
                      const rect = el.getBoundingClientRect();
                      return list.getBoundingClientRect().bottom < rect.top && rect.bottom < detail.getBoundingClientRect().top;
                    }""")
                    print("PASS posisi pesan offline", width)
                for platform in ("Windows", "Linux"):
                    with page.expect_download() as package:
                        page.get_by_role("button", name=f"Unduh {platform} x64").click()
                    name = f"NorthAxisAgent-A3.6-Setup-{platform}-x64.zip"
                    assert package.value.suggested_filename == name
                    assert package.value.path().read_bytes() == (folder.parents[1] / "osc_site/installers" / name).read_bytes()
                print("PASS padding panel dan unduhan paket", width)
                assert isinstance(windows["clock_offset_seconds"], int)
                page.get_by_role("button", name="Atur Endpoint").click()
                primary = dialog.get_by_label("Endpoint Utama")
                secondary = dialog.get_by_label("Endpoint Cadangan", exact=False)
                submit = dialog.get_by_role("button", name="Simpan Rencana")
                primary.fill("http://invalid.example.test")
                expect(submit).to_be_disabled()
                primary.fill("https://primary.example.test")
                secondary.fill("https://primary.example.test:443")
                expect(submit).to_be_disabled()
                secondary.fill("https://backup.example.test:8443")
                expect(submit).to_be_enabled()
                submit.click()
                expect(dialog).not_to_be_visible()
                assert issued[-1][0].endswith("/SVR-022103/endpoint-plan")
                assert issued[-1][1] == {"primary": "https://primary.example.test", "secondary": "https://backup.example.test:8443"}
                page.get_by_role("button", name="omnisight-vm", exact=True).first.click()
                expect(page.get_by_role("heading", name="Detail Agen · omnisight-vm")).to_be_visible()
                expect(page.get_by_text("Versi Pertama Terlihat", exact=True).first).to_be_visible()
                assert page.evaluate("document.documentElement.scrollWidth <= window.innerWidth")
                page.get_by_role("button", name="Lihat Metrik", exact=True).click()
                endpoint = page.get_by_text("Endpoint aktif", exact=True).locator("..")
                expect(endpoint).to_have_css("padding-top", "12px")
                expect(endpoint).to_have_css("padding-bottom", "12px")
                print("PASS padding Endpoint aktif", width)
                print("PASS versi, jam, riwayat dan rencana simulasi", width)
            # Respons lokal untuk menguji batas tanpa menghentikan layanan CKU.
            age = 150
            fixture_version = "A3.10"
            active, removed = True, False
            def delayed(route):
                data = {"agents": agents, "samples": []}
                for item in data["agents"]:
                    if item["agent_id"] == "SVR-022103":
                        item.update(delivery_age_seconds=age, status="ONLINE" if age <= 300 else "OFFLINE",
                                    credential_active=active, uninstalled=removed, clock_offset_seconds=-10)
                        item["agent_info"]["version"] = fixture_version
                route.fulfill(status=200, json=data)

            def transitions(route):
                data = {"plan": None}
                data["events"] = [{
                    "action_type": "AGENT_ENDPOINT_CHANGED", "created_at": "2026-12-19T03:00:00Z",
                    "previous_role": "primary", "role": "secondary",
                    "previous_origin": "https://main.example", "origin": "https://backup.example",
                }]
                route.fulfill(status=200, json=data)

            page.route("**/api/proxy/telemetry/latest**", delayed)
            page.route("**/api/proxy/telemetry/agents/SVR-022103/history", transitions)
            page.reload()
            page.get_by_role("button", name="Manajemen Agen", exact=True).click()
            page.get_by_role("button", name="SVR-022103", exact=True).first.click()
            detail = page.locator(".agent-panel").last
            expect(detail.get_by_text("Normal", exact=True)).to_be_visible()
            expect(detail.get_by_text("A3.6 · Lebih Baru", exact=True)).to_be_visible()
            expect(detail.get_by_text("Perlu Diperiksa", exact=True)).to_be_visible()
            detail.get_by_role("button", name="Perpindahan Endpoint (1)").click()
            expect(detail.get_by_text("Utama · https://main.example → Cadangan · https://backup.example", exact=True)).to_be_visible()
            fixture_version = "A3.6"
            age = 151
            page.get_by_role("button", name="Muat Ulang", exact=True).click()
            expect(detail.get_by_text("Terlambat", exact=True)).to_be_visible()
            detail.get_by_text("Diagnostik Lokal", exact=True).click()
            expect(detail.get_by_text(r".\Setup-Agent.ps1 -Mode Diagnose", exact=True)).to_be_visible()
            print("PASS panduan diagnostik Windows")
            print("PASS simulasi 150/151 detik, -10 detik, versi A3.10 dan perpindahan endpoint")
            refresh = page.get_by_role("button", name="Muat Ulang", exact=True)
            age = 301
            refresh.click()
            notice = page.get_by_text("Agen offline.", exact=False)
            expect(notice).to_have_count(1)
            expect(notice).to_have_css("text-align", "center")
            assert notice.evaluate("""el => {
                const [list, detail] = document.querySelectorAll('.agent-panel');
                const rect = el.getBoundingClientRect();
                return list.getBoundingClientRect().bottom < rect.top && rect.bottom < detail.getBoundingClientRect().top;
            }""")
            removed = True
            refresh.click()
            expect(page.get_by_text("Layanan telah dihapus", exact=False)).to_be_visible()
            expect(notice).to_have_count(0)
            active = False
            refresh.click()
            expect(page.get_by_text("Kredensial agen tidak aktif.", exact=False)).to_be_visible()
            expect(page.get_by_role("button", name="Nonaktifkan Agen", exact=True)).to_have_count(0)
            age, active, removed = 0, True, False
            refresh.click()
            expect(detail.get_by_text("Normal", exact=True)).to_be_visible()
            expect(page.get_by_text("Kredensial agen tidak aktif.", exact=False)).to_have_count(0)
            print("PASS simulasi offline, posisi notifikasi, uninstall, pencabutan dan pulih")
        finally:
            logout = page.evaluate("fetch('/api/proxy/auth/logout',{method:'POST'}).then(r=>r.status)")
            browser.close()
            assert logout == 200, logout
            print("PASS logout")


if __name__ == "__main__":
    run()
