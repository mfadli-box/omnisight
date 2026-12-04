# Verifikasi Tahap 2 OmniSight

## Objektif

Menyiapkan versi Tahap 2 yang dapat ditinjau melalui Docker untuk CT01, CT02, MN01, MN02, dan NP01.

## Scope/Keputusan

Cakupan mengikuti pengelompokan micro-prompt pada `notes.txt`. PostgreSQL, Valkey, MongoDB, dan RustFS yang berjalan dipertahankan. Penerbitan sertifikat publik memerlukan domain serta port 80/443 yang tersedia. Port 443 pada host bersama sedang digunakan layanan lain.

## Hasil Eksekusi

- CT01 dan CT02 memakai Docker Engine lokal. Pada menu **Stacks**, buka `phase2-demo`; menu **Terminal / Logs** menampilkan `omnisight-phase2-demo-worker`. Akun peninjau dapat membaca log. Operasi terminal, lifecycle, dan prune menggunakan izin eksekusi.
- MN01 menampilkan metrik dan laju Agent. MN02 menampilkan dua probe demo yang memeriksa halaman login melalui Rust dan Agent Go.
- NP01 menampilkan virtual host melalui BFF. Image worker Nginx dibangun dan konfigurasi TLS diuji di Docker. Aktivasi ACME mengikuti konfigurasi pada README.

## Status Verifikasi

- `passed` — Build Rust, Docker dan Next.js, unit test Go Linux, cross-build Windows, dan smoke test dengan sesi demo.
- `passed` — 15 kasus QA Tahap 2 dan sembilan suite regresi Tahap 1. Dua wrapper lama melewati fixture opsional. Kontrak integrasi yang dijalankan mencakup penolakan Compose, audit terminal, dan prune dengan isolasi perusahaan.
- `not run` — ACME publik dan eksekusi biner Agent pada Windows. Relay terminal host dan sinkronisasi Nginx melalui Agent tetap berupa jalur opsional yang belum terhubung pada deployment ini.
- Log Backend masih mencatat `42P01` dari antrean audit CM03 pada volume lama. Migrasi CM03 pengubah struktur tabel berada di luar deployment Tahap 2. Audit terminal CT02 diverifikasi di tabelnya sendiri.
