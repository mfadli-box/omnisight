---
code: MP-SE01-FE
module: SE01 (Privileged Access PAM & Bastion Terminal)
owner: ai-site
target_model: gpt-6.2-astra
reasoning_effort: high
token_optimization: true
---
# Task: Build Bastion Terminal Page, Connect Action Buttons in Vault & Session Replay UI

## Fast Pre-Check
```bash
test -s osc_site/src/components/se/BastionTerminalModal.tsx && echo "SE01_EXISTS" || echo "SE01_MISSING"
test -s osc_site/src/app/(dashboard)/se/pam-terminal/page.tsx && echo "TERMINAL_PAGE_OK" || echo "TERMINAL_PAGE_MISSING"
```

## Objective & Scope
1. Buat halaman `/se/pam-terminal/page.tsx` untuk menampilkan daftar sesi Bastion aktif dan player pemutaran ulang rekaman sesi (Session Replay Player).
2. Sediakan form vault kredensial terenkripsi (`/se/pam-vault/page.tsx`) dengan sensor penyembunyian password/private key.
3. Implementasikan modal terminal Bastion SSH (`BastionTerminalModal.tsx`) berbasis `xterm.js`.
4. Perbarui `osc_site/src/app/(dashboard)/se/pam-vault/page.tsx` dengan menambahkan tombol aksi `Connect SSH / RDP` di setiap baris tabel kredensial.
5. Saat tombol Connect diklik, buka modal `BastionTerminalModal.tsx` secara otomatis dengan menginjeksikan `credential_id` target.
6. Daftarkan menu `/se/pam-terminal` pada komponen `AppSidebar.tsx` di bawah kelompok menu SecOps.

## Acceptance Criteria
[ ] User dapat meluncurkan sesi SSH/RDP dari halaman /se/pam-vault melalui tombol Connect.
[ ] Halaman /se/pam-terminal merender daftar sesi aktif dan audit log rekaman terminal TTY.
[ ] Rute /se/pam-terminal terdaftar di Sidemenu navigasi.

## Output Deliverables
- `osc_site/src/app/(dashboard)/se/pam-terminal/page.tsx`
- `osc_site/src/app/(dashboard)/se/pam-vault/page.tsx` (Updated with Connect Action)
- `osc_site/src/components/se/BastionTerminalModal.tsx`
- `osc_site/src/components/layout/AppSidebar.tsx` (Updated Nav Routes)
- Catatan kerja: `osc_site/notes/MP-SE01-FE.md`
