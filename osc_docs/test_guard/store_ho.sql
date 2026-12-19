-- Pastikan perluasan khusus AM05 tidak terbawa ke akses tabel dari modul lain.
BEGIN;
DO $$
DECLARE
    tenant uuid := gen_random_uuid();
    actor uuid := gen_random_uuid();
    ho uuid := gen_random_uuid();
    branch uuid := gen_random_uuid();
BEGIN
    INSERT INTO dat_company(id,code,name) VALUES (tenant,'HOQA','Uji HO');
    INSERT INTO dat_user(id,username,display_name)
      VALUES (actor,'qa.ho','Petugas');
    INSERT INTO dat_area(id,company_id,code,name) VALUES (ho,tenant,'HOQA-HO','Pusat'),(branch,tenant,'CAB','Cabang');
    UPDATE dat_user SET primary_company_id=tenant,primary_area_id=ho WHERE id=actor;
    INSERT INTO trx_user_company_access(user_id,company_id) VALUES (actor,tenant);
    INSERT INTO dat_store(store_code,company_id,area_id,store_name) VALUES ('HOQA-CAB',tenant,branch,'Cabang');
    PERFORM set_config('omnisight.company_id',tenant::text,true);
    PERFORM set_config('omnisight.user_id',actor::text,true);
    PERFORM set_config('omnisight.section','AM05',true);
    SET LOCAL ROLE omnisight_user;
    IF EXISTS (SELECT FROM dat_store) THEN RAISE EXCEPTION 'Area Utama membuka akses'; END IF;
    RESET ROLE;
    INSERT INTO trx_user_area_access(user_id,company_id,area_id) VALUES (actor,tenant,ho);
    SET LOCAL ROLE omnisight_user;
    IF (SELECT count(*) FROM dat_store) <> 1 THEN RAISE EXCEPTION 'Toko cabang tidak tersedia'; END IF;
    IF public.cmdb_area_allowed(tenant,branch) THEN RAISE EXCEPTION 'Izin IPAM meluas'; END IF;
    PERFORM set_config('omnisight.section','TC01',true);
    IF EXISTS (SELECT FROM dat_store) THEN RAISE EXCEPTION 'Cakupan tiket meluas'; END IF;
    PERFORM set_config('omnisight.section','AM05',true);
    PERFORM set_config('omnisight.area_id',ho::text,true);
    IF EXISTS (SELECT FROM dat_store) THEN RAISE EXCEPTION 'Filter area diabaikan'; END IF;
END $$;
ROLLBACK;
