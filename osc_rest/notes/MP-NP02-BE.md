# MP-NP02-BE — Alokasi IP per subnet

## Objektif

Mencari alamat yang tersedia, memetakan MAC ke IP, mengelola status alokasi, dan mengaudit klaim ganda pada subnet aktif milik perusahaan.

## Scope/Keputusan

Semua rute berawalan `/api/v1/np/ipam/subnets/{id}`. JWT dan izin menu NP02 menentukan aksi. Subnet dengan area memerlukan akses operasional ke area tersebut.

| Metode dan rute relatif | Izin | Perilaku |
| --- | --- | --- |
| `GET /available` | READ | Mengembalikan CIDR, gateway, batas host, dan `available_ip` terkecil. Nilainya `null` jika penuh. Pembacaan ini tidak memesan alamat. |
| `GET /allocations` | READ | Menampilkan hingga 256 baris terurut. Filter `mac_address` menerima format PostgreSQL dan kursor `after` menerima IP terakhir dari halaman sebelumnya. |
| `POST /allocations` | CREATE | Menerima `ip_address`, serta `mac_address` dan `status` opsional. Default status adalah `ALLOCATED`. Berhasil mengklaim alamat baru atau `FREE` menghasilkan 201. |
| `PATCH /allocations/{ip}` | UPDATE | Menerima `status` untuk alokasi yang ada. Status `FREE` melepas MAC. Untuk mengklaim kembali alamat bebas, gunakan POST. |

Pilihan status lainnya adalah `RESERVED`, `DHCP_DYNAMIC`, dan `STALE`. Pencarian melewati gateway dan semua alamat berstatus selain `FREE`. Pada IPv4 hingga /30, alamat jaringan dan broadcast juga dikecualikan. Kedua ujung /31 dan alamat tunggal /32 mengikuti aturan gateway. IPv6 menggunakan seluruh rentang CIDR dengan pengecualian gateway.

## Hasil Eksekusi

Constraint unik PostgreSQL dan operasi atomik mencegah dua klaim aktif atas IP yang sama dalam satu subnet. Jika IP sudah digunakan, transaksi menyimpan MAC saat ini dan MAC permintaan pada partisi audit sebelum API mengirim 409.

Untuk volume baru, gunakan override `osc_rest/compose.np02.yml` bersama Compose utama. Untuk volume lama, terapkan `osc_rest/src/infrastructure/np02.sql` sekali dengan pemilik skema sebelum memakai backend baru. Migrasi menormalkan mask INET lama. Jika dua baris pada subnet yang sama mewakili host yang sama dengan mask berbeda, transaksi migrasi dibatalkan agar operator dapat merekonsiliasi kepemilikannya.

## Status Verifikasi

- `passed` — `cargo check --offline --manifest-path osc_rest/Cargo.toml`.
- `passed` — uji integrasi `np02_ipam` menggunakan router Axum, role aplikasi, dan PostgreSQL 18 sementara. Dua klaim serentak menghasilkan 201 dan 409. Pencarian berdasarkan MAC mengembalikan pemenang. Pelepasan dan klaim ulang, MAC tidak valid, batas IPv4, subnet penuh, serta IPv6 /0 dan /127 turut diuji.
- `passed` — kueri terpisah pada basis data uji menemukan tepat satu audit konflik dengan dua MAC berbeda di partisi bulanan.
- `not run` — berkas QA `osc_docs/test_flows/NP02-F.py` belum tersedia.
