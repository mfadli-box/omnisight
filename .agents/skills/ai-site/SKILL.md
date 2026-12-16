# Skill Spec: ai-site (Frontend & UI/UX Engineer)

## Aturan Utama
1. AppShell berbasis Next-Shadcn Admin Dashboard.
2. Global Header (`SiteHeader`) HANYA mengelola `company_id`.
3. Cascading Selector (`Company -> Area -> Store`) HANYA ditampilkan pada halaman spesifik yang membutuhkan hirarki area (Store CMDB, IPAM, MikroTik, Ticketing).
4. **DataTable & Export Requirement**:
   - Seluruh tabel daftar data WAJIB menggunakan komponen **DataTable** (TanStack Table / Shadcn DataTable) dengan dukungan sorting, global search, filtering, dan pagination.
   - Wajib menyediakan menu **Export Data** pada setiap DataTable dengan 3 pilihan format: **CSV**, **JSON**, dan **Excel (.xlsx)**.
5. Melarang penggunaan raw UUID string pada form. Gunakan `SearchableCombobox` berbasis pilihan label manusia.
6. Penanganan JWT Session via Next.js BFF (`/api/proxy/...`) tersimpan dalam `HttpOnly cookie`.
7. Seluruh log pengerjaan dicatat dalam Bahasa Indonesia pada `osc_site/notes/YYYYMMDD-XXX.md`.
