# MP-MN02-QA — Uji uptime dan kedaluwarsa sertifikat

## Objektif

Memverifikasi probe HTTP, TCP, dan ICMP serta ambang dan notifikasi kedaluwarsa sertifikat MN02.

## Scope/Keputusan

Suite `osc_docs/test_flows/MN02-F.py` menjalankan uji Rust pada implementasi poller sebenarnya dan memastikan setiap filter menjalankan tepat satu uji. Uji PostgreSQL menggunakan `MN02_TEST_DATABASE_URL` untuk database terisolasi; pengguna database harus dapat membuat dan menghapus database sementara oleh sqlx. Jangan gunakan database produksi. Koneksi tersebut tidak dicatat dalam repositori.

## Hasil Eksekusi

HTTP memeriksa status yang diharapkan dan redirect, TCP serta ICMP memeriksa loopback, dan uji sertifikat memeriksa pembacaan DER serta batas warning dan critical. Uji integrasi PostgreSQL yang tersedia memeriksa persistensi, ringkasan, dan perubahan notifikasi warning ke critical, tetapi belum dijalankan pada sesi ini.

## Status Verifikasi

- `passed` — `python3 -m unittest -v osc_docs/test_flows/MN02-F.py` di luar sandbox: tiga uji lulus, satu dilewati karena `MN02_TEST_DATABASE_URL` tidak diatur.
- `not run` — verifikasi notifikasi SSL melalui PostgreSQL dan handshake HTTPS nyata. Oleh karena itu penerimaan pemicu notifikasi otomatis belum terbukti pada sesi ini.
- Percobaan di sandbox gagal karena akses jaringan loopback dibatasi; pengulangan di luar sandbox berhasil untuk HTTP, TCP, dan ICMP.
