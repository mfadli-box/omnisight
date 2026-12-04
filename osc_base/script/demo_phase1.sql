-- Persiapan demo dengan akun baca saja. Isi variabel psql dari penyedia kredensial.
SELECT c.company_id AS demo_company, a.area_id AS demo_area
FROM dat_company c JOIN dat_area a USING (company_id)
WHERE c.company_code='CP-HOLDING' AND a.area_code='AR-HQ'
  AND c.is_active AND a.is_active AND NOT c.has_hris_link AND NOT c.is_mfa_active
\gset

INSERT INTO dat_server
    (company_id,area_id,server_hostname,ip_address,agent_node_id,environment)
VALUES (:'demo_company',:'demo_area','OmniSight Docker Demo','192.0.2.90',:'demo_agent_id','demo')
ON CONFLICT (agent_node_id) DO NOTHING;

SELECT server_id AS demo_server FROM dat_server
WHERE agent_node_id=:'demo_agent_id' AND company_id=:'demo_company' AND area_id=:'demo_area'
  AND environment='demo' AND is_active
\gset

INSERT INTO dat_agent_config (server_id) VALUES (:'demo_server')
ON CONFLICT (server_id) DO NOTHING;

INSERT INTO dat_role (role_code,role_name) VALUES ('DEMO_PHASE1','Peninjau Tahap 1')
ON CONFLICT (role_code) DO NOTHING;

SELECT role_id AS demo_role FROM dat_role
WHERE role_code='DEMO_PHASE1' AND role_name='Peninjau Tahap 1'
\gset

INSERT INTO dat_permission (role_id,menu_id,can_read)
SELECT :'demo_role',menu_id,true FROM dat_menu
WHERE sub_module_code IN ('CM02','CM03','MN01','SE01') AND is_active
ON CONFLICT (role_id,menu_id) DO NOTHING;

INSERT INTO dat_user (username,email,password_hash)
VALUES (:'demo_username',:'demo_username' || '@example.invalid',:'demo_hash')
RETURNING user_id AS demo_user
\gset

INSERT INTO dat_employee (user_id,employee_nik,full_name,home_company_id,home_area_id)
VALUES (:'demo_user',:'demo_username','Peninjau Demo OmniSight',:'demo_company',:'demo_area');

INSERT INTO trx_user_company (user_id,company_id,role_id)
VALUES (:'demo_user',:'demo_company',:'demo_role');

INSERT INTO trx_user_area (user_id,company_id,area_id)
VALUES (:'demo_user',:'demo_company',:'demo_area');
