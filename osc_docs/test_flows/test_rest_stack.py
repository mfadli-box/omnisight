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
from urllib.request import ProxyHandler, Request, build_opener
from uuid import UUID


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
        listed = self.api("GET", platform + "/companies", 200, headers=root_headers)
        self.assertTrue(set(companies).issubset({entry["company_id"] for entry in listed}))
        company_lookup = authenticate + "/companies/"
        self.assertEqual(self.api("GET", company_lookup + "a" + suffix, 200), {"id": company_a})
        self.api("GET", company_lookup + "unknown-" + suffix, 401)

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
        self.assertEqual(initial_workspace["companies"], [{"id": company_a, "name": "Perusahaan uji a"}])
        self.assertIn("SM01", initial_workspace["sections"])
        self.api("GET", context, 403, headers={**headers, "X-Company-ID": company_b})
        self.api("GET", workspace, 403, headers={**headers, "X-Company-ID": company_b})
        self.api("GET", context, 401, headers={**root_headers, "X-Company-ID": company_a})
        self.api("GET", workspace, 401, headers={**root_headers, "X-Company-ID": company_a})
        self.api("GET", platform + "/companies", 401, headers=headers)

        self.sql("""
INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_export)
SELECT r.id, s.sub_module_id, true, true, true, s.sub_code = 'RP01' FROM public.dat_role r
CROSS JOIN public.dat_sub_module s
WHERE r.company_id IS NULL AND r.code = 'COMPANY_ADMIN' AND s.sub_code IN ('DM01', 'RP01')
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
WHERE r.company_id IS NULL AND r.code = 'COMPANY_ADMIN';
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
