# MP-SE02-QA — Pengujian WAF dan risiko OWASP

## Objektif

Memeriksa pemblokiran SQLi, XXE, XSS, dan path traversal serta pencatatan insiden WAF; memeriksa sebagian kontrol keamanan API SE02.

## Scope/Keputusan

`SE02-G.py` mengirim masing-masing empat contoh payload melalui query dan JSON, mengharapkan HTTP 403 serta penambahan baris dengan tipe, pola, dan IP pada `log_security_guard`. Permintaan normal dan pembatasan akses feed juga diperiksa. Ini menguji contoh tanda tangan, bukan seluruh variasi serangan.

`SE02-O.py` memeriksa kontrol akses feed dan ingest untuk pemanggil tanpa izin, serta pemblokiran SQLi dan redaksi audit. Cakupan ini hanya sebagian risiko OWASP; bukan pemindaian lengkap atau sertifikasi kepatuhan OWASP Top 10. Pengujian memerlukan database yang benar-benar terisolasi melalui `CM01_TEST_DATABASE_URL` dan `CM01_DISPOSABLE_DATABASE=yes`, dependensi fixture CM01, binary backend terkini dan port 8080 kosong. Fixture mengubah data database.

## Hasil Eksekusi

`python3 -m py_compile osc_docs/test_guard/SE02-G.py osc_docs/test_guard/SE02-O.py` selesai dengan sukses. Perintah `python3 -m unittest osc_docs/test_guard/SE02-G.py osc_docs/test_guard/SE02-O.py` berhenti pada `setUpClass` kedua suite karena konfigurasi database uji tidak tersedia; tidak ada pengujian integrasi yang dijalankan.

## Status Verifikasi

- `passed` — Kompilasi sintaks kedua skrip Python.
- `not run` — Pemblokiran dan audit empat jenis payload, kontrol akses dan redaksi pada sistem berjalan. Kriteria 100% PASSED belum terbukti.
- `not run` — Penilaian lengkap seluruh kategori OWASP Top 10.
