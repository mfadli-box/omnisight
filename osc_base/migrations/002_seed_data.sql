BEGIN;

INSERT INTO public.dat_company (id, code, name) VALUES
    ('11111111-1111-1111-1111-111111111111', 'CORP-HQ', 'OmniSight Enterprise HQ'),
    ('22222222-2222-2222-2222-222222222222', 'RETAIL-WEST', 'OmniSight Retail Wilayah Barat')
ON CONFLICT (code) DO NOTHING;

INSERT INTO public.dat_area (company_id, code, name)
SELECT c.id, area.code, area.name
FROM (VALUES
    ('CORP-HQ', 'AREA-HQ-DC', 'Data Center Utama HQ'),
    ('RETAIL-WEST', 'AREA-JKT-STORE', 'Wilayah Toko Jakarta dan Tangerang'),
    ('RETAIL-WEST', 'AREA-BDG-STORE', 'Wilayah Toko Bandung dan Sekitarnya')
) AS area(company_code, code, name)
JOIN public.dat_company c ON c.code = area.company_code
ON CONFLICT (company_id, code) DO NOTHING;

-- Saat seed dijalankan ulang pada skema lama, pertahankan ID modul yang sama.
UPDATE public.dat_module SET code = 'PM' WHERE code = 'PAM';

INSERT INTO public.dat_module (code, name) VALUES
    ('SM', 'System Management'),
    ('GW', 'Gateway Service'),
    ('CM', 'Container Management'),
    ('MS', 'Monitoring System'),
    ('NM', 'Network Infrastructure'),
    ('AM', 'Asset & CMDB System'),
    ('TC', 'Ticketing & Service Desk'),
    ('SC', 'Security & SIEM'),
    ('PM', 'Privileged Access')
ON CONFLICT (code) DO NOTHING;

CREATE TEMP TABLE seed_submodule (module_code text, code text, name text) ON COMMIT DROP;
INSERT INTO seed_submodule VALUES
    ('SM', 'SM01', 'User & RBAC Management'),
    ('SM', 'SM02', 'Dynamic Schema'),
    ('GW', 'GW01', 'MCP Routing Engine'),
    ('CM', 'CM01', 'Docker Stacks'),
    ('CM', 'CM02', 'Container Security'),
    ('MS', 'MS01', 'Lightweight Telemetry'),
    ('MS', 'MS02', 'Uptime & Status Page'),
    ('MS', 'MS03', 'Enterprise Metrics'),
    ('NM', 'NM01', 'Reverse Proxy UI'),
    ('NM', 'NM02', 'SNMP Network Engine'),
    ('AM', 'AM01', 'Asset Tracking'),
    ('AM', 'AM02', 'DCIM & IPAM'),
    ('AM', 'AM03', 'Hardware Lifecycle'),
    ('TC', 'TC01', 'ITIL Service Desk'),
    ('SC', 'SC01', 'Threat Detection SIEM'),
    ('PM', CASE WHEN EXISTS (
        SELECT FROM public.dat_submodule s JOIN public.dat_module m ON m.id = s.module_id
        WHERE m.code = 'PM' AND s.code = 'PAM01'
    ) THEN 'PAM01' ELSE 'PM01' END, 'Bastion Host PAM');

INSERT INTO public.dat_submodule (module_id, code, name)
SELECT m.id, s.code, s.name
FROM seed_submodule s JOIN public.dat_module m ON m.code = s.module_code
ON CONFLICT (module_id, code) DO NOTHING;

INSERT INTO public.dat_permission (submodule_id, code, name)
SELECT s.id, seed.code || '.' || action.code, action.label
FROM seed_submodule seed
JOIN public.dat_module m ON m.code = seed.module_code
JOIN public.dat_submodule s ON s.module_id = m.id AND s.code = seed.code
CROSS JOIN (VALUES
    ('READ', 'Lihat'), ('CREATE', 'Buat'), ('UPDATE', 'Ubah'),
    ('DELETE', 'Hapus'), ('EXPORT', 'Ekspor')
) AS action(code, label)
ON CONFLICT (submodule_id, code) DO NOTHING;

INSERT INTO public.dat_role (company_id, code, name)
SELECT c.id, role.code, role.name
FROM public.dat_company c
CROSS JOIN (VALUES
    ('ROLE_SUPER_ADMIN', 'Super Administrator'),
    ('ROLE_COMPANY_ADMIN', 'Company Administrator'),
    ('ROLE_AREA_MANAGER', 'Area Manager'),
    ('ROLE_STORE_OPERATOR', 'Store Operator'),
    ('ROLE_AUDITOR', 'Security Auditor')
) AS role(code, name)
WHERE c.code IN ('CORP-HQ', 'RETAIL-WEST')
ON CONFLICT (company_id, code) DO NOTHING;

-- Akun awal membutuhkan provisioning pemulihan atau HRIS sebelum login.
INSERT INTO public.dat_user (id, username, display_name) VALUES
    ('90000000-0000-4000-8000-000000000001', 'superadmin', 'Global System Administrator'),
    ('90000000-0000-4000-8000-000000000002', 'admin.west', 'Administrator Wilayah Barat')
ON CONFLICT (username) DO NOTHING;

DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM public.dat_user WHERE username = 'superadmin'
        AND id = '90000000-0000-4000-8000-000000000001')
        OR NOT EXISTS (SELECT FROM public.dat_user WHERE username = 'admin.west'
        AND id = '90000000-0000-4000-8000-000000000002')
        OR NOT EXISTS (SELECT FROM public.dat_company WHERE code = 'CORP-HQ'
        AND id = '11111111-1111-1111-1111-111111111111')
        OR NOT EXISTS (SELECT FROM public.dat_company WHERE code = 'RETAIL-WEST'
        AND id = '22222222-2222-2222-2222-222222222222')
    THEN
        RAISE EXCEPTION 'Identitas seed berbenturan dengan data yang sudah ada';
    END IF;
END $$;

INSERT INTO public.trx_user_company_access (user_id, company_id)
SELECT u.id, c.id
FROM (VALUES
    ('superadmin', 'CORP-HQ'), ('superadmin', 'RETAIL-WEST'), ('admin.west', 'RETAIL-WEST')
) AS access(username, company_code)
JOIN public.dat_user u ON u.username = access.username
JOIN public.dat_company c ON c.code = access.company_code
ON CONFLICT (user_id, company_id) DO NOTHING;

INSERT INTO public.trx_user_role (user_id, company_id, role_id)
SELECT u.id, c.id, r.id
FROM (VALUES
    ('superadmin', 'CORP-HQ', 'ROLE_SUPER_ADMIN'),
    ('superadmin', 'RETAIL-WEST', 'ROLE_SUPER_ADMIN'),
    ('admin.west', 'RETAIL-WEST', 'ROLE_COMPANY_ADMIN')
) AS assignment(username, company_code, role_code)
JOIN public.dat_user u ON u.username = assignment.username
JOIN public.dat_company c ON c.code = assignment.company_code
JOIN public.dat_role r ON r.company_id = c.id AND r.code = assignment.role_code
ON CONFLICT (user_id, company_id, role_id) DO NOTHING;

CREATE TEMP TABLE seed_role_grants ON COMMIT DROP AS
SELECT r.id AS role_id, p.id AS permission_id, s.id AS submodule_id
FROM public.dat_role r
JOIN public.dat_company c ON c.id = r.company_id
CROSS JOIN seed_submodule seed
JOIN public.dat_module m ON m.code = seed.module_code
JOIN public.dat_submodule s ON s.module_id = m.id AND s.code = seed.code
JOIN public.dat_permission p ON p.submodule_id = s.id
    AND p.code IN (seed.code || '.READ', seed.code || '.CREATE', seed.code || '.UPDATE',
                   seed.code || '.DELETE', seed.code || '.EXPORT')
WHERE c.code IN ('CORP-HQ', 'RETAIL-WEST')
AND (r.code = 'ROLE_SUPER_ADMIN'
    OR (c.code = 'RETAIL-WEST' AND r.code = 'ROLE_COMPANY_ADMIN'));

DO $$
BEGIN
    IF to_regclass('public.trx_role_permission_legacy') IS NULL THEN
        INSERT INTO public.trx_role_permission (role_id, permission_id)
        SELECT role_id, permission_id FROM seed_role_grants
        ON CONFLICT (role_id, permission_id) DO NOTHING;
    ELSE
        INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
        SELECT DISTINCT role_id, submodule_id, true, true, true, true, true FROM seed_role_grants
        ON CONFLICT (role_id, sub_module_id) DO NOTHING;
    END IF;
END;
$$;

COMMIT;
