BEGIN;

-- Pada database baru grant dipasang oleh 900-runtime-role.sh.
DO $grants$
BEGIN
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        GRANT SELECT (status) ON public.dat_agent TO omnisight_user;
        GRANT SELECT (id, company_id, agent_id, received_at, payload)
            ON public.trx_agent_telemetry TO omnisight_user;
    END IF;
END
$grants$;

COMMIT;
