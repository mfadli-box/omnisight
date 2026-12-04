# QA OmniSight Tahap 1

## Objektif

Memverifikasi Tahap 1 dengan data uji terisolasi dan memeriksa akses demo setelah deploy.

## Scope/Keputusan

`phase1_docker.py` menjalankan PostgreSQL sementara. Fixture memakai data acak dan pengujian login melalui Next.js. API uji berjalan sebagai `omnisight_app` agar perilaku RLS ikut teruji.

## Hasil Eksekusi

Suite mencakup sesi dan pencabutannya, login HRIS, perpindahan tenant, akses baris sebagai role API, penyimpanan vault, audit blokir WAF, ingest HMAC, dan replay telemetri.

## Status Verifikasi

- `passed` — 23 skenario QA pada PostgreSQL sementara setelah pemutakhiran Next.js.
- `not run` — pengujian integrasi Bastion SSH/RDP, CT02, dan SIEM eksternal.
- `passed` — Smoke test pada Compose aktif. Menu demo menerima sesi BFF, metrik Agent tersedia, feed global menolak akun peninjau, dan sesi ditolak setelah logout.
