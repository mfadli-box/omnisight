-- Uji RLS dengan data sementara. Jalankan sebagai postgres dalam database uji.
BEGIN;
DO $$
DECLARE
    tenant uuid := gen_random_uuid();
    actor uuid := gen_random_uuid();
    allowed uuid := gen_random_uuid();
    denied uuid := gen_random_uuid();
BEGIN
    INSERT INTO dat_company(id,code,name) VALUES (tenant,'QA-AREA','Uji area');
    INSERT INTO dat_user(id,username,display_name) VALUES (actor,'qa.area','Uji area');
    INSERT INTO dat_area(id,company_id,code,name) VALUES (allowed,tenant,'A','A'),(denied,tenant,'B','B');
    INSERT INTO trx_user_company_access(user_id,company_id) VALUES (actor,tenant);
    INSERT INTO trx_user_area_access(user_id,company_id,area_id) VALUES (actor,tenant,allowed);
    INSERT INTO dat_store(store_code,company_id,area_id,store_name) VALUES ('QA-B',tenant,denied,'B');
    PERFORM set_config('omnisight.company_id',tenant::text,true);
    PERFORM set_config('omnisight.user_id',actor::text,true);
    SET LOCAL ROLE omnisight_user;
    INSERT INTO dat_store(store_code,company_id,area_id,store_name) VALUES ('QA-A',tenant,allowed,'A');
    UPDATE dat_store SET store_name='Baru' WHERE store_code='QA-A';
    IF NOT FOUND OR (SELECT count(*) FROM dat_store) <> 1 THEN RAISE EXCEPTION 'Cakupan salah'; END IF;
    UPDATE dat_store SET store_name='Gagal' WHERE store_code='QA-B';
    IF FOUND THEN RAISE EXCEPTION 'Toko area lain dapat diubah'; END IF;
    BEGIN
        UPDATE dat_store SET area_id=denied WHERE store_code='QA-A';
        RAISE EXCEPTION 'Pemindahan tidak sah berhasil';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        INSERT INTO dat_store(store_code,company_id,area_id,store_name) VALUES ('QA-C',tenant,denied,'C');
        RAISE EXCEPTION 'Pembuatan di luar area berhasil';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
END $$;
ROLLBACK;
