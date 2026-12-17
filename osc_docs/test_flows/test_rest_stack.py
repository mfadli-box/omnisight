"""Uji REST dan RustFS pada volume Compose sementara yang dipilih operator."""

import base64
from datetime import datetime, timedelta, timezone
import hashlib
import hmac
import json
import os
from pathlib import Path
import secrets
import subprocess
import time
import unittest
from urllib.error import HTTPError
from urllib.parse import urlencode
from urllib.request import ProxyHandler, Request, build_opener
from uuid import UUID, uuid4


class RestStackTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.project = os.environ.get("OMNISIGHT_DB_TEST_PROJECT", "")
        fixture = os.environ.get("OMNISIGHT_REST_TEST_SECRETS")
        if not cls.project.endswith("-check") or not fixture:
            raise unittest.SkipTest("Gunakan proyek Compose uji berakhiran -check dan secret sementara")
        cls.secrets = Path(fixture)
        cls.url = "http://172.99.6.2:8080"
        cls.http = build_opener(ProxyHandler({}))

    @classmethod
    def sql(cls, statement):
        result = subprocess.run(
            [
                "docker", "compose", "--env-file", "/dev/null", "-f", "osc_base/compose.yml",
                "-p", cls.project, "exec", "-T", "osc_base", "psql", "-XwqAt",
                "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", "omnisight",
            ],
            input=statement, text=True, capture_output=True, timeout=20, check=False,
        )
        if result.returncode:
            raise AssertionError("SQL fixture gagal")
        return result.stdout.strip()

    def api(self, method, path, status, *, data=None, headers=None, raw=False):
        headers = dict(headers or {})
        if isinstance(data, dict):
            headers["Content-Type"] = "application/json"
            data = json.dumps(data).encode()
        request = Request(self.url + path, method=method, data=data, headers=headers)
        try:
            with self.http.open(request, timeout=12) as response:
                actual_status = response.status
                body = response.read()
        except HTTPError as error:
            actual_status = error.code
            body = error.read()
        self.assertEqual(actual_status, status, path)
        return body if raw else json.loads(body) if body else None

    def token_code(self):
        seed = base64.b64decode((self.secrets / "root_totp").read_text().strip())
        step = int(time.time()) // 30
        digest = hmac.digest(seed, step.to_bytes(8, "big"), hashlib.sha1)
        offset = digest[-1] & 15
        code = (int.from_bytes(digest[offset:offset + 4], "big") & 0x7fffffff) % 1_000_000
        return f"{code:06}"

    def check_tenant_super_admin(self, company, other_company, root_headers, company_admin_headers, suffix):
        platform = "/api/v1/platform"
        authenticate = "/api/v1/auth"
        manage_admins = f"{platform}/companies/{company}/super-admins"
        account = {"admin_username": "sa." + suffix, "admin_name": "Super Admin uji",
                   "admin_password": secrets.token_urlsafe(24)}
        self.api("POST", manage_admins, 401, data=account)
        self.api("POST", manage_admins, 401, data=account, headers=company_admin_headers)
        self.api("POST", f"{platform}/companies/{uuid4()}/super-admins", 404, data=account, headers=root_headers)
        self.api("POST", manage_admins, 400, data={**account, "admin_username": "root"}, headers=root_headers)
        created = self.api("POST", manage_admins, 201, data=account, headers=root_headers)
        user_id = UUID(created["user_id"])
        self.api("POST", manage_admins, 409, data={**account, "admin_password": secrets.token_urlsafe(24)}, headers=root_headers)
        self.assertEqual(self.sql(f"""SELECT c.company_id, r.code, u.local_password_hash LIKE '$argon2id$%', u.is_platform_root, a.platform_scope
FROM public.dat_user u
JOIN public.trx_user_company_access c ON c.user_id = u.id
JOIN public.trx_user_company_role a ON (a.user_id, a.company_id) = (u.id, c.company_id)
JOIN public.dat_role r ON r.id = a.role_id
WHERE u.id = '{user_id}';"""), f"{company}|SA|t|f|f")
        self.assertEqual(self.sql(f"""SELECT count(*) FROM public.log_audit_trail
WHERE action_type = 'platform.tenant_super_admin.create' AND resource_id = '{user_id}'
  AND new_state = jsonb_build_object('company_id', '{UUID(company)}'::uuid, 'role_code', 'SA');"""), "1")

        credentials = {"username": account["admin_username"], "password": account["admin_password"]}
        self.api("POST", authenticate + "/login", 401, data={**credentials, "company_id": other_company})
        session = self.api("POST", authenticate + "/login", 200, data={**credentials, "company_id": company})
        tenant_headers = {"Authorization": "Bearer " + session["access_token"], "X-Company-ID": company}
        options = self.api("GET", "/api/v1/users/options", 200, headers=tenant_headers)
        self.assertTrue(options["can_create"] and options["can_update"] and options["can_export"])
        companies = self.api("GET", "/api/v1/companies", 200, headers=tenant_headers)
        self.assertEqual([item["company_id"] for item in companies], [company])
        self.api("GET", "/api/v1/areas", 200, headers=tenant_headers)
        self.api("PUT", f"/api/v1/companies/{other_company}", 403, data={"company_name": "Perusahaan uji"}, headers=tenant_headers)
        self.api("PUT", f"/api/v1/users/{user_id}", 403, data={"full_name": "Nama uji"}, headers=company_admin_headers)
        self.api("POST", manage_admins, 401, data=account, headers=tenant_headers)
        self.check_uptime_permissions(company, user_id, tenant_headers)
        self.api("POST", authenticate + "/logout", 204, headers=tenant_headers)

    def check_uptime_permissions(self, company, user_id, headers):
        company = UUID(company)
        self.sql(f"""
UPDATE public.trx_user_company_role SET is_active = false
WHERE user_id = '{user_id}' AND company_id = '{company}';
WITH role AS (
    INSERT INTO public.dat_role (company_id, code, name) VALUES ('{company}', 'UPTIME_TEST', 'Uji Uptime')
    RETURNING id
), assignment AS (
    INSERT INTO public.trx_user_company_role (user_id, company_id, role_id)
    SELECT '{user_id}', '{company}', role.id FROM role
    RETURNING role_id
)
INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view)
SELECT assignment.role_id, s.sub_module_id, true
FROM assignment CROSS JOIN public.dat_sub_module s WHERE s.sub_code = 'MS01';
""")
        monitors = "/api/v1/monitoring/monitors"
        telemetry = "/api/v1/telemetry/metrics"
        workspace = "/api/v1/protected/workspace"
        self.assertEqual(self.api("GET", workspace, 200, headers=headers)["sections"], ["MS01"])
        self.api("GET", monitors, 403, headers=headers)
        self.api("GET", telemetry, 200, headers=headers)

        self.sql(f"""
UPDATE public.trx_role_permission p SET sub_module_id = s.sub_module_id
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE p.role_id = r.id AND r.company_id = '{company}' AND r.code = 'UPTIME_TEST' AND s.sub_code = 'MS02';
""")
        self.assertEqual(self.api("GET", workspace, 200, headers=headers)["sections"], ["MS02"])
        self.api("GET", monitors, 200, headers=headers)
        self.api("GET", telemetry, 403, headers=headers)

    def test_local_auth_platform_scope_and_documents(self):
        self.assertEqual(self.api("GET", "/healthz", 200)["database"], "connected")
        platform = "/api/v1/platform"
        authenticate = "/api/v1/auth"
        root_password = (self.secrets / "root_password").read_text().strip()
        root_request = {"password": root_password, "mfa_code": self.token_code()}
        self.api("POST", platform + "/login", 401, data={**root_request, "mfa_code": "invalid"})
        root = self.api("POST", platform + "/login", 200, data=root_request)
        self.api("POST", platform + "/login", 401, data=root_request)
        root_headers = {"Authorization": "Bearer " + root["access_token"]}

        suffix = secrets.token_hex(4)
        password = secrets.token_urlsafe(24)
        companies = []
        for prefix in ("a", "b"):
            data = {
                "code": prefix + suffix, "name": "Perusahaan uji " + prefix,
                "admin_username": prefix + suffix, "admin_name": "Admin uji " + prefix,
                "admin_password": password,
            }
            created = self.api("POST", platform + "/companies", 201, data=data, headers=root_headers)
            companies.append(created["company_id"])
        company_a, company_b = companies
        edit_company_b = platform + "/companies/" + company_b
        listed = self.api("GET", platform + "/companies", 200, headers=root_headers)
        self.assertTrue(set(companies).issubset({entry["company_id"] for entry in listed}))
        company_lookup = authenticate + "/companies/"
        self.assertEqual(self.api("GET", company_lookup + "a" + suffix, 200), {"id": company_a})
        self.api("GET", company_lookup + "unknown-" + suffix, 401)
        def search(value):
            return self.api("GET", authenticate + "/companies?" + urlencode({"q": value}), 200)

        self.assertEqual(search("a" + suffix), [{"code": "A" + suffix.upper(), "name": "Perusahaan uji a"}])
        self.assertIn({"code": "A" + suffix.upper(), "name": "Perusahaan uji a"}, search("UJI A"))
        self.assertEqual(search(""), [])
        self.sql(f"""UPDATE public.dat_company SET hris_url = 'https://hris.example.invalid/CheckLogin'
WHERE id = '{UUID(company_b)}';""")
        self.api("PATCH", edit_company_b, 401, data={"name": "Perubahan uji"})
        self.api("PATCH", platform + "/companies/" + str(uuid4()), 404,
                 data={"name": "Perusahaan tidak ada"}, headers=root_headers)
        self.api("PATCH", edit_company_b, 409, data={"code": "a" + suffix}, headers=root_headers)
        self.api("PATCH", edit_company_b, 400, data={"hris_url": "http://hris.example.invalid/"}, headers=root_headers)
        self.api("PATCH", edit_company_b, 204, data={"name": "Perusahaan uji diperbarui", "is_active": False}, headers=root_headers)
        try:
            self.assertEqual(search("b" + suffix), [])
            listed = self.api("GET", platform + "/companies", 200, headers=root_headers)
            self.assertIn({"company_id": company_b, "code": "B" + suffix.upper(),
                           "name": "Perusahaan uji diperbarui", "is_active": False,
                           "hris_url": "https://hris.example.invalid/CheckLogin"}, listed)
        finally:
            self.api("PATCH", edit_company_b, 204, data={"code": "ubah." + suffix,
                     "hris_url": None, "is_active": True}, headers=root_headers)
        listed = self.api("GET", platform + "/companies", 200, headers=root_headers)
        self.assertIn({"company_id": company_b, "code": "UBAH." + suffix.upper(),
                       "name": "Perusahaan uji diperbarui", "is_active": True, "hris_url": None}, listed)
        self.assertEqual(self.api("GET", company_lookup + "ubah." + suffix, 200), {"id": company_b})
        self.assertEqual(self.sql(f"""SELECT count(*) FROM public.log_audit_trail
WHERE action_type = 'platform.company.update' AND resource_id = '{UUID(company_b)}';"""), "2")

        local_login = {"username": "a" + suffix, "password": password, "company_id": company_a}
        self.api("POST", authenticate + "/login", 401, data={**local_login, "company_id": company_b})
        self.api("POST", authenticate + "/login", 401, data={**local_login, "username": "root"})
        session = self.api("POST", authenticate + "/login", 200, data=local_login)
        self.assertFalse(session["fallback_notice"])
        headers = {"Authorization": "Bearer " + session["access_token"], "X-Company-ID": company_a}
        context = "/api/v1/protected/context"
        workspace = "/api/v1/protected/workspace"
        self.assertEqual(self.api("GET", context, 200, headers=headers)["company_id"], company_a)
        initial_workspace = self.api("GET", workspace, 200, headers=headers)
        self.assertEqual(initial_workspace["companies"], [
            {"id": company_a, "code": "A" + suffix.upper(), "name": "Perusahaan uji a"},
        ])
        self.assertIn("SM01", initial_workspace["sections"])
        self.api("GET", context, 403, headers={**headers, "X-Company-ID": company_b})
        self.api("GET", workspace, 403, headers={**headers, "X-Company-ID": company_b})
        self.api("GET", context, 401, headers={**root_headers, "X-Company-ID": company_a})
        self.api("GET", workspace, 401, headers={**root_headers, "X-Company-ID": company_a})
        self.api("GET", platform + "/companies", 401, headers=headers)
        self.api("PATCH", edit_company_b, 401, data={"name": "Perubahan uji"}, headers=headers)
        self.check_tenant_super_admin(company_a, company_b, root_headers, headers, suffix)

        self.sql("""
INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_export)
SELECT r.id, s.sub_module_id, true, true, true, s.sub_code = 'RP01' FROM public.dat_role r
CROSS JOIN public.dat_sub_module s
WHERE r.company_id IS NULL AND r.code = 'CA' AND s.sub_code IN ('DM01', 'RP01')
ON CONFLICT (role_id, sub_module_id) DO UPDATE
SET can_view = true, can_create = true, can_update = true, can_export = EXCLUDED.can_export;
""")
        documents = "/api/v1/dms/documents"
        document = self.api(
            "POST", documents, 201, headers=headers,
            data={"title": "Dokumen uji", "category": "QA", "dept_code": "QA"},
        )
        path = documents + "/" + document["doc_id"]
        boundary = "omnisight-" + suffix
        document_bytes = b"OmniSight RustFS\n"
        form = (
            f'--{boundary}\r\nContent-Disposition: form-data; name="revision"\r\n\r\nmajor\r\n'
            f'--{boundary}\r\nContent-Disposition: form-data; name="file"; filename="fixture.txt"\r\n'
            "Content-Type: text/plain\r\n\r\n"
        ).encode() + document_bytes + f"\r\n--{boundary}--\r\n".encode()
        version = self.api(
            "POST", path + "/versions", 201, data=form,
            headers={**headers, "Content-Type": "multipart/form-data; boundary=" + boundary},
        )
        self.assertEqual(
            self.api("GET", path + "/download?version_id=" + version["version_id"],
                     200, headers=headers, raw=True),
            document_bytes,
        )

        reports = "/api/v1/reports"
        templates = self.api("GET", reports + "/templates", 200, headers=headers)
        template = next(record for record in templates if record["code"] == "EXECUTIVE_SUMMARY")
        day = (datetime.now(timezone.utc).date() - timedelta(days=1)).isoformat()
        queued = self.api(
            "POST", reports + "/generate", 202, headers=headers,
            data={"template_id": template["template_id"], "from": day, "to": day},
        )
        job_path = reports + "/jobs/" + queued["job_id"]
        deadline = time.monotonic() + 20
        while True:
            job = self.api("GET", job_path, 200, headers=headers)
            if job["status"] == "COMPLETED":
                break
            self.assertNotEqual(job["status"], "FAILED")
            self.assertLess(time.monotonic(), deadline, "Worker laporan tidak menyelesaikan job")
            time.sleep(0.5)
        report = self.api("GET", job_path + "/download", 200, headers=headers, raw=True)
        self.assertTrue(report.startswith(b"%PDF-"))

        self.sql(f"""
WITH membership AS (
    INSERT INTO public.trx_user_company_access (user_id, company_id)
    SELECT id, '{UUID(company_b)}' FROM public.dat_user WHERE username = 'a{suffix}'
    RETURNING user_id, company_id
)
INSERT INTO public.trx_user_company_role (user_id, company_id, role_id)
SELECT m.user_id, m.company_id, r.id FROM membership m CROSS JOIN public.dat_role r
WHERE r.company_id IS NULL AND r.code = 'CA';
""")
        second = self.api("POST", authenticate + "/login", 200,
                          data={**local_login, "company_id": company_b})
        second_headers = {
            "Authorization": "Bearer " + second["access_token"],
            "X-Company-ID": company_b,
        }
        self.assertEqual(self.api("GET", context, 200, headers=second_headers)["company_id"], company_b)
        second_workspace = self.api("GET", workspace, 200, headers=second_headers)
        self.assertEqual({item["id"] for item in second_workspace["companies"]}, set(companies))
        self.assertIn("DM01", second_workspace["sections"])
        self.api("GET", path + "/download?version_id=" + version["version_id"],
                 404, headers=second_headers)
        self.api("POST", authenticate + "/logout", 204, headers=headers)
        self.api("GET", context, 401, headers=headers)
        self.api("GET", workspace, 401, headers=headers)
        self.api("POST", platform + "/logout", 204, headers=root_headers)
        self.api("GET", platform + "/companies", 401, headers=root_headers)
        self.api("PATCH", edit_company_b, 401, data={"name": "Perubahan uji"}, headers=root_headers)
