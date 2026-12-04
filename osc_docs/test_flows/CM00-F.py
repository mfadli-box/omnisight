import http.cookiejar
import http.client
import json
import os
import socket
import subprocess
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path

from cm02_support import CM02Case
from phase1_support import request


class SessionFlow(CM02Case):
    def test_login_profile_switch_area_and_revoke(self):
        status, result = self.login()
        self.assertEqual(status, 200)
        token = result["data"]["access_token"]
        status, profile = request("/api/v1/auth/me", token)
        self.assertEqual(status, 200)
        self.assertEqual(profile["data"]["active_company_id"], str(self.company))
        self.assertEqual(request("/api/v1/tenant/companies", token)[0], 200)
        self.assertEqual(request("/api/v1/tenant/areas", token)[0], 200)
        target = {"company_id": str(self.company), "area_id": str(self.ungranted_area)}
        self.assertEqual(request("/api/v1/tenant/switch", token, target)[0], 403)
        target["area_id"] = str(self.area)
        status, result = request("/api/v1/tenant/switch", token, target)
        self.assertEqual(status, 200)
        renewed = result["data"]["access_token"]
        self.assertEqual(request("/api/v1/auth/me", token)[0], 401)
        status, profile = request("/api/v1/auth/me", renewed)
        self.assertEqual(status, 200)
        self.assertEqual(profile["data"]["active_area_id"], str(self.area))
        self.assertEqual(request("/api/v1/auth/logout", renewed, method="POST")[0], 204)
        self.assertEqual(request("/api/v1/auth/me", renewed)[0], 401)
        self.assertEqual(request("/baas/v1/tenant/context", renewed)[0], 403)

    def test_dashboard_through_frontend_bff(self):
        site = Path(__file__).resolve().parents[2] / "osc_site"
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        origin = f"http://127.0.0.1:{port}"
        env = dict(os.environ, INTERNAL_API_URL="http://127.0.0.1:8080",
                   APP_ORIGIN=origin, NEXT_TELEMETRY_DISABLED="1")
        site_process = subprocess.Popen(
            ["node", "node_modules/next/dist/bin/next", "start", "-H", "127.0.0.1", "-p", str(port)],
            cwd=site, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )

        def stop():
            site_process.terminate()
            try:
                site_process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                site_process.kill()
                site_process.wait()

        self.addCleanup(stop)
        jar = http.cookiejar.CookieJar()
        client = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
        for _ in range(60):
            if site_process.poll() is not None:
                self.fail("Build Next.js tidak dapat dijalankan.")
            try:
                with client.open(origin + "/api/proxy/auth/companies", timeout=2) as response:
                    self.assertEqual(response.status, 200)
                break
            except (urllib.error.URLError, http.client.HTTPException, OSError):
                time.sleep(0.25)
        else:
            self.fail("Frontend uji tidak siap.")

        with self.db.cursor() as cur:
            cur.execute("""INSERT INTO dat_menu(group_code,sub_module_code,menu_name,route_path)
                VALUES ('CM','CM03','Audit','/cm/audit-trail') ON CONFLICT DO NOTHING""")
            cur.execute("""INSERT INTO dat_permission(role_id,menu_id,can_read)
                SELECT %s,menu_id,true FROM dat_menu WHERE sub_module_code='CM03'""", (self.role,))
        payload = {"company_id": str(self.company), "username": self.username, "password": self.password}
        login = urllib.request.Request(origin + "/api/proxy/auth/login", data=json.dumps(payload).encode(),
                                       headers={"Content-Type": "application/json", "Origin": origin})
        with client.open(login, timeout=8) as response:
            self.assertEqual(response.status, 200)
            self.assertIn("httponly", response.headers["Set-Cookie"].lower())
            self.assertNotIn("access_token", json.load(response))
        with client.open(origin + "/dashboard", timeout=8) as response:
            self.assertEqual(response.status, 200)
            self.assertEqual(response.geturl(), origin + "/dashboard")
        with client.open(origin + "/api/proxy/shell/me", timeout=8) as response:
            self.assertEqual(json.load(response)["active_company_id"], str(self.company))
        with client.open(origin + "/api/proxy/cm/audit-trail", timeout=8) as response:
            self.assertIsInstance(json.load(response)["data"], list)
        logout = urllib.request.Request(origin + "/api/proxy/shell/logout", method="POST", headers={"Origin": origin})
        with client.open(logout, timeout=8) as response:
            self.assertTrue(json.load(response)["revoked"])


if __name__ == "__main__":
    unittest.main()
