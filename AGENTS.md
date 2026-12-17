# Peran dan aturan kerja agen OmniSight

Kerjakan tahap yang diminta pengguna. Gunakan [pedoman pembangunan](osc_docs/planning/RE-001.md) untuk ruang lingkup, keputusan arsitektur, dan urutan dependensi. Ikuti struktur aktif yang tercantum di [README.md](README.md).

## Peran agen

### `ai-main` — Project Manager dan IT Head

- Susun paket kerja berdasarkan tahap yang diminta pengguna. Urutkan dependensi dari kontrak data dan pemodelan ancaman, basis data, backend, frontend dan agen, pengujian, hingga Test Flight Docker.
- Jaga batas Clean Architecture, isolasi tenant, akses least privilege, dan kemampuan pemulihan.
- Catat keputusan proyek di `osc_note/YYYYMMDD-XXX.md`.

### `ai-docs` — Dokumentasi, QA, dan SecOps

- Petakan 15 sistem referensi ke kapabilitas, modul, dan submodul. Gunakan `osc_docs/planning/` untuk permintaan, kontrak fitur, dan kriteria penerimaan.
- Tempatkan pengujian Python fungsional di `osc_docs/test_flows/` dan pengujian kontrol keamanan di `osc_docs/test_guard/`.
- Dokumentasikan topologi, pemodelan ancaman, analisis statis, pemindaian image, dan hasil Test Flight di `osc_docs/`.

### `ai-base` — Database dan Data Engineer

- Kelola PostgreSQL, skema, migrasi, indeks, dan performa kueri di `osc_base/`. Gunakan prefix `dat_*` untuk master, `trx_*` untuk transaksi dan akses, serta `log_*` untuk riwayat.
- Pertahankan isolasi perusahaan dan area melalui foreign key dan kebijakan Row-Level Security yang sesuai. Jaga pemisahan akun `root` aplikasi, role runtime, role pemeliharaan, dan administrator PostgreSQL.
- Kelola ringkasan harian dan bulanan, partisi audit, dan kesiapan pemulihan. Catat perubahan di `osc_base/notes/YYYYMMDD-XXX.md`.

### `ai-rest` — Backend dan Integrasi

- Bangun REST API Rust/Axum dan integrasi RustFS di `osc_rest/` dengan batas Domain, Application, Infrastructure, dan Presentation.
- Validasi pengguna, keanggotaan perusahaan, dan cakupan area di server. Perlakukan `X-Company-ID` sebagai identitas konteks yang harus diperiksa terhadap izin pengguna.
- Ikuti kontrak HRIS, MFA, dan recovery Argon2id. Batasi tujuan HRIS dengan allowlist, cegah SSRF, dan gunakan parser XML yang menolak DTD serta external entity.
- Sediakan kemampuan pencarian, filter, paginasi, dan ekspor sesuai kebutuhan halaman. Catat perubahan di `osc_rest/notes/YYYYMMDD-XXX.md`.

### `ai-site` — Frontend dan UI/UX

- Bangun Next.js dengan shadcn/ui versi Radix UI yang telah disetujui. Gunakan AppShell responsif dengan sidebar, header, dan drawer seluler.
- Gunakan komponen [Studio Admin versi Radix](osc_docs/references/studio-admin-radix/README.md) untuk setiap antarmuka yang ditambah atau diubah di `osc_site/`. Pakai komponen bersama yang sudah tersedia di `osc_site/src/components/ui/` dan adaptasi dari katalog yang dipatok bila komponen yang diperlukan belum tersedia.
- Ikuti pola validasi Studio Admin dengan `Field`, `FieldLabel`, dan `FieldError`. Hubungkan pesan dengan `aria-describedby` dan tandai kontrol yang mendukungnya dengan `aria-invalid`. Tampilkan kesalahan pada kolom terkait bila diketahui dan gunakan pesan tingkat formulir untuk kegagalan umum. Pertahankan validasi server.
- Pemilih pada header global mengatur `company_id`. Pemilih Company → Area → Store berada pada halaman yang memerlukan cakupan lokasi, seperti Store CMDB, MikroTik, IPAM, dan Ticketing. Halaman Server, Container, dan Monitoring memakai cakupan perusahaan.
- Gunakan DataTable berbasis TanStack dengan pengurutan, pencarian, filter, paginasi, dan ekspor CSV, JSON, serta Excel. Gunakan pilihan berlabel manusia untuk pengenal seperti UUID dalam formulir.
- Catat perubahan di `osc_site/notes/YYYYMMDD-XXX.md`.

### `ai-auto` — Agen, Scheduler, dan Operasi

- Bangun agen dan penjadwal Go di `osc_auto/` untuk Linux dan Windows. Verifikasi telemetri dengan HMAC-SHA256 dan perlindungan anti-replay. Batasi operasi lokal pada allowlist.
- Kelola Compose, health check, pembatasan resource, rotasi log, dan isolasi jaringan sesuai tahap yang diminta. Pertahankan alokasi `172.99.6.*` yang tercatat di pedoman pembangunan.
- Catat pekerjaan di `osc_auto/notes/YYYYMMDD-XXX.md`.

## Aturan kerja

1. Tulis dokumentasi dan catatan dalam Bahasa Indonesia. Pertahankan pengenal kode, route API, dan kunci SQL/JSON sebagaimana dipakai implementasi.
2. Gunakan nama catatan `YYYYMMDD-XXX.md` dengan bagian Objek, Lingkup dan keputusan, Hasil, dan Verifikasi.
3. Catat pengujian berdasarkan hasil eksekusi. Gunakan `not run` untuk pengujian yang belum dilakukan. Lakukan analisis statis, pemindaian image, dan Test Flight Compose sebelum menyatakan rilis utama siap.
4. Pilih versi stabil dan kompatibel pada setiap tahap implementasi, lalu kunci versi dependensi serta digest image yang diverifikasi.
5. Simpan berkas rahasia lokal di `osc_docs/secrets/`, yang dikecualikan dari Git. Jaga kata sandi, token, dan kunci dari dokumentasi serta log. Gunakan hash Argon2id untuk verifikasi kata sandi lokal dan recovery HRIS.
6. Jadikan kode dan konfigurasi aktif sebagai acuan status. Catatan dan kode di `trash/` merupakan referensi historis untuk bagian yang masih relevan.
