# MP-CM03-FE — Penjelajah Audit Trail

## Objektif

Memungkinkan pengguna menelusuri mutasi CUD dan memeriksa perubahan per entri.

## Scope/Keputusan

Halaman memakai zona waktu lokal peramban untuk kedua batas tanggal yang inklusif. Ekspor JSON mencakup seluruh hasil filter, termasuk halaman lain. Nama pengguna berasal dari `user_name`; bila kosong, halaman menampilkan “Tidak tercatat”. Kode menu yang kosong menggunakan nama sumber daya sebagai label modul.

## Hasil Eksekusi

Halaman `/cm/audit-trail` tersedia melalui tautan setelah login. Tabel mendukung pencarian pengguna, filter modul dan aksi, serta inspeksi snapshot sebelum dan sesudah. Modal mencantumkan kolom tingkat pertama yang nilainya berbeda. Tampilan dan ekspor menyamarkan UUID.

BFF meneruskan sesi ke `GET /api/v1/cm/audit-trail?actions=CREATE%2CUPDATE%2CDELETE`. Ini kontrak integrasi yang diusulkan. Backend Rust saat pengerjaan belum menyediakan endpoint baca tersebut. Respons yang diharapkan adalah objek `data` berisi array lengkap mutasi yang boleh dibaca oleh sesi aktif, dengan snapshot yang sudah disamarkan oleh backend. Skema baris ada di `src/validations/audit.schema.ts`. Filter dan paginasi dilakukan setelah respons diterima.

## Status Verifikasi

- `passed` — Build produksi Next.js dan pemeriksaan tipe.
- `passed` — Chromium dengan BFF produksi dan upstream simulasi 12 entri. Pengujian mencakup pengalihan tanpa sesi, respons 401/403, paginasi, kombinasi filter, hasil kosong, inspeksi modal, penyamaran UUID di tampilan dan unduhan JSON hasil filter.
- `not run` — Integrasi data aktual dan otorisasi lintas perusahaan menunggu endpoint baca backend.
