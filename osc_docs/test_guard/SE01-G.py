"""Uji vault PAM; integrasi hanya untuk database uji yang dapat dibuang."""
import base64
import os
import secrets
import subprocess
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'osc_docs' / 'test_flows'))
import cm02_support
from phase1_support import request


class VaultUnit(unittest.TestCase):
    def test_authenticated_encryption(self):
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--lib',
             'domain::pam::vault::tests::seals_with_random_nonce_and_authenticated_scope',
             '--', '--exact'], cwd=ROOT / 'osc_rest', capture_output=True, text=True, timeout=180)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('1 passed', result.stdout)


class PamVault(cm02_support.CM02Case):
    @classmethod
    def setUpClass(cls):
        if os.environ.get('CM01_DISPOSABLE_DATABASE') != 'yes' or not os.environ.get('CM01_TEST_DATABASE_URL'):
            raise unittest.SkipTest('Integrasi memerlukan CM01_DISPOSABLE_DATABASE=yes dan CM01_TEST_DATABASE_URL')
        try:
            from cryptography.hazmat.primitives.ciphers.aead import AESGCM
        except ImportError as exc:
            raise unittest.SkipTest('Integrasi memerlukan paket cryptography') from exc
        key = secrets.token_bytes(32)
        cls.aes = AESGCM(key)
        old_key = os.environ.get('PAM_ENCRYPTION_KEY')
        os.environ['PAM_ENCRYPTION_KEY'] = base64.b64encode(key).decode()
        try:
            super().setUpClass()
        finally:
            if old_key is None:
                os.environ.pop('PAM_ENCRYPTION_KEY', None)
            else:
                os.environ['PAM_ENCRYPTION_KEY'] = old_key
        cls.addClassCleanup(cls.cleanup_credentials)

    @classmethod
    def cleanup_credentials(cls):
        with cls.db.cursor() as cur:
            cur.execute('DELETE FROM dat_pam_credential WHERE company_id=%s', (cls.company,))

    def test_storage_permissions_redaction_and_aes_gcm(self):
        from cryptography.exceptions import InvalidTag
        route = '/api/v1/se/pam/credentials'
        with self.db.cursor() as cur:
            cur.execute("INSERT INTO dat_menu(group_code,sub_module_code,menu_name,route_path) VALUES ('SE','SE01','PAM','/se/pam-vault') ON CONFLICT DO NOTHING")
            cur.execute("INSERT INTO dat_permission(role_id,menu_id,can_create,can_read) SELECT %s,menu_id,true,true FROM dat_menu WHERE sub_module_code='SE01'", (self.role,))
        status, result = self.login()
        self.assertEqual(status, 200)
        token = result['data']['access_token']
        password, private_key = secrets.token_urlsafe(32), secrets.token_urlsafe(64)
        rdp = {'title': 'QA RDP', 'protocol': 'RDP', 'host': '192.0.2.10', 'port': 3389, 'username': 'fixture', 'password': password}
        ssh = {'title': 'QA SSH', 'protocol': 'SSH', 'host': '192.0.2.11', 'port': 22, 'username': 'fixture', 'private_key': private_key}
        self.assertEqual(request(route, payload=rdp)[0], 403)
        for payload in (rdp, rdp, ssh, ssh):
            self.assertEqual(request(route, token, payload)[0], 201)
        status, entries = request(route, token)
        self.assertEqual(status, 200)
        self.assertEqual(len(entries), 4)
        self.assertNotIn(password, str(entries))
        self.assertNotIn(private_key, str(entries))
        self.assertEqual(request(route + '?company_id=' + str(self.other_company), token)[0], 403)
        rdp_id = next(entry["credential_id"] for entry in entries if entry["protocol"] == "RDP")
        self.assertEqual(request(f"{route}/{rdp_id}/rdp", token, method="POST")[0], 403)
        ssh_id = next(entry["credential_id"] for entry in entries if entry["protocol"] == "SSH")
        session, = self.db.execute(
            """INSERT INTO trx_pam_session(credential_id,user_id,client_ip)
               VALUES (%s,%s,'192.0.2.3') RETURNING session_id""", (ssh_id, self.user)
        ).fetchone()
        self.addCleanup(self.db.execute, "DELETE FROM trx_pam_session WHERE session_id=%s", (session,))
        sessions_route = "/api/v1/se/pam/sessions"
        status, sessions = request(sessions_route, token)
        self.assertEqual(status, 200)
        self.assertEqual([(row["id"], row["active"], row["replay_available"]) for row in sessions],
                         [(str(session), True, False)])
        self.assertEqual(request(f"{sessions_route}/{session}/recording", token)[0], 403)
        self.assertEqual(request(f"{sessions_route}?company_id={self.other_company}", token)[0], 403)
        with self.db.cursor() as cur:
            cur.execute('SELECT credential_id,password_enc,private_key_enc FROM dat_pam_credential WHERE company_id=%s', (self.company,))
            rows = cur.fetchall()
        self.assertEqual(len(rows), 4)
        nonces = []
        for credential, password_enc, key_enc in rows:
            field, envelope, expected = ('password', password_enc, password) if password_enc else ('private_key', key_enc, private_key)
            self.assertTrue(envelope.startswith('v1:'))
            raw = base64.b64decode(envelope[3:], validate=True)
            self.assertGreaterEqual(len(raw), 28)
            nonce, ciphertext = raw[:12], raw[12:]
            nonces.append(nonce)
            aad = f'{self.company}/{credential}/{field}'.encode()
            self.assertEqual(self.aes.decrypt(nonce, ciphertext, aad), expected.encode())
            with self.assertRaises(InvalidTag):
                self.aes.decrypt(nonce, ciphertext, aad + b'x')
            tampered = bytes([ciphertext[0] ^ 1]) + ciphertext[1:]
            with self.assertRaises(InvalidTag):
                self.aes.decrypt(nonce, tampered, aad)
        self.assertEqual(len(set(nonces)), 4)


if __name__ == '__main__':
    unittest.main()
