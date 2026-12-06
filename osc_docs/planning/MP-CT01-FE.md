---
code: MP-CT01-FE
module: CT01 (Docker Stack Engine)
owner: ai-site
target_model: gpt-6.2-astra
reasoning_effort: high
token_optimization: true
---
# Task: Monaco Compose YAML Editor, Target Host Agent Selector & Deployment Status UI

## Fast Pre-Check
```bash
test -s osc_site/src/components/ct/MonacoComposeEditor.tsx && echo "EDITOR_EXISTS" || echo "EDITOR_MISSING"
```

## Objective & Scope
1. Tambahkan komponen dropdown **Target Host Selector** (`HostNodeCombobox.tsx`) yang menampilkan daftar `dat_docker_host` aktif (nama server, IP host, status ONLINE/OFFLINE).
2. Integrasikan `MonacoComposeEditor.tsx` untuk pengeditan berkas `docker-compose.yml` dengan validasi syntax YAML.
3. Validasi form agar tombol **Deploy Stack** hanya aktif jika `host_id` target telah dipilih dan status host berstatus `ONLINE`.
4. Tampilkan grid card status container (`RUNNING`, `STOPPED`, `DEGRADED`, `HEALTHY`) dilengkapi tombol Deploy, Restart, dan Stop.

## Acceptance Criteria
- [ ] User wajib memilih Host Server Agent (`host_id`) sebelum melakukan deploy stack.
- [ ] UI menampilkan toast warning jika mencoba deploy ke host yang berstatus `OFFLINE`.
- [ ] Payload deployment ke `osc_rest` memuat `host_id`, `stack_name`, dan `compose_content`.

## Output Deliverables
- `osc_site/src/components/ct/HostNodeCombobox.tsx`
- `osc_site/src/components/ct/MonacoComposeEditor.tsx`
- `osc_site/src/components/ct/StackStatusGrid.tsx`
- `osc_site/src/app/(dashboard)/ct/stacks/page.tsx`
- Catatan kerja: `osc_site/notes/MP-CT01-FE.md`