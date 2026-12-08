BEGIN;

-- Pertahankan ID saat seed dijalankan langsung pada katalog lama.
UPDATE public.dat_module SET code = 'TL' WHERE code = 'TEL';

INSERT INTO public.dat_module AS module (code, name, icon, sort_order) VALUES
    ('SM', 'System Management', 'Users', 10),
    ('GW', 'Gateway Service', 'Waypoints', 20),
    ('AM', 'Asset & CMDB System', 'Database', 30),
    ('SC', 'Security & SIEM', 'Shield', 40),
    ('PM', 'Privileged Access', 'KeyRound', 50),
    ('MS', 'Monitoring System', 'Activity', 60),
    ('TL', 'Telemetry', 'Radio', 70)
ON CONFLICT (code) DO UPDATE SET
    icon = COALESCE(module.icon, EXCLUDED.icon),
    sort_order = CASE WHEN module.sort_order = 0 THEN EXCLUDED.sort_order ELSE module.sort_order END;

INSERT INTO public.dat_sub_module AS submodule (module_id, sub_code, sub_name, route_path)
SELECT module.id, spec.code, spec.name, spec.route
FROM public.dat_module module
CROSS JOIN (VALUES
    ('SM01', 'User Management', '/users'),
    ('SM02', 'Role & Permission', '/roles')
) AS spec(code, name, route)
WHERE module.code = 'SM'
ON CONFLICT (module_id, sub_code) DO UPDATE SET
    sub_name = CASE WHEN submodule.sub_name IN ('User & RBAC Management', 'Dynamic Schema')
                    THEN EXCLUDED.sub_name ELSE submodule.sub_name END,
    route_path = COALESCE(submodule.route_path, EXCLUDED.route_path);

INSERT INTO public.dat_role (code, name, description) VALUES
    ('SUPER_ADMIN', 'Super Administrator', 'Administrasi penuh setelah role ditugaskan ke perusahaan.'),
    ('COMPANY_ADMIN', 'Company Administrator', 'Administrasi pengguna dan peran pada perusahaan penugasan.'),
    ('OPERATOR', 'Operator', 'Hak operasional diberikan melalui matriks perusahaan.'),
    ('AUDITOR', 'Auditor', 'Akses untuk melihat pengguna dan peran pada perusahaan penugasan.')
ON CONFLICT (code) WHERE company_id IS NULL DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
SELECT r.id, s.sub_module_id, true,
       r.code IN ('SUPER_ADMIN', 'COMPANY_ADMIN'),
       r.code IN ('SUPER_ADMIN', 'COMPANY_ADMIN'),
       r.code = 'SUPER_ADMIN', r.code = 'SUPER_ADMIN'
FROM public.dat_role r
CROSS JOIN public.dat_sub_module s
WHERE r.company_id IS NULL
  AND (r.code = 'SUPER_ADMIN' OR (r.code IN ('COMPANY_ADMIN', 'AUDITOR') AND s.sub_code IN ('SM01', 'SM02')))
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

COMMIT;
