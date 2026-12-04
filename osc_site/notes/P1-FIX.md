# Dashboard Tahap 1 dan pemutakhiran dependensi

## Objektif

Menyediakan alur login ke Dashboard dan halaman operasional untuk data demo.

## Scope/Keputusan

Dashboard menampilkan tautan berdasarkan izin akun. BFF memakai cookie HttpOnly, validasi Zod, dan pemeriksaan origin untuk mutasi. Frontend berpindah ke Next.js 16, React 19, Zod 4, dan Node.js 22 setelah audit menemukan advisori pada dependensi awal. Validator tetap menerima UUID kanonis dari data demo yang sudah ada.

## Hasil Eksekusi

Halaman Audit Trail, Vault PAM, Insiden Keamanan, dan Metrik Agent tersambung ke API. Dashboard dan BFF untuk login, profil, serta pilihan perusahaan memakai API request asinkron Next.js.

## Status Verifikasi

- `passed` — build produksi, pemeriksaan TypeScript, audit npm dengan nol temuan, dan login melalui BFF pada PostgreSQL sementara.
- `passed` — Smoke test pada frontend Docker. Akun demo masuk dari origin lokal, membuka Dashboard, membaca profil, area, audit dan vault, melihat metrik, serta keluar dengan pencabutan sesi.
