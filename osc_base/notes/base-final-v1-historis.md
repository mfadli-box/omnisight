> Arsip historis sebelum pembangunan ulang 16 Desember 2026. Versi, tautan, seed, nama kolom, dan hasil uji di bawah menggambarkan stack lama. Gunakan catatan 20261216-001.md dan panduan REST untuk kondisi aktif.

# Basis Data OmniSight V1

Pembaruan 16 Desember 2026. Dokumen ini menghimpun 12 catatan pengerjaan `osc_base/notes/` dari rangkaian 7–16 Desember 2026.

## Objek

[final-v1.sql](../migrations/final-v1.sql) adalah skema awal PostgreSQL 16 untuk OmniSight. Skema ini mencakup master perusahaan, area, dan pengguna, autentikasi serta RBAC, telemetri dan CMDB, Settings, gateway MCP dan reverse proxy, monitoring dan alerting, SIEM, PAM, audit, DMS, biaya, tiket, dan pelaporan.

## Lingkup dan keputusan

### Bootstrap dan volume

- [Dockerfile](../Dockerfile) memakai `postgis/postgis:16-3.6-alpine` dan menyalin skema ke `/usr/local/share/omnisight/final-v1.sql`. Pada inisialisasi volume kosong, [900-bootstrap.sh](../900-bootstrap.sh) menjalankan skema dan menetapkan kata sandi `omnisight_user` dari `/run/secrets/db_password` dalam satu transaksi dengan `ON_ERROR_STOP`. Role aplikasi memiliki `LOGIN`, `NOSUPERUSER`, dan `NOBYPASSRLS`.
- Skema V1 ditujukan untuk volume baru. Memulai ulang container dengan volume yang sudah diinisialisasi tidak menerapkan skema atau seed init lagi. Perubahan volume lama memerlukan migrasi sesuai versi skema asal. Migrasi bernomor, skrip upgrade lama, dan down migration skema awal tersedia sebagai riwayat di [arsip database](../../osc_temp/osc_base/). Down migration arsip tidak mencakup seluruh V1.
- Definisi akhir kolom, tipe, dan constraint berada dalam `CREATE TABLE` jika dependensinya sudah tersedia. `ALTER TABLE` tetap dipakai untuk RLS, mode `ALWAYS` trigger audit, dan foreign key versi aktif DMS yang baru dapat dipasang setelah dokumen dan versi tersedia.

### Isolasi tenant, autentikasi, dan RBAC

- `dat_user` menyimpan identitas global dengan username unik. Akses pengguna dalam perusahaan dibatasi melalui `trx_user_company_access`. Sesi di `trx_auth_session` dan penugasan di `trx_user_company_role` merujuk ke pasangan pengguna dan perusahaan yang terdaftar. Trigger penugasan memeriksa cakupan role. Role lokal terikat perusahaan pemilik, sedangkan role global dapat ditugaskan lintas perusahaan melalui keanggotaan yang sah.
- Role runtime tunduk pada RLS. Backend memvalidasi sesi dan keanggotaan sebelum menetapkan `omnisight.company_id` dalam transaksi. Kebijakan berbasis perusahaan menutup akses saat konteks tersebut kosong. Kebijakan yang juga membaca `omnisight.area_id` memakai area kosong sebagai cakupan perusahaan. Filter area tidak menggantikan pengecekan akses pengguna.
- `dat_user.backup_password_hash` adalah kolom tulis opsional dengan constraint format PHC Argon2id versi 19. Aplikasi membuat dan memverifikasi hash. `mfa_secret_encrypted` menyimpan rahasia MFA terenkripsi. `user_id`, `password_hash`, `mfa_secret`, dan `mfa_enabled` adalah kolom terhitung. Penempatan utama memakai pasangan `primary_company_id` dan `primary_area_id` dengan foreign key `MATCH FULL`. Akun HRIS wajib memiliki penempatan utama. Endpoint HRIS perusahaan disimpan di `dat_company.hris_url`.
- Tabel fisik katalog submodul dan penugasan adalah `dat_sub_module` dan `trx_user_company_role`. View kompatibilitas `dat_submodule` dan `trx_user_role` memakai `security_invoker`. View penugasan menampilkan baris aktif. Matriks `trx_role_permission` menyimpan lima aksi per `(role_id, sub_module_id)` dengan default `false`. `trx_role_permission_legacy` tetap tersedia untuk struktur izin berbasis `permission_id` dan kosong pada bootstrap V1.
- Hak role runtime mencakup akses matriks RBAC sesuai RLS. Akses `SELECT` langsung ke `trx_summary_daily` dan `dat_store_account.password_encrypted` tidak diberikan. `trx_telemetry_latest` dan `trx_telemetry_nonce` memakai identitas agen. Ingest yang terkait perusahaan disimpan terpisah di `trx_agent_telemetry` dengan foreign key `(company_id, agent_id)` ke `dat_agent` dan RLS perusahaan.

### Settings, CMDB, dan katalog

- `dat_company` dan `dat_area` memakai `id`, `code`, dan `name` sebagai kolom tulis. Settings membaca kolom terhitung seperti `company_id`, `company_code`, `company_name`, `hris_link`, `area_id`, `area_code`, dan `area_name`. `dat_area.company_id` merujuk ke kolom unik `dat_company.company_id`. Kode area unik per perusahaan. Kedua master memiliki `is_active`, `created_at`, `updated_at`, dan trigger pembaruan waktu. Perubahan perusahaan melalui Settings memerlukan sesi serta izin `SM00` dan role platform `SUPER_ADMIN`. Hak tulis langsung role runtime berlaku pada kolom area yang diberi grant, termasuk `is_active`, dengan RLS dan trigger yang berlaku.
- Store dan IPAM memakai penugasan area di `trx_user_area_access`. Server memakai keanggotaan perusahaan. Kueri mereka juga memerlukan `omnisight.user_id`. Foreign key komposit memastikan toko dan subnet memakai area dari perusahaan yang sesuai. `store_code` adalah primary key global. Kebijakan aset turunan mengikuti visibilitas toko induk. IPAM operasional menggunakan `AM06` pada [GET /api/v1/cmdb/ipam](../../osc_rest/src/modules/cmdb/routes.rs).
- Kode aktif Privileged Access adalah `PM` dengan submodul `PM01`. Telemetry memakai `TL`. Akses pengguna dan role pada Settings terdaftar sebagai `SM01` dan `SM02`. Audit Trail Viewer memakai `SM03`.

| Kode | Submodul AM | Rute katalog |
| --- | --- | --- |
| `AM01` | Asset Tracking | Kosong |
| `AM02` | DCIM & IPAM | Kosong |
| `AM03` | Hardware Lifecycle | Kosong |
| `AM04` | Server | `/cmdb/servers` |
| `AM05` | Aset Toko | `/cmdb/stores` |
| `AM06` | IPAM | `/cmdb/ipam` |
| `AM07` | Digisign | `/cmdb/digisign` |

### Agregasi, pemeliharaan, dan pemulihan

- Trigger tingkat pernyataan pada `log_activity` dan `log_system_event` mencatat pasangan perusahaan dan tanggal UTC yang terdampak oleh `INSERT`, `UPDATE`, atau `DELETE` ke `trx_summary_pending`. `fn_refresh_pending_summaries(integer)` memakai penguncian transaksi dan memproses 20 pasangan secara bawaan. `fn_aggregate_daily_summary(uuid, date)` menghitung ulang `log.activity.count` dan `log.system_event.count` untuk satu hari, lalu membangun ulang ringkasan bulannya dari data harian. `area_id IS NULL` menyatakan total perusahaan, termasuk log tanpa area. `UNIQUE NULLS NOT DISTINCT` menjaga satu baris per metrik, periode, dan lingkup.
- [run_aggregation.sh](../scripts/run_aggregation.sh) memanggil `fn_refresh_pending_summaries(20)` untuk satu batch. Jalankan secara manual atau lewat penjadwal host. Contoh cron lama dengan jalur checkout absolut telah dihapus. Agregasi laporan pada `trx_report_summaries_daily` dan `trx_report_summaries_monthly` memakai worker tersendiri.
- [backup_restore.sh](../scripts/backup_restore.sh) membungkus `pg_dump` format custom dengan GnuPG AES-256. Atur `BACKUP_PASSPHRASE_FILE` ke berkas passphrase arsip. Restore memverifikasi dan mendekripsi arsip sebelum memeriksa bahwa database tujuan kosong. `pg_restore` berjalan dalam satu transaksi. Restore lintas cluster memerlukan role yang dirujuk oleh pemilik objek dan ACL.
- [reset_superadmin.sh](../scripts/reset_superadmin.sh) memprovisi atau mengganti kata sandi pemulihan `superadmin` melalui terminal, lalu mencabut sesi akun tersebut pada seluruh perusahaan. Skrip dapat memakai Python dan Argon2 dari `.venv` proyek.
- Ketiga skrip memakai layanan Compose `osc_base` dan koneksi admin melalui soket `/var/run/postgresql` dengan autentikasi `peer` sesuai [HBA pengembangan](../../osc_dev/pg_hba.conf). Nama database diambil dari `POSTGRES_DB` dalam container. Backup dan restore juga menerima nama database eksplisit.

```bash
bash osc_base/scripts/run_aggregation.sh
```

### Audit trail

- `log_audit_trail` dipartisi bulanan berdasarkan `created_at` dengan batas UTC. Primary key `(log_id, created_at)` menyertakan kunci partisi. Indeks mendukung penyaringan menurut perusahaan, pengguna, atau modul dan waktu. `user_id` dapat kosong untuk aktivitas sistem. `http_status` bersifat opsional dengan rentang 100–599.
- Role runtime membaca dan menambahkan baris melalui tabel induk sesuai RLS perusahaan. Trigger dalam mode `ALWAYS` menolak `UPDATE`, `DELETE`, dan `TRUNCATE`, termasuk pernyataan yang tidak mencocokkan baris. Pemilik objek dan superuser tetap dapat mengubah DDL. Proteksi ini berlaku di PostgreSQL dan tidak menyediakan penyimpanan WORM terhadap administrator database.
- Bootstrap menyiapkan partisi Desember 2026, bulan berjalan, dan bulan berikutnya. Akun pemeliharaan dengan hak yang diperlukan dapat memanggil `public.rotate_audit_partitions()` sebelum pergantian bulan UTC atau `public.create_monthly_audit_partition(date)` untuk bulan tertentu. Pembuatan partisi memakai advisory lock, idempoten, dan mempertahankan partisi lama.

## Hasil pada bootstrap V1

| Cakupan | Hasil pada database kosong |
| --- | --- |
| Objek aplikasi | 69 tabel induk atau tabel reguler di `public`, dengan 59 memakai RLS dan `FORCE ROW LEVEL SECURITY`. Hitungan mengecualikan partisi turunan dan tabel PostGIS `spatial_ref_sys`. |
| Perusahaan dan area | `CORP-HQ` dengan `AREA-HQ-DC`, serta `RETAIL-WEST` dengan `AREA-JKT-STORE` dan `AREA-BDG-STORE`. |
| Akun awal | `superadmin` dan `admin.west` tanpa hash pemulihan atau endpoint HRIS bawaan. `superadmin` memiliki role lokal `ROLE_SUPER_ADMIN` dan role global `SUPER_ADMIN` pada kedua perusahaan. |
| Katalog dan izin | 13 modul, 25 submodul, 80 definisi izin aksi, 10 role lokal, empat role global, dan 101 baris matriks RBAC. |
| Fixture | Bootstrap skema belum mengisi toko, agen demo, atau sampel audit. |

[Pengembangan lokal](../../README.md#pengembangan-lokal) menggunakan `scripts/dev.py` untuk menghasilkan `.osc_dev/seed.sql`, yang dipasang Compose sebagai `950-dev-fixtures.sql` setelah bootstrap pada volume kosong. Berkas gabungan berisi [seed CMDB](../seeds/001_cmdb_seed.sql), [akun, toko, dan agen demo](../seeds/dev/002_local_portal.sql), serta [akses area demo](../seeds/dev/003_cmdb_area_access.sql). Fixture CMDB menambah `BAL0001` di area `CKU-BAL` milik `RETAIL-WEST`, dengan tiga POS, empat akun sintetis, tiga EDC, dan satu Digisign dengan dua TV. Fixture portal menambah `DEV-HQ-01`, `dev.hq`, `dev.west`, dan `dev-agent`. Toko HQ dan akses area dicari berdasarkan perusahaan akun demo dan kode area.

Seed audit lama telah dihapus. Seed tersebut berjalan terpisah dan membutuhkan perusahaan `CKI` di luar katalog bootstrap V1. Stack aktif memulai tabel audit dalam keadaan kosong dan membuat peristiwa audit melalui aplikasi.

[Seed Settings opsional](../../osc_temp/osc_base/seeds/005_settings_seed.sql) memakai kode `CKU` dan nama `PT Circleka Indonesia Utama`. Pada database yang masih berisi `CKI`, seed memperbarui perusahaan yang sama sehingga UUID dan relasi `CKU-BAL` tetap valid. Bootstrap V1 dan seed pengembangan memakai dua perusahaan demo.

## Verifikasi

### V1 pada 16 Desember 2026

- Build image `osc_base` dan bootstrap `final-v1.sql` pada database kosong berhasil. PostgreSQL melaporkan versi 16.15 dengan PostGIS 3.6.4 pada container sementara tanpa jaringan. Pemeriksaan katalog menghasilkan angka dan kode pada tabel di atas. Role runtime memiliki `LOGIN` tanpa `SUPERUSER` atau `BYPASSRLS`. Pemeriksaan grant mengonfirmasi batas baca ringkasan dan rahasia akun toko, serta hak pembaruan status area.
- Perbandingan sebelum dan sesudah konsolidasi pada database terpisah menghasilkan `pg_dump --schema-only` identik setelah penanda acak dump diabaikan. Sebanyak 258 baris data awal setara setelah UUID otomatis dan waktu bootstrap dinormalisasi. Uji isolasi tenant dan izin historis, view kompatibilitas, proteksi audit, rentang `http_status`, dan foreign key versi DMS lulus. SHA-256 berkas identik sebelum dan sesudah penggantian nama ke `final-v1.sql`.
- Pengujian agregasi menghasilkan antrean satu pasangan perusahaan dan tanggal, lalu satu ringkasan area dan satu total perusahaan pada periode harian serta bulanan. Seed CMDB dijalankan dua kali dan menghasilkan satu fixture `BAL0001` dengan komposisi aset di atas.
- Seed dari `scripts/dev.py` lulus bootstrap pada dua database Compose sementara, termasuk fixture dengan kode area yang sama di kedua perusahaan. Pengujian memeriksa hash pemulihan akun demo, penugasan area, izin `AM05`, visibilitas toko per tenant, `dev-agent`, dan tabel audit yang kosong setelah inisialisasi.
- Seed Settings opsional lulus pada PostgreSQL sementara, baik untuk instalasi baru maupun konversi `CKI` menjadi `CKU`. UUID perusahaan dan area tetap sama setelah konversi dan seed dapat dijalankan ulang. Konflik dengan record `CKU` terpisah membatalkan transaksi. Pemeriksaan baca pada database pengembangan menemukan dua perusahaan demo tanpa record `CKI` atau `CKU`.
- Sintaks shell bootstrap dan ketiga skrip operasional lulus. HBA pengembangan diuji pada instance terisolasi dan menerima koneksi `postgres` melalui soket lokal serta menolak koneksi admin melalui TCP loopback.
- Ketiga skrip lulus pada layanan `osc_base` di proyek Compose sementara tanpa jaringan, dengan HBA pengembangan dan nama database uji. Agregasi memproses fixture lalu mengembalikan nol pekerjaan. Reset menyimpan hash Argon2id yang valid dan hanya mencabut sesi `superadmin`. Backup terenkripsi dan restore V1 memulihkan data fixture. Passphrase salah, penimpaan arsip, dan restore ke database terisi ditolak.
- Uji Compose seluruh layanan, eksekusi penjadwal host, validasi login REST/BFF, pengukuran performa V1, dan penerapan produksi berstatus `not run` dalam verifikasi dokumen ini.

### Riwayat catatan dan bukti terdahulu

Hasil berikut merujuk pada snapshot yang diuji saat catatan awal ditulis. Angka, tolok ukur, dan status layanan bersifat historis.

#### 20261207-001

Skema inti diuji pada PostgreSQL 18.7 dalam container terisolasi. Catatan mencatat 14 tabel, 34 indeks, dan 10 kebijakan RLS. Uji mencakup format hash, keunikan area dan ringkasan, foreign key lintas tenant, serta akses dengan konteks kosong, salah, dan sesuai. Fixture dibatalkan dengan `ROLLBACK`. Integrasi backend untuk snapshot tersebut berstatus `not run`.

#### 20261207-002

Bootstrap migrasi dan seed RBAC awal lulus pada PostgreSQL 16.16. Saat itu tercatat 18 tabel, dua perusahaan, tiga area, sembilan modul, 16 submodul, 80 izin, 10 role, tiga keanggotaan, tiga penugasan, 240 pemetaan izin, dan 24 foreign key tervalidasi. Seed ulang tidak menambah baris. Login akun awal dan penerapan ke volume aktif berstatus `not run`.

#### 20261207-003

Uji isolasi PostgreSQL terhadap fixture dua tenant menghasilkan `1 passed, 1 deselected`. Konteks kosong dan akses lintas tenant menghasilkan nol baris, sedangkan kontrol positif menghasilkan satu. Kueri memakai `trx_user_company_access_company_idx`, `dat_area_company_id_key`, dan `trx_summary_daily_area_idx` dengan waktu sekitar 0,052–0,057 ms per kueri pada fixture kecil. Uji JWT melalui REST berstatus `not run`.

#### 20261207-004

Pada Compose terisolasi dengan PostgreSQL 16.16, trigger dan worker lama berhasil memproses tiga pasangan perusahaan/tanggal, lalu tidak menemukan pekerjaan tambahan. Koreksi tanggal dan penghapusan event tercermin pada ringkasan harian dan bulanan. Backup terenkripsi serta restore lulus. Passphrase salah dan target yang sudah terisi ditolak. Down migration lama diuji pada salinan restore dan menghapus objek skema awal. Pengujian tersebut tidak mencakup rollback V1, cron host, atau beban jutaan log.

#### 20261207-005

Audit Fase 2 pada PostgreSQL 16.16 mencatat 19 tabel dengan indeks aktif, 25 foreign key valid, 12 tabel dengan RLS paksa, dan nol referensi yatim pada seed. Volume aktif yang diperiksa saat itu memiliki 17 tabel dan belum memuat semua objek bootstrap baru. Catatan menyetujui serah terima skema kosong ke tim REST dan menahan penerapan pada volume aktif.

#### 20261208-001

Perubahan katalog `PAM` menjadi `PM` mempertahankan UUID modul, submodul, dan izin pada katalog uji serta produksi yang dicatat saat itu. Submodul masih bernama `PAM01` pada tahap tersebut. Pengujian RBAC berikutnya pada PostgreSQL 16.15/PostGIS 3.6.4 mengonfirmasi 240 grant historis dan 48 baris matriks lokal hasil upgrade fixture. Uji constraint serta RLS lulus. Kueri izin memakai `trx_user_company_role_active_idx` dengan median 0,192 ms dan maksimum 0,236 ms pada fixture 40.006 penugasan. Penerapan migrasi RBAC ke produksi dan uji REST SM01/SM02 berstatus `not run` pada pekerjaan tersebut.

#### 20261208-002

Perubahan `TEL` menjadi `TL` diuji pada bootstrap 16.15 dan katalog lama sintetis. UUID tetap, dan katalog sintetis dengan dua kode ditolak. Uji CMDB pada snapshot tersebut memverifikasi relasi lintas tenant, validasi subnet dan Digisign, pembatasan pembacaan kata sandi terenkripsi, serta upgrade pra-CMDB dua kali. JOIN fixture `BAL0001` memiliki median 2,090 ms dan maksimum 2,673 ms pada dataset uji. Penerapan DDL dan seed CMDB ke produksi berstatus `not run`.

#### 20261208-006

Uji Settings pada PostgreSQL 16.15 memeriksa foreign key, keunikan per perusahaan, alias HRIS, trigger pembaruan waktu, dan RLS. Seed lama menyediakan `CKI` serta area `CKU-BAL` di perusahaan tersebut. Fixture `BAL0001` memakai area berkode sama milik `RETAIL-WEST`. JOIN pada fixture 2.003 perusahaan dan 12.005 area memiliki median 0,213 ms dan maksimum 0,276 ms. Upgrade pra-Settings terisolasi lulus dua kali. Penerapan migrasi dan seed ke produksi berstatus `not run`.

#### 20261208-007

Perubahan `PAM01` menjadi `PM01` mempertahankan UUID dan lima izin aksi pada snapshot yang diuji. Bootstrap, pengulangan upgrade fixture, dan HTTP 200 pada `GET /api/v1/roles/options` tercatat lulus. Catatan juga merekam satu submodul dan lima kode izin diperbarui di produksi pada saat itu. Katalog AM pada tahap ini masih memakai `CMDB01`–`CMDB04` untuk empat submodul tambahan.

#### 20261208-008

Perubahan `CMDB01`–`CMDB04` menjadi `AM04`–`AM07` mempertahankan UUID dan grant di snapshot fixture serta produksi yang direkam. Uji Rust CMDB dan Settings masing-masing menghasilkan dua lulus. Suite Rust umum mencatat 29 lulus dan tiga tes fixture bawaan `ignored` yang dijalankan terpisah. Uji HTTP mencatat penolakan akses IPAM untuk pengguna dengan izin `AM02` saja. Suite Python CMDB lengkap berstatus `not run`.

#### 20261208-014

Uji Audit Trail pada PostgreSQL 16.15 mencatat tiga sampel stabil saat seed lama diulang dengan fixture `CKI`, penolakan perubahan pada tabel induk dan partisi, routing pada batas bulan UTC, RLS, serta pembuatan satu partisi saat dua sesi meminta bulan yang sama. Pada 200.000 baris fixture, query periode satu jam hanya membaca partisi Desember dan memerlukan 0,220 ms eksekusi. Penerapan produksi dan Test Flight Compose penuh berstatus `not run`.

#### 20261216-001

Konsolidasi menyusun bootstrap menjadi 19 bagian dan mengurangi kemunculan `ALTER TABLE` dari 75 menjadi 31 di berkas, termasuk SQL dinamis. Catatan mencakup penggantian nama menjadi `final-v1.sql`, build image, perbandingan skema serta seed, dan uji fungsi yang tercantum pada bagian verifikasi V1.
