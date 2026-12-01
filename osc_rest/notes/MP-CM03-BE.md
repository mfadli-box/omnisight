# MP-CM03-BE — Audit mutasi dan rotasi partisi

## Objektif

Merekam perubahan baris yang sudah di-commit serta menjalankan kebijakan retensi partisi bulanan melalui backend Rust.

## Scope/Keputusan

- Sebelum deployment backend, jalankan `osc_rest/src/infrastructure/cm03.sql` dengan `psql -v ON_ERROR_STOP=1 -f` menggunakan koneksi pemilik tabel. Image backend menyertakan salinannya di `/app/cm03.sql`. Migrasi mengunci dan menyalin tabel audit lama ke partisi bulanan dalam satu transaksi. Sediakan waktu pemeliharaan dan ruang untuk salinan data serta indeks.
- Trigger mencakup tabel bisnis `dat_*` dan `trx_*` berskema proyek yang memiliki primary key. Tabel tujuan audit dan antreannya dikecualikan untuk mencegah rekursi. Jalankan kembali migrasi setelah menambahkan tabel bisnis agar trigger ikut terpasang.
- Worker audit memakai `DATABASE_URL`. Untuk rotasi, atur `CM03_ROTATION_DATABASE_URL` melalui konfigurasi rahasia deployment ke role pemeliharaan dengan hak DDL atas tabel dan partisi sasaran, akses kebijakan, serta akses tulis laporan. Jika variabel ini kosong dari lingkungan proses, worker menggunakan koneksi API. Role standar `omnisight_app` pada bootstrap hanya memiliki hak DML. `CM03_SERVER_ID` opsional untuk mengaitkan laporan dengan host terdaftar.
- Aktifkan kebijakan per tabel melalui `dat_log_rotation_policy`. Untuk `ARCHIVE_TO_RUSTFS`, sediakan bucket sesuai `archive_bucket`, konfigurasi koneksi `RUSTFS_*` dan ruang temporer sebesar satu partisi. Objek berformat PostgreSQL binary COPY pada jalur `<child>/<sha256>.pgcopy`. Pemulihan memerlukan tabel dengan kolom dan tipe yang sesuai.
- Retensi dihitung dari batas atas partisi dalam UTC dengan minimal 90 hari. Worker menyiapkan partisi bulan ini dan bulan depan untuk sasaran aktif. Partisi DEFAULT tetap menampung data di luar rentang yang tersedia.

## Hasil Eksekusi

Trigger menyimpan snapshot lama dan baru ke antrean dalam transaksi penulis. Nilai boolean, UUID pada kolom identitas, dan null dipertahankan. Nilai lain disamarkan sebelum masuk antrean. Worker memindahkan maksimal 128 peristiwa per transaksi. Audit HTTP juga mencatat status respons pada kolom JSONB yang ada di skema proyek.

Worker rotasi memeriksa kebijakan saat API mulai, lalu setiap jam setelah siklus berhasil atau lima menit setelah kegagalan. Setiap kebijakan yang dijalankan menghasilkan laporan di `trx_job_execution`. Kegagalan pengarsipan membatalkan perubahan partisi dan mempertahankan sumber untuk percobaan berikutnya.

## Status Verifikasi

- `passed` — `cargo check`, pemeriksaan format Rust, dan tiga uji unit backend.
- `passed` — Dua uji integrasi pada PostgreSQL 18.7 dan RustFS sementara. Uji mencakup pemasangan migrasi berulang, audit CUD dan rollback, penanganan data bulan berjalan di partisi DEFAULT, penghapusan partisi kedaluwarsa, serta laporan sukses dan gagal.
- `passed` — Bucket yang belum tersedia menyebabkan rollback. Setelah PUT berhasil, objek diambil kembali dari RustFS dan diperiksa untuk header binary COPY serta isi baris fixture.
- `not run` — Berkas `osc_docs/test_flows/CM03-F.py` belum tersedia. Latensi API belum diukur dan migrasi belum diterapkan pada database operasional.
