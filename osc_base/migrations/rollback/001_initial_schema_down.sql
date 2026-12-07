-- Gunakan -v rollback_database=NAMA_DB untuk mengonfirmasi database tujuan.
BEGIN;
SET LOCAL omnisight.rollback_database = :'rollback_database';
DO $$
BEGIN
    IF current_database() <> current_setting('omnisight.rollback_database') THEN
        RAISE EXCEPTION 'Nama database tidak cocok dengan konfirmasi rollback';
    END IF;
END
$$;

DROP TRIGGER IF EXISTS queue_summary_insert ON public.log_activity;
DROP TRIGGER IF EXISTS queue_summary_update ON public.log_activity;
DROP TRIGGER IF EXISTS queue_summary_delete ON public.log_activity;
DROP TRIGGER IF EXISTS queue_summary_insert ON public.log_system_event;
DROP TRIGGER IF EXISTS queue_summary_update ON public.log_system_event;
DROP TRIGGER IF EXISTS queue_summary_delete ON public.log_system_event;

DROP FUNCTION IF EXISTS public.fn_refresh_pending_summaries(integer);
DROP FUNCTION IF EXISTS public.fn_aggregate_daily_summary(uuid, date);
DROP FUNCTION IF EXISTS public.fn_queue_summary_refresh();
DROP TABLE IF EXISTS public.trx_summary_pending;

DROP TABLE public.trx_telemetry_latest, public.trx_telemetry_nonce, public.trx_auth_session;
DROP TABLE public.log_system_event, public.log_hris_auth, public.log_activity;
DROP TABLE public.trx_summary_monthly, public.trx_summary_daily;
DROP TABLE public.trx_role_permission, public.trx_user_role, public.trx_user_company_access;
DROP TABLE public.dat_permission, public.dat_submodule, public.dat_module;
DROP TABLE public.dat_role, public.dat_user, public.dat_area, public.dat_company;
COMMIT;
