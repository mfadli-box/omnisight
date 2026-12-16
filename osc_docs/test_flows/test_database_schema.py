import unittest

from osc_docs.db_test import check_database


class DatabaseSchemaTest(unittest.TestCase):
    def test_bootstrap_and_maintenance(self):
        check_database("""
DO $$
BEGIN
    IF current_setting('server_version_num')::integer / 10000 <> 19 THEN
        RAISE EXCEPTION 'Versi mayor PostgreSQL tidak sesuai';
    END IF;
    IF EXISTS (SELECT FROM pg_tables WHERE schemaname = 'public'
        AND tablename !~ '^(dat|trx|log)_') THEN
        RAISE EXCEPTION 'Prefix tabel aplikasi tidak sesuai';
    END IF;
    IF EXISTS (SELECT FROM public.dat_company) OR (SELECT count(*) FROM public.dat_user) <> 1
        OR NOT EXISTS (SELECT FROM public.dat_user
                       WHERE username = 'root' AND status = 'INACTIVE' AND is_platform_root)
        OR NOT EXISTS (SELECT FROM public.dat_sub_module WHERE sub_code = 'SM01') THEN
        RAISE EXCEPTION 'Data awal tidak sesuai';
    END IF;
END
$$;

INSERT INTO public.dat_company (code, name) VALUES ('QA', 'Perusahaan uji');
INSERT INTO public.log_activity (company_id, action, outcome)
SELECT id, 'TEST', 'OK' FROM public.dat_company WHERE code = 'QA';

SET LOCAL ROLE omnisight_maintenance;
CALL public.run_database_maintenance();
RESET ROLE;

DO $$
BEGIN
    IF (SELECT count(*) FROM public.trx_summary_daily WHERE metric_code = 'log.activity.count') <> 1
        OR (SELECT count(*) FROM public.trx_summary_monthly WHERE metric_code = 'log.activity.count') <> 1
        OR NOT EXISTS (SELECT FROM public.trx_report_summaries_daily)
        OR NOT EXISTS (SELECT FROM public.trx_report_summaries_monthly)
        OR EXISTS (SELECT FROM public.trx_summary_pending) THEN
        RAISE EXCEPTION 'Ringkasan harian atau bulanan tidak lengkap';
    END IF;
    IF (SELECT count(*) FROM pg_partition_tree('public.log_audit_trail') WHERE isleaf) <> 2 THEN
        RAISE EXCEPTION 'Partisi audit bulan ini dan bulan berikutnya tidak tersedia';
    END IF;
END
$$;
""")
