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

## Revisi halaman Terminal Bastion

- Menu SecOps memuat **Vault PAM** dan **Terminal Bastion** dengan izin SE01. Halaman Terminal Bastion menampilkan sesi aktif, riwayat, dan pemutar ulang untuk rekaman SSH yang dapat diakses.
- **Connect SSH** membuka terminal web. **Connect RDP** membuka modal unduhan berkas `.rdp` untuk aplikasi Remote Desktop. Pengguna mengautentikasi koneksi pada klien RDP. Sesi klien tersebut berjalan di luar perekaman Bastion.
- Playback menampilkan keluaran TTY secara berurutan dan menandai input operator tanpa mengirim isi input ke browser. Arsip lama menyimpan nomor urut frame, sehingga pemutaran memakai interval tetap.
- `passed` — Uji SSH ujung-ke-ujung terhadap server fixture lokal dan rekaman terenkripsi di RustFS Docker sementara. Pemeriksaan mencakup sesi aktif, pagination replay, scope perusahaan, dan unduhan RDP tanpa rahasia.
- `not run` — Koneksi ke host RDP operasional dari aplikasi Remote Desktop.
- `passed` — Chromium pada 320, 390, dan 1440 piksel untuk form tersamar, Connect SSH, unduhan RDP, navigasi Bastion, serta replay dan audit TTY.
