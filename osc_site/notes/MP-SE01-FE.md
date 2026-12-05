# MP-SE01-FE — Vault PAM dan terminal Bastion SSH

## Objektif

Membuka terminal Bastion SSH dari halaman vault dan menjaga kerahasiaan isian kata sandi serta kunci privat.

## Scope/Keputusan

Form memakai input kata sandi tersamar dan unggahan berkas kunci yang sudah tersedia. Backend Rust menangani enkripsi saat penyimpanan. Daftar hanya memuat metadata. Izin SE01 menentukan ketersediaan tombol tambah dan buka SSH pada UI. Backend tetap memeriksa otorisasi.

## Hasil Eksekusi

Tombol Buka SSH membuka modal xterm.js. BFF meminta tiket untuk kredensial terpilih memakai sesi HttpOnly setelah memeriksa origin. Browser menukar tiket melalui subprotokol WebSocket. Penutupan modal membatalkan permintaan tiket yang tertunda dan melepaskan koneksi serta terminal.

## Status Verifikasi

- `passed` — build produksi Next.js beserta pemeriksaan TypeScript.
- `passed` — uji Chromium dengan backend simulasi pada lebar 410 piksel mencakup input rahasia, simpan kredensial, tombol khusus SSH, penerbitan tiket melalui BFF, pengiriman input terminal, dan penutupan WebSocket.
- `not run` — koneksi ke host SSH nyata dan verifikasi enkripsi di database.
