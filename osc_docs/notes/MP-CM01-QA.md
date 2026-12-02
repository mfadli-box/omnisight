# MP-CM01-QA

## Objektif
Menyusun dan menjalankan pengujian fungsional serta keamanan autentikasi CM01.

## Scope/Keputusan
Suite menggunakan server backend nyata, database PostgreSQL khusus uji dan HRIS tiruan lokal. Nilai kredensial, kunci JWT dan secret TOTP dibuat acak saat runtime. Pengujian menolak berjalan tanpa `CM01_DISPOSABLE_DATABASE=yes` dan `CM01_TEST_DATABASE_URL` karena membuat dan menghapus data fixture. Gunakan hanya database terisolasi yang telah menerapkan skema `osc_base/init` dan jangan gunakan data produksi. Port 8080 harus tersedia. Dependensi Python: `psycopg` versi 3 dan `argon2-cffi`.

## Hasil Eksekusi
Pada 2 Desember 2026, kedua suite dijalankan menggunakan container PostgreSQL sementara yang terisolasi dan skema `osc_base/init`. Tujuh tes fungsional dan tiga tes keamanan lulus. Container sementara dihentikan setelah pengujian. Dependensi Python dipasang di direktori sementara; kredensial uji dibuat secara acak saat runtime. Cargo unit test backend juga lulus, termasuk parsing XML dan logika fallback/penolakan.

## Status Verifikasi
- `passed`: `python3 -m py_compile` untuk berkas suite; `cargo build --offline --manifest-path osc_rest/Cargo.toml`; `cargo test --offline --manifest-path osc_rest/Cargo.toml --lib` (3 tes); `python3 -m unittest osc_docs/test_flows/CM01-F.py` (7 tes); `python3 -m unittest osc_docs/test_guard/CM01-G.py` (3 tes).

## Menjalankan ulang
Siapkan database PostgreSQL kosong yang terisolasi dengan skema proyek, instal dependensi Python, lalu jalankan `cargo build --manifest-path osc_rest/Cargo.toml`. Set `CM01_TEST_DATABASE_URL` melalui environment secara aman dan `CM01_DISPOSABLE_DATABASE=yes`, kemudian jalankan `python3 -m unittest osc_docs/test_flows/CM01-F.py` dan `python3 -m unittest osc_docs/test_guard/CM01-G.py`. Jangan mencatat URL database atau nilai rahasia dalam file repositori.
