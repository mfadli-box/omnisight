# Seed demo OmniSight

Seed ini membuat company `DEMO`, akun `demo.admin`, sembilan modul dengan satu submodul contoh per modul, izin katalog `SM/USERS:READ`, serta keanggotaan dan role `ADMIN` untuk akun demo. Skrip meminta kata sandi pemulihan melalui terminal dan menyimpan hash Argon2id.

## Cara menjalankan

Pastikan layanan `osc_base` pada proyek Compose setempat sudah berjalan dan migrasi sudah diterapkan. Jalankan dari folder ini.

```bash
python3 -m venv .venv
. .venv/bin/activate
python -m pip install argon2-cffi
python seed.py
```

Masukkan dan konfirmasi kata sandi pemulihan dengan minimal 12 karakter. Skrip memakai koneksi lokal PostgreSQL dalam container melalui `docker compose exec`. Jalankan dengan konfigurasi proyek Compose yang sama seperti saat menyalakan stack, termasuk `COMPOSE_PROJECT_NAME` jika proyek diberi nama khusus.

Skrip menulis data dalam satu transaksi. Nama company dan akun demo bersifat tetap. Jika kode `DEMO` atau username `demo.admin` sudah ada, transaksi dibatalkan agar akun yang sudah ada tidak memperoleh akses baru. Modul, submodul, dan izin katalog yang telah ada tetap dapat digunakan.

## Menampilkan company di halaman login

Salin baris `OMNISIGHT_COMPANIES` yang dicetak skrip ke `.env` pada root repo. Jika variabel ini sudah terisi, tambahkan objek company demo ke array yang ada. Jalankan ulang BFF dari root repo agar membaca konfigurasi tersebut.

```bash
docker compose up -d --no-deps osc_site
```

Buka halaman login melalui HTTPS. Pilih **OmniSight Demo** dan masukkan username `demo.admin`. Karena company demo belum dikonfigurasi untuk HRIS, antarmuka akan menawarkan pemulihan. Form login saat ini meminta isian kata sandi utama untuk melanjutkan. Gunakan teks sementara di kolom itu dan masukkan kata sandi yang Anda buat hanya di kolom **Kata sandi pemulihan**.

Keanggotaan company dipakai pada autentikasi. Role `ADMIN` dan izin katalog tersimpan untuk pengembangan otorisasi per modul, yang belum diterapkan oleh backend saat ini.
