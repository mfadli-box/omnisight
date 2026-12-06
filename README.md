# OmniSight (OSC) — DevSecOps & SRE Management Platform

**OmniSight** adalah platform DevSecOps & Site Reliability Engineering (SRE) terpadu yang dirancang untuk membantu SRE dan tim DevOps dalam memantau, mengelola, serta merekayasa ulang ekosistem aplikasi multi-company dan multi-area secara efisien, terpusat, dan aman dari potensi serangan cyber.

---

## 🛠️ Tech Stack & Modul Utama

OmniSight dibangun menggunakan arsitektur modular yang tangguh, aman, dan berkinerja tinggi:

| Layer / Komponen | Teknologi Utama | Deskripsi & Peran | Folder |
| :--- | :--- | :--- | :--- |
| **Database & Cache** | PostgreSQL, Valkey, MongoDB | Master data (`dat_*`), transaksi (`trx_*`), telemetri/audit log (`log_*`), serta temporary caching. | `osc_base` |
| **Backend & Storage** | Rust, RustFS | REST API berkinerja tinggi, asynchronous engine, anti-XXE/SSRF security, dan blob storage. | `osc_rest` |
| **Frontend UI/UX** | Next.js, shadcn/ui, Tailwind CSS | Dashboard administratif modular, BFF Proxy, dan komponen antarmuka ramah pengguna. | `osc_site` |
| **Agent / Scheduler** | Golang | Agen telemetri & eksekutor tugas terjadwal lintas platform (**Windows & Linux**). | `osc_auto` |
| **Testing Suite** | Python 3 | Pengujian fungsionalitas otomatis (`test_flows`) dan audit keamanan (`test_guard`). | `osc_docs` |
| **Orkestrasi AI** | AI Agent & Codex CLI | Catatan pengerjaan harian dan log sinkronisasi dari `ai-main`. | `osc_note` |
| **Dokumentasi & QA** | Markdown & Python | Topologi sistem, planning request, re-engineering specs, dan skrip pengujian. | `osc_docs` |

---

## 📂 Susunan Direktori Project

```text
omnisight/
├── osc_base/                 # Database schema, initial, RLS, & seed data
│   ├── init/                 # File initial SQL (PostgreSQL, Valkey, MongoDB)
│   └── notes/                # Catatan kerja tim database (ai-base)
├── osc_rest/                 # Service backend Rust & RustFS storage engine
│   ├── src/                  # Clean Architecture: domain, usecase, & controller
│   └── notes/                # Catatan kerja tim backend (ai-rest)
├── osc_site/                 # Frontend Web Next.js (Dashboard Admin & BFF)
│   ├── src/                  # Components (shadcn/ui), pages, & API routes
│   └── notes/                # Catatan kerja tim frontend (ai-site)
├── osc_auto/                 # Agent SRE & Scheduler Golang (Windows & Linux)
│   ├── cmd/                  # Main entrypoint agent & service runner
│   └── notes/                # Catatan kerja tim agent (ai-auto)
├── osc_docs/                 # Dokumentasi re-engineering, topologi, & pengujian
│   ├── report/               # Laporan pengerjaan harian & log orkestrasi ai-main
│   ├── planning/             # Request, spesifikasi modul (CM, CT, MN, SE, NP, AM, SD, AG), & MP
│   ├── test_flows/           # Skrip testing fungsional berbasis Python
│   ├── test_guard/           # Skrip security guard & penetration test OWASP (Python)
│   └── notes/                # Catatan kerja tim QA & dokumentasi (ai-docs)
├── AGENTS.md                 # Master guardrails & panduan agen AI
├── README.md                 # Dokumentasi utama project OmniSight
└── omnisight.sh              # CLI Script inisialisasi sesi Codex per modul
```

---

## 🔑 Fitur Utama & Aturan Bisnis

### 1. Multi-Company & Multi-Area Access Control
* **Home Assignment**: Data penempatan resmi pegawai tercatat spesifik pada 1 company dan 1 area di tabel `dat_employee`.
* **Operational Access**: Hak akses pengguna diperluas lintas company & area melalui tabel relasi `trx_user_company` dan `trx_user_area`.
* **Granular Role & Menu**: Hak akses granular per menu (`dat_permission`) mendukung kontrol aksi `CREATE`, `READ`, `UPDATE`, `DELETE`, dan `EXECUTE` untuk semua company yang diizinkan.

### 2. Autentikasi HRIS & Fallback Recovery Mechanism
* **Konektivitas Dynamic HRIS**: Setiap company dapat dikonfigurasi memiliki link auth HRIS tersendiri (format XML soap/web API).
* **Skema XML Auth**:
  * Respon Berhasil: `<string xmlns="App.Login">1|---|token</string>` — Password HRIS terbaru otomatis di-hash dan disimpan ke database sebagai `hris_backup_password`.
  * Respon Gagal: `<string xmlns="App.Login">0|---|NONE</string>` — Akses ditolak (*Access Denied*).
* **Fallback Recovery**: Apabila service HRIS eksternal mengalami timeout/error, sistem beralih otomatis ke *Recovery Mode* menguji kredensial terhadap database lokal. User tetap dapat masuk dengan notifikasi warning UI (*Alert HRIS Bermasalah*).
* **Multi-Factor Authentication (MFA)**: Mendukung TOTP/MFA tambahan setelah lolos autentikasi tingkat pertama.

### 3. Konvensi Database & Pengelolaan Log
* **Prefix Tabel**:
  * `dat_*` : Master data dan referensi (contoh: `dat_company`, `dat_user`, `dat_role`).
  * `trx_*` : Data transaksi operasional & log sistem (contoh: `trx_user_company`, `trx_audit_trail`).
  * `log_*` : Telemetri raw & audit trail keamanan (contoh: `log_agent_telemetry`, `log_security_guard`).
* **Summary & Log Rotation**:
  * Agregasi harian (`trx_summary_daily`) dan bulanan (`trx_summary_monthly`) untuk reporting & SLA.
  * *Range Partitioning* PostgreSQL pada tabel log serta rotasi log terkompresi otomatis (`logrotate`) di OS Ubuntu.

---

## 🚀 Panduan Inisialisasi & Jalankan Sistem

### Prasyarat System
* **Sistem Operasi**: Ubuntu 22.04 LTS / 24.04 LTS
* **Dependencies**: Docker Engine `v24+`, Docker Compose `v2.20+`, Rust `1.80+`, Go `1.22+`, Node.js `v22+`, Python `3.12+`.

### Menjalankan OmniSight Tahap 1

1. Salin `env.example` menjadi `.env` untuk instalasi baru. Isi kredensial runtime dari pengelola rahasia. `PAM_ENCRYPTION_KEY` memerlukan kunci khusus 32 byte dalam Base64. Gunakan kunci Agent yang sama pada `AGENT_SECRET` dan pemetaan `AGENT_HEARTBEAT_SECRETS`; `AGENT_NODE_ID` mengikuti `dat_server.agent_node_id`.
2. Siapkan jaringan eksternal `blackbox` yang mencakup alamat layanan pada `docker-compose.yml`. Jalankan `docker compose up -d --build --wait` dan periksa `docker compose ps`.
3. Instalasi baru memerlukan data perusahaan, akun, dan hak akses sebelum login. Muat data master yang disetujui untuk lingkungan tersebut. Dari host Docker, buka [halaman login](http://localhost:36665/login), masuk dengan akun OmniSight, lalu pilih **Buka Dashboard**. Menu muncul sesuai izin akun.
4. Untuk volume PostgreSQL yang sudah ada, perbarui backend terlebih dahulu lalu terapkan migrasi RLS sekali dengan perintah ini.

   ```bash
   docker compose exec -T osc_base sh -c \
     'psql -X -U "$POSTGRES_USER" -d "$POSTGRES_DB" -v ON_ERROR_STOP=1 -1' \
     < osc_base/init/P1-FIX.sql
   ```

### Menjalankan OmniSight Tahap 2

Tahap 2 mencakup Docker Stacks (CT01), inventaris image, terminal dan log kontainer (CT02), metrik agen (MN01), uptime dan SSL (MN02), serta virtual host Nginx (NP01).

Pada volume PostgreSQL yang sudah ada, terapkan migrasi aditif sebelum memperbarui aplikasi. Instalasi baru menjalankannya dari bootstrap.

```bash
docker compose exec -T osc_base sh -c \
  'psql -X -U "$POSTGRES_USER" -d "$POSTGRES_DB" -v ON_ERROR_STOP=1 -1' \
  < osc_base/init/P2-FIX.sql

export CT01_DOCKER_GID="$(stat -c %g /var/run/docker.sock)"
export UPTIME_ALLOWED_HOSTS=osc_site
docker compose -f docker-compose.yml -f osc_rest/compose.ct01.yml \
  up -d --build --no-deps --wait osc_rest osc_site osc_auto
```

Buka [halaman login OmniSight](http://localhost:36665/login) dan pilih perusahaan. Untuk menambahkan menu Tahap 2, host Docker, dan target halaman login ke data demo yang sudah dibuat dengan langkah Tahap 1, muat `osc_base/script/demo_phase2.sql` dengan perintah migrasi di atas. Menu dan tindakan mengikuti izin akun.

- CT01 mengelola stack berlabel perusahaan pada Docker Engine lokal. CT02 membatasi terminal dan log ke kontainer stack perusahaan tersebut. Pembersihan image hanya menghapus image dangling dengan label `omnisight.ct01.company` yang cocok.
- MN01 menampilkan telemetri terbaru. Laju disk dan jaringan terisi setelah dua sampel berturut-turut dengan penghitung yang valid. Healthcheck Agent memeriksa waktu pengiriman telemetri terakhir yang diterima backend.
- MN02 menjalankan probe Rust terhadap host di `UPTIME_ALLOWED_HOSTS`. Untuk memakai Agent Go pada target tertentu, isi `dat_uptime_target.probe_server_id` dengan server agen dari perusahaan yang sama, lalu tambahkan override `osc_auto/compose.probes.yml`. Atur `COMPOSE_AGENT_PROBE_TARGETS_FILE` ke berkas JSON lokal. Setiap objek berisi `target_id`, `target_type`, `endpoint_url`, `expected_code`, dan `ssl_warn_days`. Gunakan alamat IP literal untuk probe Agent dan `ICMP` sebagai tipe probe di berkas untuk target PostgreSQL bertipe `ICMP_PING`.
- Untuk telemetri Docker dari Agent, tambahkan override `osc_auto/compose.phase2.yml` dan set `COMPOSE_AGENT_DOCKER_COMPANY_ID` ke perusahaan agen. Override memberikan Agent akses ke socket Docker dan membatasi pengamatan ke kontainer yang berlabel perusahaan itu.
- NP01 menyimpan virtual host melalui API. Untuk menerapkan konfigurasi dan menerbitkan sertifikat, isi `NP01_ALLOWED_UPSTREAMS`, `NP01_DATABASE_URL`, dan `NP01_ACME_EMAIL`, lalu aktifkan layanan `np01` melalui `osc_rest/compose.np01.yml`. Akun worker perlu membaca `dat_nginx_vhost` dan memperbarui kolom `certificate_valid_to`. ACME HTTP-01 memerlukan DNS dan akses publik ke TCP 80. Di host bersama, periksa pemilik port sebelum mengaktifkan layanan ini.

Rangkaian QA Tahap 2 memakai PostgreSQL, image, dan stack Docker sementara. Siapkan `psycopg`, `argon2-cffi`, dan `websocket-client` untuk Python. Gunakan port 8080 yang kosong untuk backend uji.

```bash
cargo build --locked --manifest-path osc_rest/Cargo.toml
python3 osc_docs/test_flows/phase2_docker.py
```

### Menjalankan OmniSight Tahap 3

Tahap 3 menambahkan inventaris perangkat dan akun toko (AM01), rak 42U (AM02), CMDB toko (AM03), IPAM (NP02), serta perluasan PAM dan SIEM (SE01/SE02). Instalasi baru menjalankan migrasi melalui bootstrap PostgreSQL. Untuk volume yang sudah ada, buat cadangan dan jalankan migrasi berikut saat jendela pemeliharaan.

```bash
cat osc_rest/src/infrastructure/{cm03,am02,am03,np02}.sql osc_base/init/P3-FIX.sql |
  docker compose exec -T osc_base sh -c \
    'psql -X -U "$POSTGRES_USER" -d "$POSTGRES_DB" -v ON_ERROR_STOP=1'
```

Untuk mempertahankan fitur Docker Tahap 2, ekspor `CT01_DOCKER_GID` seperti di atas dan gunakan override CT01. Sertakan override Agent Tahap 2 jika telemetri kontainer atau probe Agent sudah dikonfigurasi. Bangun dan perbarui tiga aplikasi setelah migrasi.

```bash
docker compose -f docker-compose.yml -f osc_rest/compose.ct01.yml \
  up -d --build --no-deps --wait osc_rest osc_site osc_auto
```

Untuk akun peninjau pada tenant demo, jalankan `osc_base/script/demo_phase3.sql` dengan `docker compose exec -T osc_base` dan perintah `psql` di atas, lalu masuk ulang untuk memuat izin terbaru. Skrip mengisi rak, perangkat toko, dan subnet dokumentasi IPv4 `192.0.2.0/24`. Buka [OmniSight](http://localhost:36665/login) dari host Docker. Dari ponsel, gunakan origin HTTPS yang terdaftar di `APP_ORIGIN`. Pertahankan `APP_LOCAL_ORIGIN=http://localhost:36665` untuk pemeriksaan dari host.

- `STORE_ACCOUNT_ENCRYPTION_KEY` adalah kunci vault akun merchant Base64 32 byte. `AM01_ENCRYPTION_KEY` tetap didukung dan memiliki prioritas untuk instalasi lama. Gunakan `PAM_SSH_HOST_PINS` untuk host SSH terdaftar dan `SIEM_ENCRYPTION_KEY` untuk ingest SIEM.
- Untuk rotasi partisi pada kebijakan aktif, gunakan override `osc_rest/compose.cm03.yml` dengan `CM03_ROTATION_DATABASE_URL`. Skrip `osc_base/script/cm03_ipam_rotation_role.sql` menyiapkan role khusus untuk kebijakan log IPAM. Berikan `ROTATION_PASSWORD` ke proses `psql` melalui pengelola rahasia.
- Tambahkan `osc_auto/compose.phase3.yml` untuk mengirim kesehatan perangkat AM03 dan observasi ARP/NDP NP02. Set `COMPOSE_AGENT_STORE_TARGETS_FILE` dan `COMPOSE_AGENT_IPAM_INVENTORY_FILE` ke berkas JSON lokal. Gunakan `[]` untuk worker yang belum dikonfigurasi. Format target mengikuti `osc_auto/internal/store/equipment_checker.go` dan format inventaris subnet mengikuti `osc_auto/internal/ipam/arp_scanner.go`.
- Daftarkan setiap target AM03 pada `dat_store_health_target` dengan identitas Agent, toko, perangkat, dan jenis yang sesuai. Isi `reporter_id` dengan pengguna aktif yang mendapat akses perusahaan dan area toko untuk mengaktifkan tiket otomatis saat perangkat berubah menjadi offline. Peta IPAM menampilkan subnet IPv4 /24 yang dapat diakses dari area aktif. Observasi Agent dicatat untuk subnet pada area penempatan Agent.
- Agent mandiri dapat mendaftar melalui `OMNISIGHT_REGISTRATION_URL` berakhiran `/api/v1/agent/register` pada origin HTTPS. Buat token bootstrap acak 32 byte dalam format hex lowercase, lalu simpan hanya hash SHA-256 dari **teks hex token** di `dat_agent_enrollment.token_hash`. Kaitkan baris ke server aktif yang belum memiliki `agent_node_id`, dengan `expires_at` yang singkat. Berikan token ke `OMNISIGHT_ENROLLMENT_TOKEN` dan kunci AES-256 lokal ke `OMNISIGHT_AGENT_KEY` melalui pengelola rahasia. Identitas hasil registrasi disimpan terenkripsi. Agent Compose yang sudah diprovisi tetap memakai `AGENT_NODE_ID` dan `AGENT_SECRET`.
- Untuk sensor DCIM, atur `OMNISIGHT_DCIM_TELEMETRY_URL` dan `OMNISIGHT_DCIM_ALERT_URL` pada Agent ke endpoint `/api/v1/agent/dcim-sensors` dan `/api/v1/agent/dcim-overheat`. Gunakan Agent dengan akses IPMI yang disetujui atau konfigurasikan OpenBMC pada Agent.
- Untuk laporan AG02, daftarkan pemetaan server ke profil AI di `dat_worklog_agent`. Setiap perusahaan menggunakan direktori `AG02_NOTE_DIR/<company_id>` pada Backend. Berkas dan checksum harus sama dengan direktori yang dibaca Agent. Override `osc_rest/compose.ag02.yml` memasang kedua direktori pada Compose. Pengiriman ke Directus membutuhkan `AG02_TOKEN_KEY`, daftar URL HTTPS yang diizinkan, dan konfigurasi tenant pada `dat_directus_config`.
- Suite `python3 osc_docs/test_flows/phase3_docker.py` membutuhkan PostgreSQL Docker sementara, `psycopg`, `argon2-cffi`, toolchain Rust, dan binary debug backend hasil `cargo build --locked --manifest-path osc_rest/Cargo.toml`. Suite memeriksa bootstrap, pengulangan migrasi, inventaris, vault, rak, alokasi IP, serta laporan Agent AM03 dan NP02.

### QA terisolasi

Setelah build aplikasi, jalankan QA melalui PostgreSQL Docker sementara. Pastikan port loopback 8080 tersedia untuk backend uji dan siapkan `psycopg` serta `argon2-cffi` di lingkungan Python.

```bash
cargo build --locked --manifest-path osc_rest/Cargo.toml
npm --prefix osc_site run build
python3 osc_docs/test_flows/phase1_docker.py
```

Suite memeriksa sesi melalui BFF, autentikasi HRIS, isolasi tenant dan area, enkripsi vault PAM, pencatatan WAF, dan ingest telemetri Agent.

### Akses data demo

Jika seed demo `CP-HOLDING` dan `AR-HQ` sudah dimuat, jalankan `python3 osc_base/script/demo_phase1.py` dengan `argon2-cffi` tersedia. Skrip mendaftarkan Agent Docker di Head Office Jakarta dan membuat akun peninjau dengan izin baca. Kata sandi acak tersedia di berkas lokal berizin `0600` yang alamatnya ditampilkan oleh skrip. Jalankan `docker compose restart osc_auto` untuk segera memuat penempatan demo.

---

## 🤖 AI Agent & Codex CLI Workflow

Proyek OmniSight dikembangkan dengan kolaborasi agen AI yang disiplin sesuai pedoman `AGENTS.md`.

Gunakan script `omnisight.sh` untuk memulai sesi pengkodean AI sesuai modul target:

```bash
# Sesi Backend Rust
./omnisight.sh rest

# Sesi Frontend Next.js
./omnisight.sh site

# Sesi Agent Golang
./omnisight.sh auto

# Sesi QA & Testing
./omnisight.sh docs
```

---

## 📋 Standard Format Specification (`osc_docs/planning/MP-ZZXX-AI.md`)

Setiap pembuatan micro-prompt baru **wajib** menggunakan struktur header dan bagian berikut:

```markdown
---
code: MP-ZZXX-AI
module: [Kode Sub-Modul, e.g., CM01]
owner: [Role Agent AI, e.g., ai-rest, ai-site, ai-auto]
target_model: [gpt-6.2-sol | gpt-6.2-astra | gpt-6.1-terra | gpt-6-astra | gpt-6-sol | gpt-5.6-terra]
reasoning_effort: [high | medium]
---
# Task: [Judul Tugas Singkat & Jelas]

## Input Context
- Specs/Docs: [Lokasi file referensi di osc_docs/ atau AGENTS.md]
- Target Folder: [osc_base | osc_rest | osc_site | osc_auto | osc_docs]

## Objective & Scope
1. ...
2. ...

## Acceptance Criteria
- [ ] Criteria 1 (Fungsional)
- [ ] Criteria 2 (Keamanan/Validation)
- [ ] Criteria 3 (Unit Test / Test Pass)

## Command Execution
./omnisight.sh [rest|site|auto|base|docs|main]

## Output Deliverables
- File target di folder terkait
- Catatan pengerjaan di `osc_<subfolder>/notes/YYYYMMDD-XXX.md`
```

---

## 🛡️ Keamanan & Lisensi

Sistem ini menerapkan standar keamanan ketat:
* Sanitasi input & proteksi dari SQL Injection, Cross-Site Scripting (XSS), dan Cross-Site Request Forgery (CSRF).
* Proteksi XML Parser dari serangan **XML External Entity (XXE)** pada modul login HRIS.
* Audit trail menyeluruh untuk setiap aksi mutasi data pengguna.

© 2026 OmniSight SRE Team. Distributed under Internal Enterprise License.
