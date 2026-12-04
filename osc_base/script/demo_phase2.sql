-- Tambahkan akses baca Tahap 2 hanya untuk peran demo yang sudah tersedia.
INSERT INTO dat_permission (role_id,menu_id,can_read)
SELECT r.role_id,m.menu_id,true FROM dat_role r CROSS JOIN dat_menu m
WHERE r.role_code='DEMO_PHASE1' AND r.role_name='Peninjau Tahap 1'
  AND m.sub_module_code IN ('CT01','CT02','MN02','NP01') AND m.is_active
ON CONFLICT (role_id,menu_id) DO NOTHING;

INSERT INTO dat_docker_host(company_id,host_name)
SELECT c.company_id,'Docker lokal OmniSight'
FROM dat_company c WHERE c.company_code='CP-HOLDING'
  AND EXISTS (SELECT 1 FROM dat_server s WHERE s.company_id=c.company_id AND s.environment='demo' AND s.is_active)
  AND NOT EXISTS (SELECT 1 FROM dat_docker_host h WHERE h.company_id=c.company_id AND h.is_active);

INSERT INTO dat_uptime_target(company_id,target_name,endpoint_url,check_interval_s)
SELECT c.company_id,'Halaman login OmniSight','http://osc_site:3000/login',30
FROM dat_company c WHERE c.company_code='CP-HOLDING'
  AND EXISTS (SELECT 1 FROM dat_server s WHERE s.company_id=c.company_id AND s.environment='demo' AND s.is_active)
  AND NOT EXISTS (SELECT 1 FROM dat_uptime_target t WHERE t.company_id=c.company_id AND t.endpoint_url='http://osc_site:3000/login');
