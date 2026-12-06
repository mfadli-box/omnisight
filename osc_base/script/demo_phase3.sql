-- Gunakan hanya pada tenant demo yang sudah disiapkan oleh demo_phase1.py.
SELECT c.company_id AS demo_company, a.area_id AS demo_area, s.store_id AS demo_store
FROM dat_company c JOIN dat_area a USING (company_id)
JOIN dat_store s USING (company_id,area_id)
WHERE c.company_code='CP-HOLDING' AND a.area_code='AR-HQ' AND s.store_code='ST-HQ-TWR'
  AND EXISTS (SELECT FROM dat_server d WHERE d.company_id=c.company_id AND d.environment='demo' AND d.is_active)
\gset
INSERT INTO dat_permission(role_id,menu_id,can_read)
SELECT r.role_id,m.menu_id,true FROM dat_role r CROSS JOIN dat_menu m
WHERE r.role_code='DEMO_PHASE1' AND r.role_name='Peninjau Tahap 1'
  AND m.sub_module_code IN ('AM01','AM02','AM03','NP02','SE02','AG02') AND m.is_active
ON CONFLICT (role_id,menu_id) DO NOTHING;

INSERT INTO dat_asset_category(category_name) VALUES ('Perangkat Demo OmniSight') ON CONFLICT DO NOTHING;
INSERT INTO dat_asset(company_id,category_id,asset_tag,serial_number,asset_name,purchase_date,purchase_cost)
SELECT :'demo_company',category_id,'OMNI-DEMO-01','DEMO-SN-01','Server Aplikasi Demo',current_date - 180,10000000
FROM dat_asset_category WHERE category_name='Perangkat Demo OmniSight'
ON CONFLICT (asset_tag) DO NOTHING;

INSERT INTO trx_asset_assignment(asset_id,assigned_to_store)
SELECT a.asset_id, :'demo_store' FROM dat_asset a
WHERE a.company_id=:'demo_company' AND a.asset_tag='OMNI-DEMO-01'
  AND NOT EXISTS (SELECT FROM trx_asset_assignment x WHERE x.asset_id=a.asset_id AND x.returned_date IS NULL);

INSERT INTO dat_datacenter(company_id,dc_code,dc_name)
VALUES (:'demo_company','OMNI-DEMO','Data Center Demo') ON CONFLICT (dc_code) DO NOTHING;
INSERT INTO dat_rack_frame(datacenter_id,rack_code,rack_name)
SELECT datacenter_id,'DEMO-R01','Rak Aplikasi Demo' FROM dat_datacenter
WHERE company_id=:'demo_company' AND dc_code='OMNI-DEMO'
ON CONFLICT (datacenter_id,rack_code) DO NOTHING;
INSERT INTO trx_rack_unit_assignment(rack_id,asset_id,start_u_position,u_height,power_draw_watts)
SELECT r.rack_id,d.asset_id,12,2,260 FROM dat_asset d CROSS JOIN dat_rack_frame r JOIN dat_datacenter c USING(datacenter_id)
WHERE d.company_id=:'demo_company' AND d.asset_tag='OMNI-DEMO-01' AND c.company_id=d.company_id
  AND c.dc_code='OMNI-DEMO' AND r.rack_code='DEMO-R01'
ON CONFLICT DO NOTHING;

INSERT INTO dat_store_pos(store_id,pos_slot,pc_model,ram_capacity,printer_model)
VALUES (:'demo_store','DEMO-K01','POS Demo','8 GB','Printer Demo') ON CONFLICT (store_id,pos_slot) DO NOTHING;
INSERT INTO dat_store_edc(store_id,bank_name,edc_model,connection_type,connect_target,mid_code,tid_code)
SELECT :'demo_store','BCA','Terminal Demo','LAN','DEMO-K01','DEMO-MID-01','DEMO-TID-01'
WHERE NOT EXISTS (SELECT FROM dat_store_edc WHERE store_id=:'demo_store' AND tid_code='DEMO-TID-01');
INSERT INTO dat_store_digisign(store_id,pc_brand,pc_serial_number,rental_status,tv_unit_count,tv1_brand,tv1_serial_number)
SELECT :'demo_store','Pemutar Demo','DEMO-PLAYER-01','YA',1,'TV Demo','DEMO-TV-01'
WHERE NOT EXISTS (SELECT FROM dat_store_digisign WHERE store_id=:'demo_store' AND pc_serial_number='DEMO-PLAYER-01');

INSERT INTO dat_ip_subnet(company_id,area_id,subnet_name,cidr_prefix,gateway_ip)
VALUES (:'demo_company',:'demo_area','Subnet Dokumentasi Demo','192.0.2.0/24','192.0.2.1')
ON CONFLICT (company_id,cidr_prefix) DO NOTHING;
INSERT INTO trx_ip_allocation(subnet_id,ip_address,store_id,device_hostname,status)
SELECT subnet_id,'192.0.2.20',:'demo_store','pos-demo','ALLOCATED'
FROM dat_ip_subnet WHERE company_id=:'demo_company' AND area_id=:'demo_area'
  AND cidr_prefix='192.0.2.0/24' AND subnet_name='Subnet Dokumentasi Demo'
ON CONFLICT (subnet_id,ip_address) DO NOTHING;
