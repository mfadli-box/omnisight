# MP-AG02-QA — Pengujian laporan dan token Directus

## Objektif

Memeriksa registrasi laporan kerja ke antrean Directus dan keamanan format token statis.

## Scope/Keputusan

- `test_flows/AG02-F.py` menjalankan pengujian kolektor Go dan menyediakan uji registrasi HTTP serta pemeriksaan antrean pada database terisolasi.
- `test_guard/AG02-G.py` memeriksa format Base64 dari nonce 12 byte, ciphertext, dan tag AES-256-GCM 16 byte, termasuk penolakan perubahan data dan kunci salah. Pengujian token tersimpan membaca satu konfigurasi uji dan memeriksa dekripsi secara independen; ini tidak menguji jalur dekripsi worker Rust.
- Integrasi hanya dijalankan dengan `AG02_DISPOSABLE_ENV=yes`, database dan layanan uji terisolasi. Jangan gunakan kredensial produksi. Uji registrasi membutuhkan `AG02_TEST_ENDPOINT`, `AG02_TEST_AGENT_ID`, `AG02_TEST_AGENT_TOKEN`, `AG02_TEST_DATABASE_URL`, dan `AG02_TEST_REPORT` yang tersedia juga pada direktori laporan worker. Gunakan nama laporan valid yang belum terdaftar. Uji token tersimpan membutuhkan `AG02_TEST_DATABASE_URL`, `AG02_TEST_CONFIG_ID`, `AG02_TOKEN_KEY`, serta paket `psycopg` dan `cryptography`.

## Hasil Eksekusi

Backend yang diperiksa belum mendaftarkan `POST /api/v1/agent/work-log`, padahal endpoint tersebut digunakan kolektor. Karena itu registrasi otomatis hingga antrean dan sinkronisasi end-to-end belum terbukti. Pengujian format kriptografi mandiri bukan bukti bahwa aplikasi mengenkripsi token saat penyimpanan; jalur penyediaan token terenkripsi belum teridentifikasi dalam scope pemeriksaan ini.

## Status Verifikasi

- `passed`: `python3 -m unittest osc_docs/test_flows/AG02-F.py osc_docs/test_guard/AG02-G.py`; pengujian kolektor Go dan format kriptografi berhasil.
- `not run`: dua pemeriksaan integrasi dilewati karena lingkungan terisolasi dan kredensial uji tidak disediakan. Sinkronisasi Directus end-to-end dan penyimpanan token oleh aplikasi belum diverifikasi.
