# MP-NP01-BE — Pengelolaan virtual host Nginx

## Objektif

Menerapkan konfigurasi virtual host dari PostgreSQL, memvalidasi konfigurasi sebelum reload, serta menerbitkan dan memperbarui sertifikat melalui ACME HTTP-01.

## Scope/Keputusan

Worker `np01-worker` berjalan bersama Nginx dan Certbot dalam layanan Compose `np01`. Gunakan akun PostgreSQL dengan hak `SELECT` atas seluruh record `dat_nginx_vhost` yang dikelola instance ini. Worker mengganti seluruh konfigurasi terkelolanya dari satu hasil kueri. Daftar host kosong menghapus seluruh virtual host terkelola.

Sebelum menjalankan layanan, arahkan DNS domain ke proxy dan sediakan port publik TCP 80 dan 443. Sediakan `NP01_DATABASE_URL` melalui pengelola rahasia, `NP01_ACME_EMAIL` untuk registrasi akun, serta `NP01_ALLOWED_UPSTREAMS` berisi daftar tujuan tepercaya yang dipisahkan koma, misalnya `app.internal:8080,[::1]:8443`. Pengaktifan worker menggunakan opsi persetujuan ketentuan layanan Let's Encrypt di Certbot. Dari root repositori jalankan:

```sh
docker compose -f docker-compose.yml -f osc_rest/compose.np01.yml up -d --build np01
```

## Hasil Eksekusi

Worker membaca host aktif saat mulai dan setiap jam. Setelah kegagalan, worker mencoba kembali setelah 15 menit. Sebelum menulis konfigurasi, worker memvalidasi seluruh record serta meminta Certbot menyiapkan sertifikat tiap domain dengan `--keep-until-expiring`. Webroot HTTP-01 tersedia sejak Nginx mulai. Volume Docker menyimpan sertifikat, akun ACME, dan konfigurasi terakhir.

Generator menggunakan TLS 1.3, header keamanan, dan pengaturan HSTS, pengalihan HTTPS, WebSocket, serta pemblokiran akses dotfile sesuai record. Worker menolak direktif kustom mentah. Berkas agregat berada di `/etc/nginx/conf.d/omnisight.conf`. Kunci berkas mencegah penerapan bersamaan. Jika validasi atau perintah reload gagal, worker memulihkan berkas sebelumnya.

## Status Verifikasi

- `passed` — `cargo check --locked --manifest-path osc_rest/Cargo.toml --bin np01-worker`.
- `passed` — empat uji unit generator dan satu uji `nginx -t` dengan sertifikat lokal.
- `passed` — validasi penggabungan Compose melalui `docker compose config --quiet`.
- `passed` — build image target `np01` dan uji integrasi Docker dengan PostgreSQL 18. Worker membaca skema proyek, memanggil pengganti Certbot yang memeriksa argumen, lalu melakukan reload Nginx. Klien menerima HTTP 308, menegosiasikan TLS 1.3, dan menerima HSTS pada respons 502 dari proxy saat upstream sengaja dimatikan.
- `not run` — `osc_docs/test_flows/NP01-F.py` belum tersedia pada checkout ini.
- `not run` — penerbitan dan perpanjangan terhadap CA Let's Encrypt publik memerlukan domain uji publik yang diarahkan ke proxy.
