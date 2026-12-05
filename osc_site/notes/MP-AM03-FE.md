# MP-AM03-FE — Inventaris perangkat toko

## Objektif

Menampilkan terminal EDC per kasir serta pemutar DigiSign dan TV yang terdaftar di toko.

## Scope/Keputusan

Halaman `/am/store-assets` menggunakan izin baca AM03. Pilihan perusahaan dan area berasal dari konteks dashboard. Pengguna memilih toko melalui nama atau kode toko. Status DigiSign mengikuti data inventaris berupa status sewa pemutar dan daftar TV.

## Hasil Eksekusi

Kartu EDC memuat bank, model, koneksi, MID, TID, dan status aktif. Terminal yang belum memiliki target kasir ditampilkan dalam kelompok tersendiri. Panel DigiSign menampilkan merek dan nomor seri pemutar serta TV. BFF meneruskan konteks perusahaan dan area ke API Rust dan memvalidasi respons sebelum mengirim data ke browser.

## Status Verifikasi

- `passed` — build produksi Next.js beserta pemeriksaan TypeScript.
- `passed` — Chromium melalui BFF dengan API simulasi. Pengujian memeriksa konteks perusahaan dan area, tiga bank di dua kasir, pemutar BMax dan TV Aqua, serta pergantian ke toko kosong.
- `not run` — pengujian integrasi dengan API Rust dan basis data aktif.
