# MP-AM03-BE — Registri perangkat toko

## Objektif

Menyediakan registri terminal pembayaran dan perangkat signage per toko, dengan pencarian EDC berdasarkan TID atau MID.

## Scope/Keputusan

- `GET /api/v1/am/store-assets` mengembalikan satu entri per toko dengan objek `company`, `area`, `store` serta daftar `edc` dan `digisign`. Akses mengikuti izin baca AM03, company aktif pengguna, serta penugasan area operasionalnya.
- Filter opsional adalah `area_id`, `store_id`, `tid`, dan `mid`. TID dan MID dicocokkan secara persis sebagai teks sehingga nol di depan tetap bermakna. Jika keduanya diberikan, satu terminal harus memenuhi kedua filter. Hasil kosong berupa `[]`.
- Gunakan `POST /api/v1/am/stores/{store_id}/equipment/{kind}` untuk membuat perangkat dan mengambil `id` dari respons 201. Gunakan `PUT` atau `DELETE` pada jalur yang sama dengan tambahan `/{id}`. Keduanya mengembalikan 204 saat berhasil. Setiap aksi memerlukan izin AM03 yang sesuai.
- Untuk `kind=edc`, kirim `bank_name` (BCA, Mandiri, BRI), `edc_model`, `connection_type` (LAN, H2H, Dial-up), `connect_target` (nilai `pos_slot` untuk kasir atau self-service di toko tersebut), `tid_code`, dan `mid_code`. Nilai bawaan `is_active` adalah `true`.
- Untuk `kind=digisign`, kirim `pc_brand`, `pc_serial_number`, `rental_status` (YA/TIDAK), dan `displays` yang berisi nol hingga dua objek dengan `brand` dan `serial_number`. Jumlah TV dihitung dari daftar. Nama merek mendukung BMax dan Aqua. Respons baca mengikuti nama kolom inventaris, termasuk `tv_unit_count` dan `tv1_serial_number`.

## Hasil Eksekusi

Router AM03 terpasang pada backend utama. Untuk basis data baru, sertakan overlay `osc_rest/compose.am03.yml` bersama Compose utama. Untuk volume yang sudah diinisialisasi, jalankan `osc_rest/src/infrastructure/am03.sql` satu kali sebagai pemilik skema. Migrasi menambahkan indeks pencarian dan relasi slot POS. Perubahan nama slot diteruskan ke EDC dan penghapusan POS mengosongkan targetnya. Target lama yang tidak cocok tetap dapat dibaca dengan `pos_id` bernilai null.

## Status Verifikasi

- `passed` — `cargo check --manifest-path osc_rest/Cargo.toml --locked --offline`.
- `passed` — uji integrasi Rust `am03_equipment::store_equipment_flow`, satu lulus.
- `not run` — berkas QA `osc_docs/test_flows/AM03-F.py` belum tersedia.
