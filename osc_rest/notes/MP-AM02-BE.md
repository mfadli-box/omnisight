# MP-AM02-BE — Penempatan server pada rak 42U

## Objektif

Mengelola posisi fisik server, menolak benturan antarunit, dan menghitung estimasi daya serta berat per kabinet.

## Scope/Keputusan

Server fisik menggunakan identitas inventaris `dat_asset.asset_id`. Sesuai pemetaan AM02 dalam `WORKFLOW.md`, kabinet berasal dari `dat_rack_frame` dan posisi berasal dari `trx_rack_unit_assignment`. Kabinet mengikuti perusahaan pusat data. Satu aset memiliki satu lokasi fisik, dan setiap U hanya dapat ditempati satu aset termasuk untuk penempatan dari sisi belakang.

Pada basis data yang sudah berisi data, terapkan `osc_rest/src/infrastructure/am02.sql` satu kali dengan peran migrasi sebelum mengaktifkan API. Migrasi bersifat transaksional. Jika posisi lama tumpang tindih, aset terpasang di beberapa kabinet, atau penempatan melampaui U42, migrasi dibatalkan dan data terkait perlu dikoreksi. Untuk volume PostgreSQL baru, gunakan `docker-compose.yml` bersama `osc_rest/compose.am02.yml` agar skrip dijalankan setelah bootstrap.

## Hasil Eksekusi

Semua rute memakai prefiks `/api/v1/am/racks` dan memeriksa izin AM02 sesuai aksi.

| Metode dan rute relatif | Hasil |
| --- | --- |
| `GET /` (prefiks tanpa garis miring akhir) | Daftar kabinet perusahaan aktif dalam sesi. |
| `GET /{rack_id}` | Peta JSON dengan `slots` berurutan dari U tertinggi hingga U1. Slot kosong memiliki `placement: null`. |
| `POST /{rack_id}/placements` | Membuat penempatan dan mengembalikan `201` beserta `asset_id`. |
| `PUT /{rack_id}/placements/{asset_id}` | Mengganti posisi dan estimasi beban dalam kabinet, mengembalikan `204`. |
| `DELETE /{rack_id}/placements/{asset_id}` | Melepas aset dan mengembalikan `204`. |

Contoh badan POST di bawah menggunakan penanda untuk ID aset. PUT memakai badan yang sama tanpa `asset_id`.

```json
{"asset_id":"<asset_id>","start_u_position":41,"u_height":2,"power_draw_watts":420,"weight_kg":12.125}
```

Posisi dimulai dari U1 dan dibatasi oleh tinggi kabinet hingga U42. Konflik posisi atau aset ganda menghasilkan `409`. Rentang atau estimasi beban yang tidak valid menghasilkan `422`. Batas rentang eksklusif PostgreSQL melindungi penempatan serentak.

`total_power_watts` dan `total_weight_kg` menjumlahkan estimasi yang diketahui satu kali per aset. `missing_power_count` dan `missing_weight_count` menunjukkan banyaknya aset lama yang estimasinya belum tersedia. `power_over_capacity` dan `weight_over_capacity` membandingkan jumlah yang diketahui dengan kapasitas kabinet.

## Status Verifikasi

- `passed` — `cargo check --offline --locked` dan uji unit batas U, termasuk input bilangan ekstrem.
- `passed` — uji integrasi Rust `am02_racks` pada PostgreSQL 18 sementara dengan skema dan seed proyek serta peran `omnisight_app`. Migrasi berhasil. API mengembalikan 42 slot, menghitung satu aset 2U sebagai 420 W dan 12,125 kg, serta menandai kelebihan daya pada kabinet 400 W. Pemindahan dan penghapusan membebaskan slot. Dua permintaan bersamaan pada U yang sama menghasilkan satu 201 dan satu 409.
- `not run` — berkas penerimaan QA `osc_docs/test_flows/AM02-F.py` belum tersedia saat verifikasi.
