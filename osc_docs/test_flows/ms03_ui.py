"""Dijalankan melalui ms02_ui.sh dengan sesi sementara dan data sintetis."""

from playwright.sync_api import expect


def check_alerts(page, origin, source):
    page.unroute("**/api/proxy/monitoring/**")
    page.route("**/api/proxy/telemetry/metrics", lambda route: route.fulfill(
        json={"agents": [{"agent_id": "qa1", "hostname": "Server QA"}]}))
    writable = True
    status = "TRIGGERED"
    posts = []
    rule = dict(monitor_id=source, rule_id=source, metric_type="is_up", condition="eq",
                threshold_value=0, duration_sec=0, is_active=True)

    channel = dict(type="webhook", is_active=True, channel_id=source)

    def mock(route):
        nonlocal status
        path = route.request.url.split("?")[0].split("/")[-1]
        if path == "alert-options":
            return route.fulfill(json=dict(can_create=writable, can_update=writable, can_export=writable))
        if path == "activation":
            assert writable and route.request.method == "PUT"
            data = rule if "/alert-rules/" in route.request.url else channel
            if data is rule and status != "RESOLVED":
                return route.fulfill(status=409, json={"error": "open_incident"})
            data["is_active"] = route.request.post_data_json["is_active"]
            return route.fulfill(status=204)
        if path == "acknowledge":
            status = "ACKNOWLEDGED"
            return route.fulfill(json={"status": status})
        if route.request.method == "POST":
            posts.append((path, route.request.post_data_json))
            return route.fulfill(status=201, json={})
        rows = {
            "monitors": [dict(monitor_id=source, name="Kasir QA")],
            "alert-rules": [rule],
            "incidents": [dict(incident_id=source, rule_id=source, status=status,
                               triggered_at="2026-12-18T00:00:00Z")],
            "notification-channels": [channel],
        }
        route.fulfill(json={"items": rows[path], "total": 1, "has_more": False})

    page.route("**/api/proxy/monitoring/**", mock)
    for width in (1366, 390):
        writable = True
        status = "TRIGGERED"
        page.set_viewport_size({"width": width, "height": 860})
        page.goto(origin + "/monitoring/alerts")
        expect(page.get_by_role("table")).to_have_count(3)
        expect(page.get_by_label("Export Data")).to_have_count(3)
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth + 1")
        page.get_by_role("button", name="Konfirmasi", exact=True).click()
        expect(page.get_by_text("ACKNOWLEDGED", exact=True)).to_be_visible()
        page.get_by_role("button", name="Tambah aturan").click()
        page.get_by_role("button", name="Simpan aturan").click()
        expect(page.get_by_text("Pilih sumber pemantauan.")).to_be_visible()
        page.get_by_role("button", name="Monitor Pilih Monitor").click()
        page.get_by_role("option", name="Kasir QA").click()
        page.get_by_role("button", name="Simpan aturan").click()
        expect(page.get_by_text("Aturan disimpan.")).to_be_visible()
        assert posts[-1] == ("alert-rules", {k: v for k, v in rule.items() if k not in ("rule_id", "is_active")})
        page.get_by_role("button", name="Tambah aturan").click()
        page.get_by_label("Metrik", exact=True).select_option("cpu_percent")
        page.get_by_role("button", name="Agen Pilih Agen").click()
        page.get_by_role("option", name="Server QA", exact=False).click()
        page.get_by_label("Ambang").fill("101")
        page.get_by_role("button", name="Simpan aturan").click()
        expect(page.get_by_text("Gunakan nilai 0–100.")).to_be_visible()
        page.get_by_label("Ambang").fill("89")
        page.get_by_role("button", name="Simpan aturan").click()
        expect(page.get_by_role("dialog")).to_have_count(0)
        assert posts[-1][1] == dict(agent_id="qa1", metric_type="cpu_percent", condition="gte",
                                    threshold_value=89, duration_sec=0)
        page.get_by_role("button", name="Tambah webhook").click()
        page.get_by_label("URL webhook").fill("http://example.test")
        page.get_by_role("button", name="Aktifkan webhook").click()
        expect(page.get_by_label("URL webhook")).to_have_attribute("aria-invalid", "true")
        page.get_by_label("URL webhook").fill("https://example.test")
        page.get_by_role("button", name="Aktifkan webhook").click()
        expect(page.get_by_text("Webhook diaktifkan.")).to_be_visible()
        assert posts[-1] == ("notification-channels", {"type": "webhook", "config": {"url": "https://example.test"}})
        rules = page.get_by_role("table", name="Aturan peringatan")
        rules.get_by_role("button", name="Nonaktifkan").click()
        page.get_by_role("button", name="Terapkan").click()
        expect(page.get_by_text("Aturan masih memiliki insiden", exact=False)).to_be_visible()
        status = "RESOLVED"
        page.get_by_role("button", name="Muat ulang").click()
        expect(page.get_by_text("RESOLVED", exact=True)).to_be_visible()
        for table in (rules, page.get_by_role("table", name="Kanal notifikasi")):
            for before, after in (("Nonaktifkan", "Aktifkan"), ("Aktifkan", "Nonaktifkan")):
                table.get_by_role("button", name=before, exact=True).click()
                page.get_by_role("button", name="Terapkan").click()
                expect(table.get_by_role("button", name=after, exact=True)).to_be_visible()
        writable = False
        status = "TRIGGERED"
        page.reload()
        expect(page.get_by_text("TRIGGERED", exact=True)).to_be_visible()
        expect(page.get_by_label("Export Data")).to_have_count(0)
        for name in ("Konfirmasi", "Tambah aturan", "Tambah webhook", "Nonaktifkan", "Aktifkan"):
            expect(page.get_by_role("button", name=name, exact=True)).to_have_count(0)
        print("PASS MS03", width)
