# WORKFLOW.md — Panduan Alur Kerja & Siklus Pembangunan OmniSight

Dokumen ini menjelaskan alur kerja operasional, proses pengembangan bertahap (*phase breakdown*), serta standar penulisan catatan dan verifikasi untuk proyek **OmniSight**.

---

## 1. Siklus Pengembangan Bertahap (Development Phases)

```text
[Fase 1: Planning & Threat Model] ➔ [Fase 2: Database & Isolation] ➔ [Fase 3: Backend & HRIS API]
                                                                              │
[Fase 7: Docker Flight & Code Audit] ⬅ [Fase 6: Testing & SecOps] ⬅ [Fase 5: Golang Agent Telemetry] ⬅ [Fase 4: Frontend & AppShell]
```

### 📋 Fase 1: Perencanaan, Reengineering, & Threat Model (`ai-main`, `ai-docs`)
1. Analisis 15 sistem referensi dan petakan fungsinya ke dalam modul (`dat_module`) dan sub-modul (`dat_submodule`).
2. Susun dokumen *threat model* OWASP Top 10 (isolasi multi-tenant, XXE/SSRF HRIS, JWT HttpOnly cookie, HMAC agent guard).
3. Buat kontrak API dasar dan *bounded micro-prompts* untuk setiap peran agen.

### 🗄️ Fase 2: Perancangan Database & Isolasi Multi-Tenant (`ai-base`)
1. Jalankan skema migrasi awal `osc_base/migrations/0001_initial_schema.sql` pada PostgreSQL.
2. Terapkan konvensi tabel `dat_*` (master data), `trx_*` (transaksi/akses), dan `log_*` (audit/log).
3. Buat indeks performa pada `company_id` dan `area_id` serta tabel pra-agregasi `trx_summary_daily` dan `trx_summary_monthly`.

### 🦀 Fase 3: Logika Bisnis Backend & HRIS Gateway (`ai-rest`)
1. Bangun struktur *Clean Architecture* Rust (Domain, Application, Infrastructure, Presentation).
2. Implementasikan `HrisClient` dengan parser XML aman XXE dan validasi URL *allowlist* untuk pencegahan SSRF.
3. Buat `LoginUseCase` dengan dukungan verifikasi HRIS, *fallback recovery password* (Argon2), MFA TOTP, dan JWT session generation.
4. Pasang `TenantMiddleware` untuk mengekstrak dan memvalidasi `X-Company-ID` terhadap `trx_user_company_access`.

### 🎨 Fase 4: Antarmuka Frontend & AppShell (`ai-site`)
1. Kembangkan AppShell responsif berbasis Next-Shadcn dengan `AppSidebar`, `SiteHeader` (Global Company Switcher), dan Mobile Drawer.
2. Terapkan aturan scoping antarmuka:
   * Header: HANYA mengelola `company_id`.
   * Halaman Khusus (*Store CMDB, MikroTik, IPAM, Ticketing*): Gunakan cascading selector `Company -> Area -> Store`.
   * Halaman Umum (*Server, Container, Monitoring*): Lingkup tampilan terbatas pada `company_id`.
3. **Penyajian Tabel & Fitur Ekspor**:
   * Seluruh tabel daftar data menggunakan **DataTable** (Next-Shadcn / TanStack Table) yang mendukung pagination, sorting, dan filtering.
   * Setiap DataTable wajib dilengkapi menu **Export Data** ke format **CSV**, **JSON**, dan **Excel (.xlsx)**.
4. Buat API Route BFF Next.js (`/api/proxy/...`) untuk mengelola JWT dalam *secure HttpOnly cookie*.
5. Pastikan masukan UUID dilakukan melalui `SearchableCombobox` berbasis pilihan label manusia.

### ⚙️ Fase 5: Agent Pemantau & Scheduler (`ai-auto`)
1. Bangun agen Golang yang dapat dikompilasi untuk OS Ubuntu (Linux ELF) dan Windows (Windows EXE).
2. Implementasikan otentikasi telemetri berbasis tanda tangan HMAC-SHA256 dengan *nonce* dan *timestamp window* (anti-replay).
3. Batasi perintah lokal agen pada *local allowlists* (dilarang mengeksekusi *arbitrary network commands*).

### 🧪 Fase 6: Pengujian Automated & SecOps Baseline (`ai-docs`)
1. Jalankan pengujian fungsionalitas di `osc_docs/test_flows/` menggunakan Python.
2. Jalankan pengujian celah keamanan di `osc_docs/test_guard/` untuk memverifikasi proteksi SQL Injection, isolasi tenant cross-company, dan parsing XML.
3. Dokumentasikan seluruh laporan hasil uji di `osc_docs/notes/`.

### 🐳 Fase 7: Docker Compose Test Flight, Verifikasi & Auditing Kode Produksi (`ai-auto`, `ai-docs`, `ai-main`)
1. **Konfigurasi Containerization (`docker-compose.yml`)**:
   * Pengatur orkestrasi multi-container: `osc_base` (PostgreSQL 16), `osc_rest` (Rust API), `osc_site` (Next.js), dan `osc_auto` (Golang Agent) dengan Docker Secrets.
   * Pengaturan isolasi jaringan inter-container, pengerasan *health checks* (`/healthz`), dan persistent volumes.
2. **Auditing & Verifikasi Kode Produksi (Production Code Readiness Check)**:
   * **Static Analysis & Linting**: `cargo clippy` & `cargo audit` (Rust), `eslint` & `tsc --noEmit` (TypeScript), `golangci-lint` (Golang), serta `flake8` (Python) dan *container vulnerability scan*.
   * **Multi-Stage Docker Build Audit**: Memastikan image berukuran minimal, menggunakan *non-root user*, dan membersihkan pustaka build/compiler dari container akhir.
   * **Secret Hardening Check**: Verifikasi zero hardcoded credentials/secrets di repositori dan Dockerfile; pengunaan environment variable `.env`.
3. **Simulasi Test Flight End-to-End**:
   * Menjalankan seluruh stack melalui `./scripts/deploy.sh` dan memeriksa kesehatan dengan `./scripts/healthcheck.sh`. Gunakan host uji terpisah ketika IP produksi pada `blackbox` sedang dipakai. [Panduan Compose produksi](README.md)
   * Pengecekan *readiness & liveness probes* pada seluruh service container.
   * Menjalankan pengujian otomatis `test_flows` dan `test_guard` secara langsung terhadap lingkungan Docker Compose test flight.

---

## 2. Aturan Pencatatan & Log Pengerjaan (`notes/`)

Seluruh agen wajib mencatat setiap aktivitas pengerjaan ke dalam folder `notes/` masing-masing menggunakan format **Bahasa Indonesia**:

* **Lokasi Folder**:
  * `ai-main` ➔ `osc_note/YYYYMMDD-XXX.md`
  * `ai-docs` ➔ `osc_docs/notes/YYYYMMDD-XXX.md`
  * `ai-base` ➔ `osc_base/notes/YYYYMMDD-XXX.md`
  * `ai-rest` ➔ `osc_rest/notes/YYYYMMDD-XXX.md`
  * `ai-site` ➔ `osc_site/notes/YYYYMMDD-XXX.md`
  * `ai-auto` ➔ `osc_auto/notes/YYYYMMDD-XXX.md`

* **Format Berkas Catatan**:
  ```markdown
  # Catatan Pengerjaan — [Nama Komponen/Fitur]
  Tanggal : YYYY-MM-DD
  Sequence: YYYYMMDD-XXX
  Agen    : [Nama Agent, contoh: ai-rest]

  ## 1. Objektif
  [Penjelasan singkat tujuan pengerjaan]

  ## 2. Lingkup & Keputusan Arsitektur
  [Detail keputusan teknis dan perubahan file]

  ## 3. Hasil Pengerjaan
  [Daftar fitur / file yang berhasil dibuat]

  ## 4. Bukti Verifikasi
  [Status pengujian: passed / failed / not run]
  ```

---

## 3. Standar Kebijakan Keamanan (Security Policy Checklist)

1. **Zero Plaintext Password**: Dilarang menyimpan password mentah. Password *backup recovery* wajib menggunakan Argon2 hashing.
2. **Fail-Closed Multi-Tenancy**: Jika konteks `company_id` atau `area_id` tidak valid/missing, request backend wajib langsung ditolak (HTTP 401/403).
3. **No Raw Secrets in JS**: Rahasia API dan Token JWT dilarang disimpan di `localStorage` atau `sessionStorage` browser.
4. **Log Redaction**: Seluruh payload request yang mengandung kata sandi, token, atau rahasia wajib disunting (*redacted*) sebelum dicatat ke `log_activity` atau `log_system_event`.
5. **Container Hardening**: Container Docker wajib berjalan menggunakan akun *non-root*, membatasi resource (CPU/Memory limits), dan memverifikasi *health checks* sebelum siap menerima traffic produksi.
