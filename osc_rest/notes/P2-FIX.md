# Integrasi backend Tahap 2

## Objektif

Menghubungkan REST API, WebSocket, dan worker ke alur CT01, CT02, MN01, MN02, dan NP01.

## Scope/Keputusan

Akses pengguna mengikuti perusahaan dan izin modul. Terminal lokal hanya tersedia untuk kontainer stack berlabel perusahaan, berjalan sebagai UID 65534, dan menyimpan klasifikasi audit dengan input disamarkan. Pembersihan membatasi operasi ke image dangling yang berlabel perusahaan. Worker Nginx membaca konfigurasi dan mencatat masa berlaku dari sertifikat yang dipasang.

## Hasil Eksekusi

Menambahkan inventaris dan terminal CT02, API baca uptime, penerimaan laporan HMAC Agent untuk probe dan Docker, API virtual host, serta laju disk dan jaringan dari dua sampel. Izin buat dan ubah di profil merupakan hasil irisan JWT dan grant terkini.

## Status Verifikasi

- `passed` — Build Rust dan Docker, alur integrasi HTTP, replay HMAC, pemisahan tenant, terminal, dan validasi konfigurasi Nginx.
- `not run` — Penerbitan dan perpanjangan sertifikat terhadap CA publik. Deployment bersama menggunakan TCP 443 untuk layanan lain.
