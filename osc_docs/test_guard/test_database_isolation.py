import unittest

from osc_docs.db_test import check_database


class DatabaseIsolationTest(unittest.TestCase):
    def test_recovery_and_sessions_are_scoped(self):
        check_database("""
INSERT INTO public.dat_company (id, code, name) VALUES
    ('10000000-0000-4000-8000-000000000001', 'QA-A', 'Perusahaan uji A'),
    ('10000000-0000-4000-8000-000000000002', 'QA-B', 'Perusahaan uji B');
INSERT INTO public.dat_user (id, username, display_name) VALUES
    ('20000000-0000-4000-8000-000000000001', 'qa.user', 'Pengguna uji');
INSERT INTO public.trx_user_company_access (user_id, company_id)
SELECT '20000000-0000-4000-8000-000000000001', id FROM public.dat_company;
INSERT INTO public.trx_user_hris_recovery (user_id, company_id, password_hash)
SELECT user_id, company_id, '$argon2id$v=19$m=19456,t=2,p=1$' || repeat('A', 22) || '$' || repeat('A', 43)
FROM public.trx_user_company_access;

SET LOCAL ROLE omnisight_user;
DO $$
BEGIN
    IF EXISTS (SELECT FROM public.trx_user_hris_recovery) THEN
        RAISE EXCEPTION 'Recovery terlihat tanpa konteks perusahaan';
    END IF;
    PERFORM set_config('omnisight.company_id', '10000000-0000-4000-8000-000000000001', true);
    IF (SELECT count(*) FROM public.trx_user_hris_recovery) <> 1
        OR EXISTS (SELECT FROM public.trx_user_hris_recovery
                   WHERE company_id = '10000000-0000-4000-8000-000000000002') THEN
        RAISE EXCEPTION 'Recovery tidak terisolasi per perusahaan';
    END IF;
    IF has_function_privilege(current_user, 'public.run_database_maintenance()', 'EXECUTE')
        OR has_table_privilege(current_user, 'public.trx_platform_auth_session', 'SELECT')
        OR has_function_privilege(current_user, 'public.platform_login_account()', 'EXECUTE')
        OR EXISTS (SELECT FROM public.dat_user WHERE is_platform_root) THEN
        RAISE EXCEPTION 'Role runtime memiliki hak operasional atau sesi platform';
    END IF;
END
$$;
RESET ROLE;

SET LOCAL ROLE omnisight_platform;
DO $$
BEGIN
    IF has_table_privilege(current_user, 'public.trx_platform_auth_session', 'SELECT')
        OR has_column_privilege(current_user, 'public.dat_user', 'local_password_hash', 'SELECT')
        OR has_table_privilege(current_user, 'public.dat_company', 'INSERT')
        OR EXISTS (SELECT FROM public.platform_login_account()) THEN
        RAISE EXCEPTION 'Role platform memiliki akses langsung atau melihat akun root nonaktif';
    END IF;
END
$$;
RESET ROLE;

INSERT INTO public.trx_auth_session (id, company_id, user_id, expires_at)
SELECT gen_random_uuid(), company_id, user_id, now() + interval '10 minutes'
FROM public.trx_user_company_access;
UPDATE public.dat_user SET status = 'SUSPENDED' WHERE username = 'qa.user';
DO $$
BEGIN
    IF EXISTS (SELECT FROM public.trx_auth_session) THEN
        RAISE EXCEPTION 'Sesi lama belum dicabut di semua perusahaan';
    END IF;
    BEGIN
        INSERT INTO public.trx_auth_session (id, company_id, user_id, expires_at)
        SELECT gen_random_uuid(), company_id, user_id, now() + interval '10 minutes'
        FROM public.trx_user_company_access LIMIT 1;
        RAISE EXCEPTION 'Sesi dibuat untuk akun tersuspensi';
    EXCEPTION WHEN insufficient_privilege THEN
        NULL;
    END;
    BEGIN
        UPDATE public.dat_user SET status = 'ACTIVE' WHERE username = 'root';
        RAISE EXCEPTION 'Root aktif tanpa kredensial dan MFA';
    EXCEPTION WHEN check_violation THEN
        NULL;
    END;
END
$$;
""")
