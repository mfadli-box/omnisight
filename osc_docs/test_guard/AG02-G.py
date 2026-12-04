"""Pemeriksaan format token AG02; database yang digunakan harus terisolasi."""
import base64
import os
import unittest

try:
    from cryptography.exceptions import InvalidTag
    from cryptography.hazmat.primitives.ciphers.aead import AESGCM
except ImportError:
    AESGCM = None


@unittest.skipIf(AESGCM is None, 'Paket cryptography belum tersedia')
class TokenFormat(unittest.TestCase):
    def test_authenticated_envelope_rejects_tampering_and_wrong_key(self):
        key, nonce, token = os.urandom(32), os.urandom(12), os.urandom(32)
        encrypted = AESGCM(key).encrypt(nonce, token, None)
        envelope = base64.b64decode(base64.b64encode(nonce + encrypted), validate=True)
        self.assertEqual(AESGCM(key).decrypt(envelope[:12], envelope[12:], None), token)
        for index in (0, 12, len(envelope) - 1):
            modified = bytearray(envelope)
            modified[index] ^= 1
            with self.assertRaises(InvalidTag):
                AESGCM(key).decrypt(bytes(modified[:12]), bytes(modified[12:]), None)
        with self.assertRaises(InvalidTag):
            AESGCM(os.urandom(32)).decrypt(envelope[:12], envelope[12:], None)

    def test_configured_stored_token(self):
        if os.environ.get('AG02_DISPOSABLE_ENV') != 'yes' or any(not os.environ.get(n) for n in ('AG02_TEST_DATABASE_URL', 'AG02_TOKEN_KEY', 'AG02_TEST_CONFIG_ID')):
            self.skipTest('Siapkan konfigurasi dan database AG02 uji terisolasi')
        try:
            import psycopg
        except ImportError as exc:
            self.skipTest('psycopg versi 3 belum tersedia')
        key = base64.b64decode(os.environ['AG02_TOKEN_KEY'], validate=True)
        self.assertEqual(len(key), 32)
        with psycopg.connect(os.environ['AG02_TEST_DATABASE_URL']) as db:
            with db.cursor() as cursor:
                cursor.execute('SELECT static_token_enc FROM dat_directus_config WHERE config_id = %s', (os.environ['AG02_TEST_CONFIG_ID'],))
                row = cursor.fetchone()
        self.assertIsNotNone(row)
        envelope = base64.b64decode(row[0], validate=True)
        self.assertGreater(len(envelope), 28)
        token = AESGCM(key).decrypt(envelope[:12], envelope[12:], None)
        self.assertTrue(token)
        token.decode('utf-8')
        self.assertNotIn(token, envelope)


if __name__ == '__main__':
    unittest.main()
