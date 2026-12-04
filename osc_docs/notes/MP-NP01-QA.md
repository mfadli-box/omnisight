# MP-NP01-QA — Uji konfigurasi Nginx dan SSL

## Objektif

Memeriksa konfigurasi virtual host NP01, penolakan injeksi, dan pengaturan HSTS.

## Scope/Keputusan

Suite flow memanggil uji Rust generator yang sebenarnya dan memastikan setiap filter menjalankan satu uji. Pemeriksaan sintaks menjalankan `nginx -t` dengan sertifikat sementara dan membutuhkan `nginx` dengan dukungan SSL serta `openssl` di PATH. Suite guard mengompilasi modul generator aktual dengan `rustc` dan menguji input domain, host, scheme, serta port; HSTS diperiksa pada konfigurasi HTTP dan HTTPS, termasuk pencegahan override dari upstream.

## Hasil Eksekusi

Rollback saat validasi gagal dan urutan validasi sebelum reload lulus. Kasus injeksi, upstream yang tidak diizinkan, TLS 1.3, dan konfigurasi HSTS lulus. Uji sintaks Nginx dilewati karena binari `nginx` tidak tersedia di lingkungan sesi ini. HSTS diperiksa pada konfigurasi yang dihasilkan, bukan melalui respons HTTPS langsung.

## Status Verifikasi

- `passed` — `python3 -m unittest -v osc_docs/test_flows/NP01-F.py`: dua uji lulus, satu dilewati.
- `passed` — `python3 -m unittest -v osc_docs/test_guard/NP01-G.py`: satu uji Python menjalankan dua uji Rust yang lulus.
- `not run` — `nginx -t` dan pemeriksaan header melalui koneksi HTTPS pada sesi ini; kriteria penerimaan sintaks belum terbukti oleh suite ini. Setelah memasang Nginx dengan dukungan SSL dan OpenSSL, jalankan kembali suite flow dan pastikan tidak ada uji yang dilewati.
