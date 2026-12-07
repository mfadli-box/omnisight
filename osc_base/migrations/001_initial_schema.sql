BEGIN;

CREATE TABLE public.dat_company (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    code text NOT NULL UNIQUE,
    name text NOT NULL,
    hris_url text,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE public.dat_area (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    code text NOT NULL,
    name text NOT NULL,
    CONSTRAINT dat_area_company_code_key UNIQUE (company_id, code),
    CONSTRAINT dat_area_company_id_key UNIQUE (company_id, id)
);

CREATE TABLE public.dat_user (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    username text NOT NULL UNIQUE,
    display_name text NOT NULL,
    backup_password_hash text,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT dat_user_argon2id_hash_check CHECK (
        backup_password_hash ~ '^[$]argon2id[$]v=19[$]m=[1-9][0-9]*,t=[1-9][0-9]*,p=[1-9][0-9]*[$][A-Za-z0-9+/]{11,}[$][A-Za-z0-9+/]{22,}$'
    )
);

CREATE TABLE public.dat_module (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    code text NOT NULL UNIQUE,
    name text NOT NULL
);

CREATE TABLE public.dat_submodule (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    module_id uuid NOT NULL REFERENCES public.dat_module (id),
    code text NOT NULL,
    name text NOT NULL,
    UNIQUE (module_id, code)
);

CREATE TABLE public.dat_role (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    code text NOT NULL,
    name text NOT NULL,
    UNIQUE (company_id, code),
    UNIQUE (company_id, id)
);

CREATE TABLE public.dat_permission (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    submodule_id uuid NOT NULL REFERENCES public.dat_submodule (id),
    code text NOT NULL,
    name text NOT NULL,
    UNIQUE (submodule_id, code)
);

CREATE TABLE public.trx_user_company_access (
    user_id uuid NOT NULL REFERENCES public.dat_user (id),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    granted_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT trx_user_company_access_user_company_key UNIQUE (user_id, company_id)
);

CREATE TABLE public.trx_user_role (
    user_id uuid NOT NULL,
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    role_id uuid NOT NULL,
    granted_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT trx_user_role_user_company_role_key UNIQUE (user_id, company_id, role_id),
    FOREIGN KEY (user_id, company_id)
        REFERENCES public.trx_user_company_access (user_id, company_id) ON DELETE CASCADE,
    FOREIGN KEY (company_id, role_id) REFERENCES public.dat_role (company_id, id)
);

CREATE TABLE public.trx_role_permission (
    role_id uuid NOT NULL REFERENCES public.dat_role (id) ON DELETE CASCADE,
    permission_id uuid NOT NULL REFERENCES public.dat_permission (id) ON DELETE CASCADE,
    PRIMARY KEY (role_id, permission_id)
);

CREATE INDEX trx_role_permission_permission_idx ON public.trx_role_permission (permission_id);

CREATE TABLE public.trx_summary_daily (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid,
    summary_date date NOT NULL,
    metric_code text NOT NULL,
    metric_value numeric NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, area_id) REFERENCES public.dat_area (company_id, id),
    UNIQUE NULLS NOT DISTINCT (company_id, summary_date, metric_code, area_id)
);

CREATE TABLE public.trx_summary_monthly (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid,
    summary_month date NOT NULL CHECK (EXTRACT(DAY FROM summary_month) = 1),
    metric_code text NOT NULL,
    metric_value numeric NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, area_id) REFERENCES public.dat_area (company_id, id),
    UNIQUE NULLS NOT DISTINCT (company_id, summary_month, metric_code, area_id)
);

CREATE TABLE public.log_activity (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid,
    user_id uuid REFERENCES public.dat_user (id),
    action text NOT NULL,
    outcome text NOT NULL,
    correlation_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, area_id) REFERENCES public.dat_area (company_id, id)
);

CREATE TABLE public.log_hris_auth (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    user_id uuid REFERENCES public.dat_user (id),
    auth_method text NOT NULL CHECK (auth_method IN ('hris', 'recovery')),
    outcome text NOT NULL,
    correlation_id uuid,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE public.log_system_event (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid,
    event_code text NOT NULL,
    severity text NOT NULL,
    correlation_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, area_id) REFERENCES public.dat_area (company_id, id)
);

CREATE INDEX trx_user_company_access_company_idx
    ON public.trx_user_company_access (company_id, user_id);
CREATE INDEX trx_user_role_company_role_idx
    ON public.trx_user_role (company_id, role_id);
CREATE INDEX trx_summary_daily_area_idx
    ON public.trx_summary_daily (company_id, area_id, summary_date);
CREATE INDEX trx_summary_monthly_area_idx
    ON public.trx_summary_monthly (company_id, area_id, summary_month);
CREATE INDEX log_activity_company_time_idx ON public.log_activity (company_id, created_at DESC);
CREATE INDEX log_activity_area_idx ON public.log_activity (company_id, area_id, created_at DESC);
CREATE INDEX log_hris_auth_company_time_idx ON public.log_hris_auth (company_id, created_at DESC);
CREATE INDEX log_system_event_company_time_idx ON public.log_system_event (company_id, created_at DESC);
CREATE INDEX log_system_event_area_idx ON public.log_system_event (company_id, area_id, created_at DESC);

-- Layanan menetapkan konteks lokal transaksi setelah memvalidasi izin pengguna.
-- Konteks company kosong menutup akses. Konteks area kosong berarti lingkup company.
DO $policies$
DECLARE
    relation_name text;
    company_column text;
    area_column text;
    scope_condition text;
BEGIN
    FOREACH relation_name IN ARRAY ARRAY[
        'dat_company', 'dat_area', 'dat_role', 'trx_user_company_access', 'trx_user_role',
        'trx_summary_daily', 'trx_summary_monthly', 'log_activity', 'log_hris_auth',
        'log_system_event'
    ]
    LOOP
        company_column := CASE WHEN relation_name = 'dat_company' THEN 'id' ELSE 'company_id' END;
        scope_condition := format(
            '%I = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid',
            company_column
        );

        area_column := CASE
            WHEN relation_name = 'dat_area' THEN 'id'
            WHEN relation_name IN ('trx_summary_daily', 'trx_summary_monthly', 'log_activity', 'log_system_event')
                THEN 'area_id'
        END;
        IF area_column IS NOT NULL THEN
            scope_condition := scope_condition || format(
                ' AND (NULLIF(current_setting(''omnisight.area_id'', true), '''')::uuid IS NULL'
                ' OR %I = NULLIF(current_setting(''omnisight.area_id'', true), '''')::uuid)',
                area_column
            );
        END IF;

        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY', relation_name);
        EXECUTE format('ALTER TABLE public.%I FORCE ROW LEVEL SECURITY', relation_name);
        EXECUTE format(
            'CREATE POLICY tenant_scope ON public.%I USING (%s) WITH CHECK (%s)',
            relation_name, scope_condition, scope_condition
        );
    END LOOP;
END
$policies$;

ALTER TABLE public.dat_user
    ADD COLUMN mfa_secret_encrypted bytea,
    ADD COLUMN mfa_last_step bigint NOT NULL DEFAULT -1;

CREATE TABLE public.trx_auth_session (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    user_id uuid NOT NULL,
    refresh_id uuid,
    mfa_attempts smallint NOT NULL DEFAULT 0 CHECK (mfa_attempts BETWEEN 0 AND 5),
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (user_id, company_id)
        REFERENCES public.trx_user_company_access (user_id, company_id) ON DELETE CASCADE
);
CREATE INDEX trx_auth_session_company_user_idx ON public.trx_auth_session (company_id, user_id);
CREATE INDEX trx_auth_session_expiry_idx ON public.trx_auth_session (expires_at);
ALTER TABLE public.trx_auth_session ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.trx_auth_session FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_auth_session
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

CREATE TABLE public.trx_telemetry_nonce (
    agent_id text NOT NULL,
    nonce text NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (agent_id, nonce)
);

CREATE INDEX trx_telemetry_nonce_expiry_idx
    ON public.trx_telemetry_nonce (agent_id, expires_at);

CREATE TABLE public.trx_telemetry_latest (
    agent_id text PRIMARY KEY,
    received_at timestamptz NOT NULL,
    payload jsonb NOT NULL
);

ALTER TABLE public.trx_role_permission ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.trx_role_permission FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_role_permission
    USING (EXISTS (SELECT FROM public.dat_role r WHERE r.id = role_id))
    WITH CHECK (EXISTS (SELECT FROM public.dat_role r WHERE r.id = role_id));

COMMIT;
