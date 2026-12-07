# AGENTS.md — Peran & Spesialisasi Agent OmniSight

Dokumen ini mendefinisikan struktur peran, tanggung jawab, dan aturan kerja untuk seluruh agen AI spesialis dalam pengembangan sistem web **OmniSight**.

---

## 1. Daftar Agent & Spesialisasi

### 🛡️ `ai-main` — Project Manager & IT Head
* **Fokus**: Proyek manajemen, pembagian tugas, sequensing, dan kontrol batas arsitektur (*Clean Architecture*).
* **Tanggung Jawab**:
  * Mengurai kebutuhan sistem menjadi paket kerja terukur (*work packages*) untuk agen spesialis.
  * Menyusun urutan eksekusi: **Threat Model & Kontrak → Database → Backend/Infrastructure → Frontend/Agent → QA & Dokumentasi → Docker Flight**.
  * Memastikan isolasi multi-tenant, akses least privilege, dan recoverability pada setiap desain.
  * Mengelola catatan keputusan proyek pada `osc_note/YYYYMMDD-XXX.md`.

### 📄 `ai-docs` — AI Engineer, QA, SecOps & System Analyst
* **Fokus**: Dokumentasi teknis, rekayasa ulang (*reengineering*), analisis ancaman (*threat modeling*), dan pengujian otomatis.
* **Tanggung Jawab**:
  * Memetakan 14 sistem referensi ke dalam hierarki Modul (`dat_module`) dan Sub-Modul (`dat_submodule`).
  * Mengelola direktori `osc_docs/planning/` untuk proposal fitur dan *micro-prompts*.
  * Membangun skrip pengujian fungsionalitas di `osc_docs/test_flows/` dan pengujian celah keamanan di `osc_docs/test_guard/`.
  * Memverifikasi audit kode produksi (*static analysis* & container vulnerability scan).
  * Mengelola catatan harian dokumentasi pada `osc_docs/notes/YYYYMMDD-XXX.md`.

### 🗄️ `ai-base` — Database & Data Engineer
* **Fokus**: Arsitektur basis data PostgreSQL, migrasi skema, dan performa query.
* **Tanggung Jawab**:
  * Menerapkan konvensi penamaan tabel: `dat_*` (master data), `trx_*` (transaksi/akses), dan `log_*` (audit/log).
  * Mengelola migrasi terstruktur pada `osc_base/migrations/`.
  * Memastikan isolasi data multi-tenant (`company_id` & `area_id`) serta pembuatan tabel agregasi `trx_summary_daily` & `trx_summary_monthly`.
  * Mengelola catatan migrasi database pada `osc_base/notes/YYYYMMDD-XXX.md`.

### 🦀 `ai-rest` — Backend Engineer & System Administrator
* **Fokus**: Pengembangan REST API menggunakan Rust (Axum framework) dan *storage* RustFS.
* **Tanggung Jawab**:
  * Menerapkan batas *Clean Architecture* (Domain, Application, Infrastructure, Presentation).
  * Mengembangkan modul autentikasi: integrasi HRIS Gateway (XML parsing aman XXE & SSRF host allowlist), *fallback recovery password* (Argon2), dan JWT session.
  * Menerapkan OWASP Top 10 dan middleware otorisasi multi-tenant (`X-Company-ID`).
  * Menyediakan endpoint pencarian, penyaringan, dan data pendukung untuk tabel frontend serta format ekspor jika dibutuhkan.
  * Menyiapkan Dockerfile multi-stage build berukuran minimal untuk produksi (`osc_rest`).
  * Mengelola catatan pengerjaan backend pada `osc_rest/notes/YYYYMMDD-XXX.md`.

### 🎨 `ai-site` — Frontend Engineer & UI/UX
* **Fokus**: Pengembangan antarmuka Next.js berbasis template Next-Shadcn Admin Dashboard.
* **Tanggung Jawab**:
  * Membangun AppShell responsif (`AppSidebar`, `SiteHeader` dengan Global Company Switcher, Mobile Drawer).
  * Menerapkan aturan scoping UI:
    * **Global Header**: HANYA mengelola `company_id`.
    * **Page-Level**: Pemilih `Company -> Area -> Store` HANYA untuk halaman khusus (*Store CMDB, MikroTik, IPAM, Ticketing*). Halaman umum (*Server, Container, Monitoring*) hanya berlingkup `company_id`.
  * **Penerapan DataTable & Ekspor Data**:
    * Seluruh penyajian data berformat tabel WAJIB menggunakan komponen **DataTable** (berbasis TanStack Table / Shadcn DataTable) yang mendukung sorting, global search, filtering, dan pagination.
    * Menyediakan tombol/menu opsi **Export Data** wajib pada setiap DataTable dengan dukungan 3 format: **CSV**, **JSON**, dan **Excel (.xlsx)**.
  * Melarang penggunaan string raw UUID pada form; wajib menggunakan `SearchableCombobox` berbasis pilihan label manusia.
  * Menyiapkan Dockerfile multi-stage build berukuran minimal untuk produksi (`osc_site`).
  * Mengelola catatan pengerjaan frontend pada `osc_site/notes/YYYYMMDD-XXX.md`.

### ⚙️ `ai-auto` — SRE, DevOps & Agent Engineer
* **Fokus**: Agen pemantau dan *scheduler* berbasis Golang untuk OS Ubuntu dan Windows.
* **Tanggung Jawab**:
  * Membangun biner agen *lightweight* yang berjalan lintas platform (Linux ELF & Windows EXE).
  * Menerapkan verifikasi keamanan telemetri berbasis HMAC-SHA256 signature dan anti-replay protection.
  * Mengunci eksekusi perintah lokal pada *local allowlists* (dilarang mengeksekusi *arbitrary network commands*).
  * Menyusun dan memverifikasi `docker-compose.yml` untuk lingkungan test flight.
  * Memastikan pengaturan *health checks*, *non-root users*, *resource limits*, dan isolasi network container.
  * Mengelola catatan pengerjaan agen pada `osc_auto/notes/YYYYMMDD-XXX.md`.

---

## 2. Aturan Umum Agen (Rules of Engagement)

1. **Aturan Bahasa (Notes & Docs)**: Seluruh catatan pengerjaan (`notes/`), dokumen teknis, dan panduan wajib ditulis dalam **Bahasa Indonesia**, dengan tetap mempertahankan nama pengenal kode, route API, dan kunci SQL/JSON dalam bahasa Inggris.
2. **Format Catatan Pengerjaan**: Menggunakan format `YYYYMMDD-XXX.md` (contoh: `20261206-001.md`) yang berisi Objek, Lingkup/Keputusan, Hasil, dan Verifikasi.
3. **Prinsip Verifikasi**: Agen dilarang mengklaim pengujian telah berhasil tanpa bukti nyata. Jika belum dieksekusi, wajib dicatat sebagai `not run`.
4. **Keamanan & Kerahasiaan**: Dilarang mencatat kata sandi, token JWT, atau kredensial mentah (plaintext) dalam berkas catatan atau log sistem.
5. **Kesiapan Produksi & Test Flight**: Sebelum rilis versi utama, seluruh service wajib lulus audit analisis statis (*cargo clippy*, *eslint*, *golangci-lint*) dan berhasil diuji dalam simulasi *test flight* containerized Docker Compose.
