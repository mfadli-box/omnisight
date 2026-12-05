# MP-AM01-BE — Inventaris perangkat dan akun merchant

## Objektif

Mengelola perangkat operasional per toko, menyimpan password merchant dengan AES-256-GCM, dan menyajikan nilai buku aset.

## Scope/Keputusan

Rute berikut menggunakan prefiks `/api/v1/am/stores/{store_id}`. Setiap aksi memerlukan izin AM01, keanggotaan perusahaan, dan grant area toko. Jika sesi memilih area, toko harus berada di area tersebut.

| Metode dan rute | Izin | Kontrak |
| --- | --- | --- |
| `GET /hardware` | READ | Mengembalikan daftar `pos`, `telephony`, dan `assets`. |
| `POST /hardware` | CREATE | Membuat perangkat dan mengembalikan `id` dengan status 201. |
| `PUT /hardware/{kind}/{id}` | UPDATE | Mengganti data perangkat. Jenis di badan permintaan harus cocok dengan rute. |
| `DELETE /hardware/{kind}/{id}` | DELETE | Menghapus perangkat dalam toko dan mengembalikan 204. |
| `GET /accounts` | READ | Mengembalikan `id`, `account_type`, dan `username`. |
| `POST /accounts` | CREATE | Menerima `account_type`, `username`, dan `password`. Mengembalikan 201 dan `id`. |
| `POST /accounts/{id}/reveal` | EXECUTE | Mengembalikan `password` dengan header `Cache-Control: no-store`. |

Untuk `kind=pos`, kirim `pos_slot`, `pc_model`, `ram_capacity`, dan `printer_model`. Untuk `kind=telephony`, kirim `ip_address`, `phone_type`, dan `phone_number` serta `phone_imei` bila tersedia. Kedua jenis mendukung `is_active` dengan nilai awal `true`.

## Hasil Eksekusi

- Inventaris memakai `dat_store_pos` untuk PC dan printer per slot POS serta `dat_store_telephony` untuk HP operasional. Data keuangan berasal dari `dat_asset` dengan penempatan aktif di `trx_asset_assignment`.
- Nilai buku berkurang proporsional terhadap jumlah hari sejak tanggal beli hingga akhir umur manfaat kalender. Sebelum tanggal beli nilainya sebesar biaya perolehan. Setelah umur manfaat habis nilainya sebesar nilai residu. Perhitungan menggunakan sen dan membulatkan sekali ke sen terdekat.
- Vault memakai nonce acak untuk setiap enkripsi dan mengikat ciphertext pada perusahaan, toko, dan ID akun. Middleware audit melewati badan permintaan pendaftaran akun.
- Untuk Docker Compose, gabungkan `docker-compose.yml` dengan `osc_rest/compose.am01.yml` dan sediakan `AM01_ENCRYPTION_KEY` dari pengelola rahasia. Nilainya berupa 32 byte acak dalam Base64 standar dan harus tetap tersedia untuk membuka data lama. Tanpa kunci, operasi pendaftaran dan pembukaan password mengembalikan 503 untuk toko yang dapat diakses.

## Status Verifikasi

- `passed` — `cargo check --offline --locked` dan build binary `osc-rest`.
- `passed` — suite pustaka Rust mencatat 20 lulus dan 6 diabaikan. Uji uptime yang memerlukan socket loopback lulus saat dijalankan dengan akses tersebut.
- `passed` — tes integrasi `am01_inventory` menggunakan PostgreSQL 18 sementara, skema proyek, dan role `omnisight_app`. Tes memeriksa CRUD kedua jenis perangkat, nilai residu dari penempatan aset, penolakan akses lintas perusahaan, penyimpanan ciphertext, metadata akun, serta pembukaan password dengan izin EXECUTE.
- `not run` — berkas `osc_docs/test_flows/AM01-F.py` belum tersedia di workspace.
