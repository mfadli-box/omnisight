# Backend inti Tahap 1

## Objektif

Menghubungkan sesi, isolasi tenant, audit, vault PAM, WAF, dan ingest Agent ke API berjalan.

## Scope/Keputusan

Sesi baru disimpan sebagai hash token. Pergantian tenant mengganti sesi aktif secara atomik dan memeriksa ulang syarat MFA. WAF menyimpan kategori serta pola rute yang cocok. Vault memakai AES-256-GCM dengan konteks perusahaan, entri, dan kolom sebagai data autentikasi tambahan. Feed WAF global memerlukan izin SE02 dan role `SUPERADMIN`.

## Hasil Eksekusi

Router utama menyajikan profil, daftar perusahaan dan area, pergantian konteks, logout, audit trail, penyimpanan kredensial, feed insiden, dan metrik Agent. Ingest melakukan autentikasi HMAC dan memutakhirkan heartbeat bersama metrik dalam satu pernyataan SQL.

## Status Verifikasi

- `passed` — 10 pengujian Rust dan pemeriksaan API terisolasi untuk sesi, HRIS, tenant, vault, WAF, dan telemetry.
- `not run` — enam pengujian Rust yang memerlukan layanan tambahan atau konfigurasi khusus, termasuk integrasi RustFS dan Directus.
