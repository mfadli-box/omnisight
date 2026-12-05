# MP-AM01-FE — Inventaris perangkat keras dan akun digital toko

## Objektif

Menyediakan pencarian perangkat berdasarkan nomor seri dan pendaftaran akun digital per toko di `/am/hardware`.

## Scope/Keputusan

Pengguna memilih perusahaan dan area melalui pemilih konteks dashboard, lalu memilih toko berdasarkan nama atau kode. Tabel memakai nomor seri dari `dat_asset`. Data POS dan telepon operasional hanya memiliki slot atau nomor telepon sebagai referensi sehingga kolom nomor serinya menampilkan tanda pisah.

## Hasil Eksekusi

Tabel menggabungkan aset yang ditempatkan di toko, POS PC, dan telepon operasional. Pencarian mendukung potongan nomor seri tanpa membedakan huruf besar dan kecil. Formulir untuk pengguna dengan izin CREATE mendukung ShopeeFood, GoBiz, GrabMerchant, dan Gmail. BFF memvalidasi masukan dan asal permintaan. Setelah backend mengonfirmasi penyimpanan, formulir mengosongkan kata sandi.

## Status Verifikasi

- `passed` — build produksi Next.js menyelesaikan kompilasi dan pemeriksaan TypeScript.
- `passed` — Chromium pada lebar 390 piksel menguji halaman produksi dan BFF dengan API simulasi. Skenario mencakup pemilihan toko, empat jenis perangkat, pencarian nomor seri, hasil kosong, pengiriman akun Gmail, dan pengosongan kata sandi.
- `passed` — pengujian integrasi Rust dengan PostgreSQL sementara memeriksa daftar toko, penolakan area di luar hak akses, inventaris, dan penyimpanan akun terenkripsi.
