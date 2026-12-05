# MP-SE01-QA — Pengujian vault dan rekaman bastion

## Objektif

Menguji keamanan vault PAM dan integritas rekaman terminal bastion SSH.

## Scope/Keputusan

- `SE01-F.py` menjalankan pengujian unit implementasi rekaman untuk urutan, arah, autentikasi AAD, dan byte biner. Pengujian ini belum melakukan sesi SSH langsung atau membuktikan kelengkapan rekaman end-to-end.
- `SE01-G.py` menjalankan pengujian unit vault. Pengujian integrasi terpisah menyimpan password RDP dan kunci privat SSH, memeriksa redaksi dan isolasi perusahaan, serta mendekripsi ciphertext dengan implementasi AES-256-GCM independen. Pengujian juga memeriksa nonce, perubahan ciphertext dan AAD.
- Integrasi membutuhkan `CM01_DISPOSABLE_DATABASE=yes`, `CM01_TEST_DATABASE_URL`, dependensi fixture CM01 dan `cryptography`, serta binary backend hasil build. Gunakan hanya database uji terisolasi; fixture mengubah data dan memerlukan port 8080 kosong. Kunci acak dibuat selama pengujian dan tidak dicatat.

## Hasil Eksekusi

Perintah `python3 -m unittest osc_docs/test_flows/SE01-F.py osc_docs/test_guard/SE01-G.py` menjalankan dua pengujian unit dan melewati kelas integrasi karena database uji tidak dikonfigurasi.

## Status Verifikasi

- `passed` — Kedua pengujian unit Rust yang dipanggil suite Python lulus.
- `not run` — Integrasi penyimpanan dan dekripsi kedua jenis kredensial; database uji terisolasi tidak tersedia dalam konfigurasi sesi.
- `not run` — Sesi SSH nyata, pemeriksaan log PostgreSQL, dan perbandingan lengkap rekaman RustFS dengan aliran terminal. Kriteria penerimaan audit lengkap belum terbukti oleh eksekusi QA ini.
