-- Jalankan melalui seed.py agar recovery_hash diberikan melalui stdin.
BEGIN;

INSERT INTO public.dat_company (code, name)
VALUES ('DEMO', 'OmniSight Demo')
RETURNING id AS company_id, name AS company_name
\gset

INSERT INTO public.dat_user (username, display_name, backup_password_hash)
VALUES ('demo.admin', 'Administrator Demo', :'recovery_hash')
RETURNING id AS user_id
\gset

INSERT INTO public.dat_module (code, name) VALUES
    ('SM', 'System Management'),
    ('GW', 'Gateway & Integration'),
    ('CM', 'Container Management'),
    ('DM', 'Data Management'),
    ('MS', 'Monitoring System'),
    ('NM', 'Network Management'),
    ('AM', 'Asset Management'),
    ('TC', 'Ticketing & Case Management'),
    ('SC', 'Security & Control'),
    ('PM', 'Performance & Availability Monitoring')
ON CONFLICT (code) DO NOTHING;

INSERT INTO public.dat_submodule (module_id, code, name)
SELECT module.id, entry.submodule_code, entry.submodule_name
FROM (VALUES
    ('SM', 'USERS', 'Pengguna'),
    ('GW', 'HRIS', 'Integrasi HRIS'),
    ('CM', 'CONTAINERS', 'Inventaris Container'),
    ('DM', 'CATALOG', 'Katalog Data'),
    ('MS', 'MONITORING', 'Monitoring'),
    ('NM', 'IPAM', 'Manajemen Alamat IP'),
    ('AM', 'ASSETS', 'Inventaris Aset'),
    ('TC', 'TICKETS', 'Tiket'),
    ('SC', 'AUDIT', 'Audit Keamanan'),
    ('PM', 'TELEMETRY', 'Telemetri')
) AS entry (module_code, submodule_code, submodule_name)
JOIN public.dat_module AS module ON module.code = entry.module_code
ON CONFLICT (module_id, code) DO NOTHING;

INSERT INTO public.dat_permission (submodule_id, code, name)
SELECT submodule.id, 'READ', 'Lihat Pengguna'
FROM public.dat_submodule AS submodule
JOIN public.dat_module AS module ON module.id = submodule.module_id
WHERE module.code = 'SM' AND submodule.code = 'USERS'
ON CONFLICT (submodule_id, code) DO NOTHING;

INSERT INTO public.dat_role (company_id, code, name)
VALUES (:'company_id', 'ADMIN', 'Administrator Demo')
RETURNING id AS role_id
\gset

INSERT INTO public.trx_user_company_access (user_id, company_id)
VALUES (:'user_id', :'company_id');

INSERT INTO public.trx_user_role (user_id, company_id, role_id)
VALUES (:'user_id', :'company_id', :'role_id');

COMMIT;

SELECT json_build_array(json_build_object('id', :'company_id', 'name', :'company_name'));
