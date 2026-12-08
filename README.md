# OmniSight — Unified DevSecOps & Enterprise Infrastructure Web System

**OmniSight** adalah platform manajemen infrastruktur DevSecOps dan operasional enterprise terpadu yang dibangun dengan arsitektur modern, aman, dan scalable. Platform ini merekayasa ulang (*reengineering*) 15 sistem referensi populer ke dalam satu ekosistem terintegrasi.

Folder ini berisi seluruh dokumentasi teknis, analisis reengineering, pengujian, dan perencanaan proyek:
- **`planning/`**: Pengelolaan berkas request dan permintaan fitur baru.
- **`test_flows/`**: Pengujian fungsionalitas sistem (Python).
- **`test_guard/`**: Pengujian keamanan dan ketahanan (Python).
- **`notes/`**: Catatan pengerjaan teknis dari `ai-docs`.

---

## 🏗️ Tech Stack Utama

* **Sistem Operasi & Deployment**: Ubuntu OS dengan Docker & Docker Compose containerization.
* **Database Layer (`osc_base`)**: PostgreSQL 16+ (Master `dat_*`, Transaksi `trx_*`, Audit `log_*`).
* **Backend Layer (`osc_rest`)**: Rust (Axum Framework) REST API + RustFS Storage.
* **Frontend Layer (`osc_site`)**: Next.js (Berbasis UI Next-Shadcn Admin Dashboard), Zustand, Zod Schema Validation.
* **Agent Layer (`osc_auto`)**: Golang Service Agent & Scheduler (Kompatibel Ubuntu Linux & Windows OS).
* **Testing Layer (`osc_docs/test_flows` & `osc_docs/test_guard`)**: Skrip pengujian otomatis berbasis Python.
* **Documentation & Planning (`osc_docs/`)**: Pusat dokumentasi teknis, reengineering spec, threat model, pengujian, dan planning.
* **Project Management (`osc_note/`)**: Laporan rekam pengerjaan proyek oleh `ai-main`.

---

## 📁 Struktur Direktori Utama

```text
omnisight/
├── osc_base/             # Database PostgreSQL & Migrasi Skema
│   ├── migrations/       # File SQL migrasi versi (0001_initial_schema.sql, dst)
│   └── notes/            # Catatan pengerjaan ai-base (YYYYMMDD-XXX.md)
├── osc_rest/             # Backend Rust (Clean Architecture: Domain, App, Infra, Presentation)
│   ├── src/              # Source code REST API & RustFS
│   └── notes/            # Catatan pengerjaan ai-rest (YYYYMMDD-XXX.md)
├── osc_site/             # Frontend Next.js (Next-Shadcn Layout)
│   ├── src/              # AppShell, Zustand stores, Zod schemas, BFF proxy
│   └── notes/            # Catatan pengerjaan ai-site (YYYYMMDD-XXX.md)
├── osc_auto/             # Agent Pemantau & Scheduler Golang
│   ├── cmd/ & internal/  # Source code agent (Ubuntu & Windows compatible)
│   └── notes/            # Catatan pengerjaan ai-auto (YYYYMMDD-XXX.md)
├── osc_note/             # Laporan Manajemen Proyek dari ai-main (YYYYMMDD-XXX.md)
├── osc_docs/             # Dokumentasi Teknis, Testing, & Planning (ai-docs)
│   ├── planning/         # Berkas request & spesifikasi fitur baru
│   ├── test_flows/       # Pengujian fungsionalitas sistem (Python)
│   ├── test_guard/       # Pengujian keamanan & threat model (Python)
│   └── notes/            # Catatan pengerjaan ai-docs (YYYYMMDD-XXX.md)
├── AGENTS.md             # Definisi peran dan aturan kerja AI agents
├── WORKFLOW.md           # Panduan alur kerja & 7 tahapan pengembangan
├── docker-compose.yml    # Konfigurasi orkestrasi containerization test flight
└── README.md             # Dokumentasi utama proyek
```

---

## 🔑 Fitur Kunci Sistem

1. **Isolasi Multi-Tenant & Hierarki Wilayah**:
   * **Global Company Switcher**: Dipasang pada header navigasi utama (`SiteHeader`) untuk mengelola `company_id` secara global.
   * **Page-Level Area Selector**: Komponen pemilih `Company -> Area -> Store` HANYA ditampilkan pada halaman spesifik (*Store CMDB, MikroTik, IPAM, Ticketing*). Halaman umum (*Server, Container, Nginx, Monitoring*) hanya menggunakan lingkup `company_id`.
2. **Integrasi Autentikasi HRIS & Fallback Recovery**:
   * Setiap perusahaan dikonfigurasi dengan 1 *link* API HRIS khusus.
   * Pegawai wajib login via HRIS dan verifikasi MFA (jika diaktifkan).
   * Password HRIS dicatat terenkripsi di database sebagai *backup recovery*. Jika API HRIS mengalami kegagalan, pengguna dapat masuk menggunakan kata sandi pemulihan lokal dengan pemicuan *alert notice*.
3. **Pencegahan Celah Keamanan (OWASP Top 10)**:
   * **XXE & SSRF Protection**: Parser XML HRIS mengisolasi DTD/External Entities dan memvalidasi URL via *allowlist*.
   * **HMAC Telemetry Guard**: Agen Golang memverifikasi request telemetri dengan tanda tangan HMAC dan perlindungan *anti-replay*.
   * **HttpOnly Session Cookies**: BFF Next.js menyimpan JWT dalam *secure HttpOnly cookies* tanpa mengekspos rahasia ke browser JavaScript bundle.
4. **Rekayasa Ulang 15 Sistem Referensi**:
   * *Directus, MCP Gateway, Dockge, Beszel, Arcane, Nginx-UI, Uptime-Kuma, Snipe-IT, GLPI, NetBox, LibreNMS, Wazuh, Zabbix, Ralph, JumpServer*.
5. **Docker Compose Test Flight & Auditing Kode Produksi**:
   * Pengujian integrasi end-to-end seluruh stack service menggunakan `docker-compose.yml`.
   * Pengecekan kualitas kode produksi (*cargo clippy*, *cargo audit*, *eslint*, *golangci-lint*), *multi-stage Docker builds*, dan *secret hardening*.

---

## 🚀 Panduan Memulai

1. **Eksekusi Migrasi Basis Data**:
   Gunakan berkas `osc_base/migrations/001_initial_schema.sql` pada instance PostgreSQL 16+.
2. **Jalankan Service Backend & Frontend (Development)**:
   * Backend: `cd osc_rest && cargo run`
   * Frontend: `cd osc_site && npm run dev`
3. **Jalankan Docker Compose**. Setiap layanan dibangun dari `Dockerfile` di direktori modulnya. Compose memakai jaringan eksternal `blackbox` dan mempertahankan identitas produksi berikut.

   | Layanan | IP `blackbox` | Dockerfile |
   | --- | --- | --- |
   | `osc_base` | `172.99.66.1` | [`osc_base/Dockerfile`](osc_base/Dockerfile) |
   | `osc_rest` | `172.99.66.2` | [`osc_rest/Dockerfile`](osc_rest/Dockerfile) |
   | `osc_site` | `172.99.66.3` | [`osc_site/Dockerfile`](osc_site/Dockerfile) |
   | `osc_auto` | `172.99.66.4` | [`osc_auto/Dockerfile`](osc_auto/Dockerfile) |

   Frontend menerbitkan port `36663` secara bawaan. Database dan REST dapat dijangkau dari `blackbox` dengan IP serta port kontainernya, masing-masing `5432` dan `8080`. Aplikasi mempertahankan volume `omnisight_xbase`.

   Pilihan perusahaan pada `/login` berasal dari `OMNISIGHT_COMPANIES` di `.env`. Gunakan ID dan nama perusahaan dari tabel `dat_company`. Setelah memperbarui daftar, jalankan `docker compose up -d --no-build --no-deps osc_site` untuk memuatnya. Akun awal `superadmin` memerlukan HRIS yang aktif atau kata sandi pemulihan yang ditetapkan operator. Saat `osc_base` berjalan, gunakan `./osc_base/scripts/reset_superadmin.sh` untuk mengatur kata sandi pemulihan secara interaktif dan mencabut sesi lama akun tersebut.

   ```bash
   ./scripts/deploy.sh
   ./scripts/healthcheck.sh
   ```

   Jika volume masih mengacu pada skema awal, jalankan upgrade migrasi 004–008 memakai image PostGIS dan arsip backup baru. Siapkan `BACKUP_PASSPHRASE_FILE` yang hanya dapat dibaca operator.

   ```bash
   docker compose up -d --build osc_base
   BACKUP_PASSPHRASE_FILE=/path/passphrase \
     ./osc_base/scripts/upgrade_legacy_volume.sh /path/backup-sebelum-upgrade.gpg
   ./scripts/deploy.sh
   ```
