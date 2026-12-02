# MP-CM00-FE — Shell dashboard

## Objektif

Menyatukan navigasi dashboard, konteks perusahaan dan area, profil akun, dan status koneksi agen.

## Scope/Keputusan

- Mengikuti seluruh 20 kode submodul yang dirinci dalam delapan grup di micro-prompt. Halaman modul yang belum diimplementasikan menampilkan status ketersediaan.
- BFF menggunakan endpoint profil dan tenant sesuai micro-prompt. Untuk integrasi yang belum memiliki kontrak di checkout ini, frontend mengasumsikan pembaruan profil melalui `PATCH /api/v1/auth/me`, pencabutan sesi melalui `POST /api/v1/auth/logout`, dan status agen melalui WebSocket `/api/v1/agents/status`.
- Respons profil dan daftar tenant menggunakan pembungkus `data`. Bentuk bidang yang diterima terdokumentasi dalam `src/validations/shell.schema.ts`. Setelah peralihan, frontend membaca ulang profil, izin dan konteks aktif dari server.
- Jika endpoint profil mengembalikan 404, halaman Audit Trail tetap menggunakan sesi dan otorisasi API yang sudah ada. Pemilih tenant dan menu berbasis izin menunggu data profil.

## Hasil Eksekusi

Sidebar menyimpan preferensi desktop, menyediakan menu seluler, dan menyaring tautan sesuai izin baca. Header menampilkan jejak halaman, status WebSocket dan menu akun. Peralihan tenant memuat ulang data halaman dalam dokumen yang sama. Logout menghapus cookie lokal dan mengarahkan pengguna ke halaman masuk. Halaman masuk menampilkan pemberitahuan jika pencabutan sesi server belum terkonfirmasi.

## Status Verifikasi

- `passed` — Build produksi Next.js, termasuk pemeriksaan tipe.
- `passed` — Uji BFF dengan backend simulasi lokal untuk sesi, pembatasan origin, header konteks, rotasi cookie, dan logout.
- `passed` — Chromium headless dengan backend simulasi untuk filter tautan, persistensi sidebar, navigasi seluler, pengalihan perusahaan tanpa reload dokumen, indikator WebSocket, kompatibilitas Audit Trail dan logout.
- `not run` — Integrasi penuh dengan backend Rust dan pencabutan sesi Valkey. Handler profil, daftar tenant, peralihan, logout, dan WebSocket status agen belum tersedia di checkout ini.
