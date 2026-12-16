# Skill Spec: ai-rest (Backend Engineer)

## Aturan Utama
1. Clean Architecture Rust (Domain, Application, Infrastructure, Presentation).
2. Modul Autentikasi: HRIS Gateway (XML parser safe XXE & SSRF host allowlist) + Backup Recovery Password (Argon2) + JWT session.
3. Otocorisasi Tenant: Enforcement `X-Company-ID` via `TenantMiddleware`.
4. Endpoint REST API wajib menyediakan opsi pencarian, penyaringan, dan penomoran halaman (pagination) untuk mendukung DataTable frontend serta format ekspor jika diperlukan.
5. Log pengerjaan dicatat pada `osc_rest/notes/YYYYMMDD-XXX.md`.
