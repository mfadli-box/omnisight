# Penyelesaian OmniSight Tahap 1

## Objektif

Menjalankan build Tahap 1 di Docker dan memverifikasi alur dari login hingga dashboard, isolasi tenant, vault PAM, WAF, serta telemetri Agent.

## Scope/Keputusan

| Pemilik | Hasil kerja | Kriteria penerimaan |
| --- | --- | --- |
| ai-base | Migrasi RLS `dat_area` untuk database baru dan volume aktif | Role API tanpa konteks tidak membaca area. Grant pengguna dan penempatan Agent menentukan baris yang terbaca. |
| ai-rest | Sesi tersimpan dan dapat dicabut, pergantian tenant, audit, vault AES-256-GCM, WAF, dan ingest HMAC | Otorisasi berlaku pada setiap aksi. Kredensial vault ditulis sebagai ciphertext. Paket telemetri yang sama tidak menghasilkan baris kedua. |
| ai-site | Alur login menuju dashboard dan halaman Audit Trail, Vault PAM, Insiden Keamanan, dan Metrik Agent | Halaman memakai BFF, cookie HttpOnly, dan izin akun. |
| ai-auto | Konfigurasi loopback Compose dan pengiriman telemetri ke backend | Agent berjalan dan heartbeat terbaru tercatat. Build Windows tetap tersedia. |
| ai-docs | QA dengan PostgreSQL sementara, API, dan BFF lokal | Skenario dapat diulang tanpa data pengujian pada database aktif. |

Feed insiden lintas tenant hanya tersedia untuk `SUPERADMIN` dengan hak baca SE02. Vault mendukung penyimpanan kredensial SSH/RDP. Proxy Bastion, tunnel Agent PAM, integrasi SIEM lanjutan, dan pengujian WebSocket CT02 berada di luar verifikasi inti ini.

## Akses

Gunakan `http://localhost:36665/login` dari host Docker, lalu masuk dengan akun yang mempunyai grant perusahaan dan pilih **Buka Dashboard**. Langkah instalasi, migrasi volume yang sudah ada, dan pengulangan QA tercantum di `README.md`.

## Status Verifikasi

- `passed` — 10 pengujian Rust lokal, pengujian Go, dan kompilasi Agent Windows. Enam pengujian Rust yang membutuhkan layanan khusus tetap berstatus `not run`.
- `passed` — 23 skenario QA dengan PostgreSQL sementara dan frontend Next.js 16. Meliputi login, sesi BFF, pemilihan tenant, RLS, vault AES-256-GCM, WAF, dan ingest telemetri yang tahan replay.
- `passed` — Build Next.js 16.5 dan TypeScript. Audit paket npm melaporkan nol temuan pada lockfile yang diuji.
- `passed` — Migrasi RLS volume aktif dan ingest demo. Server **OmniSight Docker Demo** di **PT OmniSight Holding Corp / Head Office Jakarta** melaporkan heartbeat `ONLINE` dan sampel baru.

## Data demo

Akun peninjau khusus Tahap 1 punya izin baca untuk konteks tenant, audit, vault, dan metrik Agent. Kredensial acak disimpan pada berkas lokal berizin `0600`. Feed insiden global memerlukan akun administrator dengan izin SE02.

## Deploy Docker

Image `osc_rest`, `osc_site`, dan `osc_auto` dibangun serta dipasang pada proyek OmniSight. PostgreSQL menerima migrasi RLS pada volume aktif. Pembaruan container terbatas pada tiga layanan aplikasi.

`passed` — Smoke test demo pada Docker aktif. Login, Dashboard, profil, area, Audit Trail, Vault PAM, serta data CPU/RAM/disk merespons melalui BFF. Feed global menolak akun demo sesuai izin. Logout mencabut sesi.

`passed` — Halaman login HTTPS menyajikan daftar aset JavaScript yang sama dengan build Docker lokal. Pemeriksaan status akhir menemukan tujuh layanan berjalan. Enam layanan melaporkan status Docker `healthy`, sedangkan kesehatan Agent dikonfirmasi dari heartbeat dan ingest demo.
