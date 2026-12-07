BEGIN;

CREATE TABLE public.dat_agent (
    agent_id text PRIMARY KEY CHECK (agent_id ~ '^[A-Za-z0-9_-]{1,128}$'),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    status text NOT NULL DEFAULT 'OFFLINE' CHECK (status IN ('ONLINE', 'OFFLINE')),
    last_seen_at timestamptz,
    UNIQUE (company_id, agent_id)
);

CREATE TABLE public.trx_agent_telemetry (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id uuid NOT NULL,
    agent_id text NOT NULL,
    received_at timestamptz NOT NULL,
    payload jsonb NOT NULL CHECK (jsonb_typeof(payload) = 'object'),
    FOREIGN KEY (company_id, agent_id) REFERENCES public.dat_agent (company_id, agent_id)
);

CREATE INDEX trx_agent_telemetry_company_agent_time_idx
    ON public.trx_agent_telemetry (company_id, agent_id, received_at DESC);

ALTER TABLE public.trx_agent_telemetry ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.trx_agent_telemetry FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_agent_telemetry
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

-- Pada instalasi baru role runtime dibuat oleh 900-runtime-role.sh.
DO $grants$
BEGIN
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        GRANT SELECT (agent_id, company_id, last_seen_at), UPDATE (status, last_seen_at)
            ON public.dat_agent TO omnisight_user;
        GRANT INSERT ON public.trx_agent_telemetry TO omnisight_user;
    END IF;
END
$grants$;

COMMIT;
