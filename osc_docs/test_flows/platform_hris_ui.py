"""Uji form dan BFF dengan tenant serta layanan platform sementara di ms02_ui.sh."""
from playwright.sync_api import expect


def check_hris(page, origin):
    headers = {"Origin": origin.replace("http:", "https:")}
    login = page.request.post(origin + "/api/platform/login", headers=headers,
                              data={"password": "temporary-fixture", "mfa_code": "123456"})
    assert login.ok
    page.goto(origin + "/platform/companies")
    # Server sementara hanya HTTP. Simulasikan Origin HTTPS dari proxy melalui APIRequestContext.
    def forward(route):
        response = route.fetch(headers={"origin": headers["Origin"]})
        route.fulfill(response=response)

    page.route("**/api/platform/companies", forward)
    dialog = page.get_by_role("dialog")
    for edit in (True, False):
        page.get_by_role("button", name="Edit Perusahaan QA" if edit else "Tambah Perusahaan").click()
        if not edit:
            for name, value in {"name": "Uji", "code": "QA2", "admin_username": "admin.qa",
                                "admin_name": "Admin QA", "admin_password": "temporary-fixture"}.items():
                dialog.locator(f'input[name="{name}"]').fill(value)
        field = dialog.locator('input[name="hris_url"]')
        submit = dialog.get_by_role("button", name="Simpan Perusahaan")
        for bad in ("ftp://hris.local", "http://127.0.0.1", "http://hris.local/path?login=user"):
            field.fill(bad)
            submit.click()
            expect(field).to_have_attribute("aria-invalid", "true")
        field.fill("http://hris.local:8080/Login.asmx/CheckLogin")
        with page.expect_response("**/api/platform/companies") as saved:
            submit.click()
        assert saved.value.status == (204 if edit else 201), saved.value.status
        expect(dialog).to_have_count(0)
    print("PASS HRIS HTTP lokal, POST dan PATCH platform", flush=True)
