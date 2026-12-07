BEGIN;

-- Volume yang sudah berjalan memiliki role ini. Instalasi baru membuatnya setelah migrasi.
DO $$
BEGIN
    IF EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'omnisight_user') THEN
        GRANT SELECT (id, company_id, code) ON public.dat_role TO omnisight_user;
        GRANT SELECT (user_id, company_id, role_id) ON public.trx_user_role TO omnisight_user;
    END IF;
END;
$$;

COMMIT;
