import secrets
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "test_flows"))
from cm02_support import CM02Case
from phase1_support import request


class PamVault(CM02Case):
    def test_storage_permissions_and_redaction(self):
        route = "/api/v1/se/pam/credentials"
        with self.db.cursor() as cur:
            cur.execute("""INSERT INTO dat_menu(group_code,sub_module_code,menu_name,route_path)
                VALUES ('SE','SE01','PAM','/se/pam-vault') ON CONFLICT DO NOTHING""")
            cur.execute("""INSERT INTO dat_permission(role_id,menu_id,can_create,can_read)
                SELECT %s,menu_id,true,true FROM dat_menu WHERE sub_module_code='SE01'""", (self.role,))
        status, result = self.login()
        self.assertEqual(status, 200)
        token = result["data"]["access_token"]
        secret = secrets.token_urlsafe(32)
        sample = {"title": "QA", "protocol": "RDP", "host": "192.0.2.10",
                  "port": 3389, "username": "fixture", "password": secret}
        self.assertEqual(request(route, payload=sample)[0], 403)
        self.assertEqual(request(route, token, sample), (201, None))
        self.assertEqual(request(route, token, sample), (201, None))
        status, entries = request(route, token)
        self.assertEqual(status, 200)
        self.assertEqual(len(entries), 2)
        self.assertTrue(all(entry["has_password"] and "password" not in entry for entry in entries))
        self.assertNotIn(secret, str(entries))
        self.assertEqual(request(route + "?company_id=" + str(self.other_company), token)[0], 403)
        with self.db.cursor() as cur:
            cur.execute("SELECT password_enc FROM dat_pam_credential WHERE company_id=%s", (self.company,))
            values = [row[0] for row in cur.fetchall()]
        self.assertEqual(len(set(values)), 2)
        self.assertTrue(all(value.startswith("v1:") and secret not in value for value in values))


if __name__ == "__main__":
    unittest.main()
