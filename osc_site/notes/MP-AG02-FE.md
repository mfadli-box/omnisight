# MP-AG02-FE · Laporan kerja AI dan antrean Directus

## Objektif

Membuka dokumen kerja dari dashboard AG02 dan memungkinkan operator mempercepat pengiriman laporan ke Directus.

## Scope/Keputusan

Halaman `/ag/work-log` menampilkan laporan perusahaan aktif, termasuk laporan yang belum masuk antrean. Operator dapat membuka pratinjau Markdown atau beralih ke tampilan sumber. Viewer menyamarkan UUID, mengabaikan HTML mentah, dan menampilkan teks alternatif untuk gambar.

## Hasil Eksekusi

Tabel menampilkan status, jumlah percobaan ulang, dan jadwal berikutnya dalam halaman berisi maksimal 50 entri. Tombol Force Sync tersedia bagi pemegang izin AG02 EXECUTE pada entri berstatus PENDING atau FAILED. Setelah API menerima permintaan, halaman memuat ulang antrean. Gunakan Perbarui antrean untuk melihat hasil pemrosesan worker.

## Status Verifikasi

- `passed` — build produksi Next.js dan pemeriksaan tipe.
- `passed` — Chromium pada viewport 390 × 844 membuka dokumen melalui Next.js, API Rust, dan PostgreSQL sementara. Uji memeriksa judul Markdown, tampilan sumber, penutupan dengan Escape, dan perubahan FAILED menjadi PENDING setelah Force Sync.
- `not run` — pengiriman lanjutan dari worker ke CMS Directus dalam sesi ini.
