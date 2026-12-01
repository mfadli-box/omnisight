---
code: MP-CM00-FE
module: CM00 (App Shell & Global Layout Governance)
owner: ai-site
target_model: gpt-6.2-astra
reasoning_effort: high
token_optimization: true
---
# Task: Complete App Shell Layout, Collapsible Sidemenu, Tenant Switcher, Dynamic Breadcrumbs & User Profile Dropdown UI

## Fast Pre-Check (Token-Saving Guard)
test -s osc_site/src/app/(dashboard)/layout.tsx && \
test -s osc_site/src/components/layout/AppSidebar.tsx && \
test -s osc_site/src/components/layout/AccountSwitcher.tsx && \
test -s osc_site/src/components/layout/HeaderNav.tsx && \
test -s osc_site/src/components/layout/Breadcrumbs.tsx && \
test -s osc_site/src/components/layout/UserProfileDropdown.tsx && \
test -s osc_site/src/context/TenantContext.tsx && \
echo "COMPLETE_SHELL_OK" || echo "COMPLETE_SHELL_MISSING"

- Jika COMPLETE_SHELL_OK: Respon "Tugas CM00-02 (Full App Shell & Governance Layout) sudah 100% selesai." dan STOP.

## Input Context & API Endpoints
- Backend REST API (osc_rest):
  - GET /api/v1/auth/me (Profil user, role, & status MFA)
  - GET /api/v1/tenant/companies (Daftar perusahaan terotorisasi via trx_user_company)
  - GET /api/v1/tenant/areas (Daftar area terotorisasi via trx_user_area)
  - POST /api/v1/tenant/switch (Pengalihan sesi konteks company/area aktif)
- Target Component Directory: osc_site/src/

## Objective & Scope

### 1. Context Provider & Global Interceptor (TenantContext.tsx)
- Kelola state global activeCompanyId, activeAreaId, dan profil user.
- Sisipkan HTTP Header X-Company-ID dan X-Area-ID secara otomatis pada setiap request client-side Axios/Fetch ke osc_rest.

### 2. Root Dashboard Layout (osc_site/src/app/(dashboard)/layout.tsx)
- Bungkus seluruh halaman dashboard dengan TenantProvider dan struktur SidebarProvider.
- Integrasikan AppSidebar di sebelah kiri dan HeaderNav di bagian atas konten utama secara responsif.

### 3. Collapsible Sidemenu Navigation (AppSidebar.tsx)
- Sajikan menu navigasi terstruktur yang dikelompokkan berdasarkan 8 Group Modul (19 Sub-Modul):
  1. Core Governance (CM): Identity (CM01), Tenant Data (CM02), Audit Trail (CM03).
  2. Container Engine (CT): Stacks (CT01), Terminal/Logs (CT02).
  3. Monitoring & Telemetry (MN): Agent Metrics (MN01), Uptime & SSL (MN02), SNMP (MN03), Alerting (MN04).
  4. SecOps & Access Guard (SE): PAM Bastion (SE01), SIEM & WAF (SE02).
  5. Network & Proxy (NP): Nginx Manager (NP01), IPAM Source of Truth (NP02).
  6. Asset & CMDB (AM): IT Asset Inventory (AM01), DCIM 42U Rack (AM02), Store CMDB (AM03).
  7. ServiceDesk (SD): Incident Tickets (SD01), SLA Escalation (SD02).
  8. AI Gateway (AG): MCP Router (AG01), Directus Work Log (AG02).
- Filter visibility rute menu secara otomatis berdasarkan izin permission user (dat_permission).
- Sediakan tombol toggle collapse/expand sidebar dengan state lokal persisten.

### 4. Tenant Account Switcher (AccountSwitcher.tsx)
- Tempatkan di header atas AppSidebar.
- Sediakan dropdown dengan fitur Searchable Combobox (pencarian nama perusahaan) untuk beralih konteks tanpa perlu re-login.
- Tampilkan badge indikator status Company yang sedang aktif.

### 5. Top Header Navigation (HeaderNav.tsx)
- Bar navigasi atas yang mengintegrasikan:
  - Button Trigger Toggle Sidebar.
  - Breadcrumbs (Navigasi jejak halaman dinamis).
  - Indikator Koneksi WebSocket Agent System Status.
  - UserProfileDropdown di pojok kanan atas.

### 6. Dynamic Path Breadcrumbs (Breadcrumbs.tsx)
- Egress jejak rute URL Next.js secara otomatis (usePathname()) menjadi label yang mudah dibaca (misal: Home > Monitoring > Agent Metrics).

### 7. User Profile Dropdown (UserProfileDropdown.tsx)
- Tampilkan foto/avatar user, Nama Lengkap, Email, dan Role Utama (dat_role).
- Tunjukkan status keamanan akun (MFA Active / Inactive).
- Sediakan aksi: Edit Profile, Security Settings, dan Logout (penghapusan token JWT & Valkey session).

## Acceptance Criteria
- [ ] Seluruh halaman (dashboard)/* ter-render rapi dengan Sidemenu navigasi lengkap 19 sub-modul.
- [ ] Sidemenu dapat di-collapse/expand dengan transisi CSS yang mulus.
- [ ] Pengalihan Perusahaan pada AccountSwitcher memperbarui data seluruh halaman secara instan tanpa page reload penuh.
- [ ] Breadcrumbs beradaptasi secara otomatis mengikuti rute navigasi yang sedang dibuka.
- [ ] Tombol Logout pada UserProfileDropdown membersihkan sesi lokal dan mengarahkan kembali ke /login.

## Command Execution
./omnisight.sh site

## Output Deliverables
1. osc_site/src/context/TenantContext.tsx
2. osc_site/src/app/(dashboard)/layout.tsx
3. osc_site/src/components/layout/AppSidebar.tsx
4. osc_site/src/components/layout/AccountSwitcher.tsx
5. osc_site/src/components/layout/HeaderNav.tsx
6. osc_site/src/components/layout/Breadcrumbs.tsx
7. osc_site/src/components/layout/UserProfileDropdown.tsx
8. Catatan kerja: `osc_site/notes/MP-CM00-FE.md`