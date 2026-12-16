-- Skema awal OmniSight untuk database PostgreSQL 19 yang baru.
-- Jalankan dalam satu transaksi. Bootstrap menetapkan kata sandi role runtime dari secret.
-- Data awal hanya memuat katalog sistem dan identitas root nonaktif.

REVOKE CREATE ON SCHEMA public FROM PUBLIC;

-- 01. Tabel inti, relasi tenant, sesi, dan penyimpanan telemetri

CREATE TABLE public.dat_company (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    code text NOT NULL UNIQUE,
    name text NOT NULL,
    hris_url text,
    created_at timestamptz NOT NULL DEFAULT now(),
    company_id uuid GENERATED ALWAYS AS (id) STORED NOT NULL UNIQUE,
    company_code varchar GENERATED ALWAYS AS (code) STORED NOT NULL UNIQUE,
    company_name varchar GENERATED ALWAYS AS (name) STORED NOT NULL,
    hris_link varchar GENERATED ALWAYS AS (hris_url) STORED,
    is_active boolean NOT NULL DEFAULT true,
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE public.dat_area (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL,
    code text NOT NULL,
    name text NOT NULL,
    area_id uuid GENERATED ALWAYS AS (id) STORED NOT NULL UNIQUE,
    area_code varchar GENERATED ALWAYS AS (code) STORED NOT NULL,
    area_name varchar GENERATED ALWAYS AS (name) STORED NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    is_active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT dat_area_company_code_key UNIQUE (company_id, code),
    CONSTRAINT dat_area_company_id_key UNIQUE (company_id, id),
    CONSTRAINT dat_area_company_id_fkey FOREIGN KEY (company_id)
        REFERENCES public.dat_company (company_id)
);

-- Kode area unik di perusahaan pemiliknya, termasuk pada proyeksi baca Settings.
CREATE UNIQUE INDEX dat_area_company_area_code_idx ON public.dat_area (company_id, area_code);

CREATE TABLE public.dat_user (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    username text NOT NULL UNIQUE,
    display_name text NOT NULL,
    local_password_hash text,
    created_at timestamptz NOT NULL DEFAULT now(),
    mfa_secret_encrypted bytea,
    mfa_last_step bigint NOT NULL DEFAULT -1,
    user_id uuid GENERATED ALWAYS AS (id) STORED UNIQUE,
    email text,
    is_hris_user boolean NOT NULL DEFAULT false,
    mfa_enabled boolean GENERATED ALWAYS AS (mfa_secret_encrypted IS NOT NULL) STORED,
    primary_company_id uuid REFERENCES public.dat_company (id),
    primary_area_id uuid,
    status text NOT NULL DEFAULT 'ACTIVE',
    is_platform_root boolean NOT NULL DEFAULT false,
    CONSTRAINT dat_user_root_name_check CHECK (
        is_platform_root = (lower(username) = 'root')
    ),
    CONSTRAINT dat_user_root_credentials_check CHECK (
        NOT is_platform_root OR (
            username = 'root' AND NOT is_hris_user AND primary_company_id IS NULL
            AND (status <> 'ACTIVE' OR (local_password_hash IS NOT NULL AND mfa_secret_encrypted IS NOT NULL))
        )
    ),
    CONSTRAINT dat_user_argon2id_hash_check CHECK (
        local_password_hash ~ '^[$]argon2id[$]v=19[$]m=[1-9][0-9]*,t=[1-9][0-9]*,p=[1-9][0-9]*[$][A-Za-z0-9+/]{11,}[$][A-Za-z0-9+/]{22,}$'
    ),
    CONSTRAINT dat_user_id_v4_check CHECK (
        substr(id::text, 15, 1) = '4' AND substr(id::text, 20, 1) IN ('8', '9', 'a', 'b')
    ),
    CONSTRAINT dat_user_status_check CHECK (status IN ('ACTIVE', 'INACTIVE', 'SUSPENDED')),
    CONSTRAINT dat_user_hris_placement_check CHECK (NOT is_hris_user OR primary_company_id IS NOT NULL),
    CONSTRAINT dat_user_primary_area_fkey FOREIGN KEY (primary_company_id, primary_area_id)
        REFERENCES public.dat_area (company_id, id) MATCH FULL
);

CREATE INDEX dat_user_primary_placement_idx ON public.dat_user (primary_company_id, primary_area_id)
    WHERE primary_company_id IS NOT NULL;

-- Akses akun platform akan memakai jalur autentikasi tersendiri.
ALTER TABLE public.dat_user ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_account ON public.dat_user
    USING (NOT is_platform_root)
    WITH CHECK (NOT is_platform_root);

CREATE TABLE public.dat_module (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    code text NOT NULL UNIQUE,
    name text NOT NULL,
    module_id uuid GENERATED ALWAYS AS (id) STORED UNIQUE,
    module_code text GENERATED ALWAYS AS (code) STORED,
    module_name text GENERATED ALWAYS AS (name) STORED,
    icon text,
    sort_order integer NOT NULL DEFAULT 0
);

CREATE TABLE public.dat_sub_module (
    sub_module_id uuid CONSTRAINT dat_submodule_pkey PRIMARY KEY DEFAULT gen_random_uuid(),
    module_id uuid NOT NULL CONSTRAINT dat_submodule_module_id_fkey REFERENCES public.dat_module (id),
    sub_code text NOT NULL,
    sub_name text NOT NULL,
    route_path text CHECK (route_path ~ '^(/[A-Za-z0-9_-]+)*/?$' AND route_path <> ''),
    CONSTRAINT dat_submodule_module_id_code_key UNIQUE (module_id, sub_code),
    CONSTRAINT dat_sub_module_sub_code_key UNIQUE (sub_code)
);

CREATE TABLE public.dat_role (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid REFERENCES public.dat_company (id),
    code text NOT NULL,
    name text NOT NULL,
    role_id uuid GENERATED ALWAYS AS (id) STORED UNIQUE,
    role_code varchar GENERATED ALWAYS AS (code) STORED,
    role_name text GENERATED ALWAYS AS (name) STORED,
    description text,
    UNIQUE (company_id, code),
    UNIQUE (company_id, id)
);

CREATE UNIQUE INDEX dat_role_global_code_key ON public.dat_role (code) WHERE company_id IS NULL;

CREATE TABLE public.dat_permission (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    submodule_id uuid NOT NULL REFERENCES public.dat_sub_module (sub_module_id),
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

CREATE INDEX trx_user_company_access_company_idx
    ON public.trx_user_company_access (company_id, user_id);

CREATE TABLE public.trx_user_hris_recovery (
    user_id uuid NOT NULL,
    company_id uuid NOT NULL,
    password_hash text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, company_id),
    FOREIGN KEY (user_id, company_id)
        REFERENCES public.trx_user_company_access (user_id, company_id) ON DELETE CASCADE,
    CONSTRAINT trx_user_hris_recovery_argon2id_check CHECK (
        password_hash ~ '^[$]argon2id[$]v=19[$]m=[1-9][0-9]*,t=[1-9][0-9]*,p=[1-9][0-9]*[$][A-Za-z0-9+/]{11,}[$][A-Za-z0-9+/]{22,}$'
    )
);

ALTER TABLE public.trx_user_hris_recovery ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_user_hris_recovery
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

CREATE TABLE public.trx_user_company_role (
    user_id uuid NOT NULL,
    company_id uuid NOT NULL CONSTRAINT trx_user_role_company_id_fkey REFERENCES public.dat_company (id),
    role_id uuid NOT NULL,
    granted_at timestamptz NOT NULL DEFAULT now(),
    is_active boolean NOT NULL DEFAULT true,
    CONSTRAINT trx_user_role_user_company_role_key UNIQUE (user_id, company_id, role_id),
    CONSTRAINT trx_user_role_user_id_company_id_fkey FOREIGN KEY (user_id, company_id)
        REFERENCES public.trx_user_company_access (user_id, company_id) ON DELETE CASCADE,
    CONSTRAINT trx_user_company_role_role_fkey FOREIGN KEY (role_id) REFERENCES public.dat_role (id)
);

CREATE INDEX trx_user_role_company_role_idx
    ON public.trx_user_company_role (company_id, role_id);
CREATE INDEX trx_user_company_role_active_idx
    ON public.trx_user_company_role (user_id, company_id) INCLUDE (role_id) WHERE is_active;
CREATE INDEX trx_user_company_role_role_idx ON public.trx_user_company_role (role_id);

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

CREATE INDEX trx_summary_daily_area_idx
    ON public.trx_summary_daily (company_id, area_id, summary_date);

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

CREATE INDEX trx_summary_monthly_area_idx
    ON public.trx_summary_monthly (company_id, area_id, summary_month);

CREATE TABLE public.log_activity (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid,
    user_id uuid REFERENCES public.dat_user (id),
    action text NOT NULL,
    outcome text NOT NULL,
    correlation_id uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    payload jsonb,
    FOREIGN KEY (company_id, area_id) REFERENCES public.dat_area (company_id, id)
);

CREATE INDEX log_activity_company_time_idx ON public.log_activity (company_id, created_at DESC);
CREATE INDEX log_activity_area_idx ON public.log_activity (company_id, area_id, created_at DESC);

CREATE TABLE public.log_hris_auth (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    user_id uuid REFERENCES public.dat_user (id),
    auth_method text NOT NULL CHECK (auth_method IN ('hris', 'recovery')),
    outcome text NOT NULL,
    correlation_id uuid,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX log_hris_auth_company_time_idx ON public.log_hris_auth (company_id, created_at DESC);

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
        'dat_company', 'dat_area', 'dat_role', 'trx_user_company_access', 'trx_user_company_role',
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

        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', relation_name);
        EXECUTE format(
            'CREATE POLICY tenant_scope ON public.%I USING (%s) WITH CHECK (%s)',
            relation_name, scope_condition, scope_condition
        );
    END LOOP;
END
$policies$;

CREATE TABLE public.trx_auth_session (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    user_id uuid NOT NULL,
    refresh_id uuid,
    mfa_attempts smallint NOT NULL DEFAULT 0 CHECK (mfa_attempts BETWEEN 0 AND 5),
    pending_hris_hash text,
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (user_id, company_id)
        REFERENCES public.trx_user_company_access (user_id, company_id) ON DELETE CASCADE
);
CREATE INDEX trx_auth_session_company_user_idx ON public.trx_auth_session (company_id, user_id);
CREATE INDEX trx_auth_session_expiry_idx ON public.trx_auth_session (expires_at);
ALTER TABLE public.trx_auth_session ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_auth_session
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

-- Sesi platform tidak memakai konteks tenant atau matriks izin menu.
CREATE TABLE public.trx_platform_auth_session (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES public.dat_user (id) ON DELETE CASCADE,
    refresh_id uuid NOT NULL,
    mfa_verified_at timestamptz NOT NULL,
    expires_at timestamptz NOT NULL,
    CHECK (expires_at > mfa_verified_at)
);

ALTER TABLE public.trx_platform_auth_session ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE INDEX trx_platform_auth_session_expiry_idx ON public.trx_platform_auth_session (expires_at);

CREATE FUNCTION public.auth_validate_session_account() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM FROM public.dat_user
    WHERE id = NEW.user_id AND status = 'ACTIVE'
      AND is_platform_root = (TG_TABLE_NAME = 'trx_platform_auth_session')
    FOR SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'Akun tidak aktif atau jenis sesi tidak sesuai' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END;
$$;
REVOKE ALL ON FUNCTION public.auth_validate_session_account() FROM PUBLIC;

CREATE TRIGGER auth_validate_tenant_session BEFORE INSERT OR UPDATE OF user_id
    ON public.trx_auth_session FOR EACH ROW EXECUTE FUNCTION public.auth_validate_session_account();
CREATE TRIGGER auth_validate_platform_session BEFORE INSERT OR UPDATE OF user_id
    ON public.trx_platform_auth_session FOR EACH ROW EXECUTE FUNCTION public.auth_validate_session_account();

CREATE FUNCTION public.auth_revoke_changed_user_sessions() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    DELETE FROM public.trx_auth_session WHERE user_id = NEW.id;
    DELETE FROM public.trx_platform_auth_session WHERE user_id = NEW.id;
    RETURN NEW;
END;
$$;
REVOKE ALL ON FUNCTION public.auth_revoke_changed_user_sessions() FROM PUBLIC;

CREATE TRIGGER auth_revoke_changed_user_sessions
    AFTER UPDATE OF status, username, local_password_hash, mfa_secret_encrypted, is_hris_user
    ON public.dat_user FOR EACH ROW
    WHEN (ROW(OLD.status, OLD.username, OLD.local_password_hash, OLD.mfa_secret_encrypted, OLD.is_hris_user)
          IS DISTINCT FROM
          ROW(NEW.status, NEW.username, NEW.local_password_hash, NEW.mfa_secret_encrypted, NEW.is_hris_user))
    EXECUTE FUNCTION public.auth_revoke_changed_user_sessions();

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

-- 02. RBAC, profil pengguna, dan relasi izin

CREATE VIEW public.dat_submodule WITH (security_invoker = true) AS
    SELECT sub_module_id AS id, module_id, sub_code AS code, sub_name AS name
    FROM public.dat_sub_module;

CREATE POLICY global_role_read ON public.dat_role FOR SELECT USING (
    company_id IS NULL AND NULLIF(current_setting('omnisight.company_id', true), '') IS NOT NULL
);

-- Cakupan role tidak dapat dipindahkan sesudah dibuat, termasuk saat ada transaksi konkuren.
CREATE FUNCTION public.rbac_keep_role_scope() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.company_id IS DISTINCT FROM OLD.company_id THEN
        RAISE EXCEPTION 'Cakupan role tidak dapat dipindahkan' USING ERRCODE = '23514';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER rbac_keep_role_scope BEFORE UPDATE OF company_id ON public.dat_role
    FOR EACH ROW EXECUTE FUNCTION public.rbac_keep_role_scope();

CREATE FUNCTION public.rbac_check_assignment_scope() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    role_company_id uuid;
BEGIN
    SELECT company_id INTO role_company_id FROM public.dat_role WHERE id = NEW.role_id;
    IF NOT FOUND OR (role_company_id IS NOT NULL AND role_company_id <> NEW.company_id) THEN
        RAISE EXCEPTION 'Role berada di luar cakupan perusahaan yang dipilih' USING ERRCODE = '23503';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER rbac_check_assignment_scope BEFORE INSERT OR UPDATE OF company_id, role_id
    ON public.trx_user_company_role FOR EACH ROW EXECUTE FUNCTION public.rbac_check_assignment_scope();

CREATE VIEW public.trx_user_role WITH (security_invoker = true) AS
    SELECT user_id, company_id, role_id, granted_at
    FROM public.trx_user_company_role
    WHERE is_active;

CREATE TABLE public.trx_user_area_access (
    user_id uuid NOT NULL,
    company_id uuid NOT NULL,
    area_id uuid NOT NULL,
    PRIMARY KEY (user_id, company_id, area_id),
    FOREIGN KEY (user_id, company_id)
        REFERENCES public.trx_user_company_access (user_id, company_id) ON DELETE CASCADE,
    FOREIGN KEY (company_id, area_id) REFERENCES public.dat_area (company_id, id) ON DELETE CASCADE
);

CREATE INDEX trx_user_area_access_area_idx ON public.trx_user_area_access (company_id, area_id);
ALTER TABLE public.trx_user_area_access ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_user_area_access USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND (NULLIF(current_setting('omnisight.area_id', true), '')::uuid IS NULL
         OR area_id = NULLIF(current_setting('omnisight.area_id', true), '')::uuid)
);

CREATE TABLE public.trx_role_permission (
    role_id uuid NOT NULL REFERENCES public.dat_role (id) ON DELETE CASCADE,
    sub_module_id uuid NOT NULL REFERENCES public.dat_sub_module (sub_module_id) ON DELETE CASCADE,
    can_view boolean NOT NULL DEFAULT false,
    can_create boolean NOT NULL DEFAULT false,
    can_update boolean NOT NULL DEFAULT false,
    can_delete boolean NOT NULL DEFAULT false,
    can_export boolean NOT NULL DEFAULT false,
    CONSTRAINT trx_role_permission_matrix_pkey PRIMARY KEY (role_id, sub_module_id)
);

CREATE INDEX trx_role_permission_sub_module_idx ON public.trx_role_permission (sub_module_id);

ALTER TABLE public.trx_role_permission ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_role_permission USING (
    EXISTS (SELECT FROM public.dat_role r WHERE r.id = trx_role_permission.role_id
            AND r.company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
);
CREATE POLICY global_role_read ON public.trx_role_permission FOR SELECT USING (
    NULLIF(current_setting('omnisight.company_id', true), '') IS NOT NULL
    AND EXISTS (SELECT FROM public.dat_role r WHERE r.id = trx_role_permission.role_id AND r.company_id IS NULL)
);

-- Metadata dan kredensial akun global hanya boleh berubah dari perusahaan tunggalnya.
CREATE FUNCTION public.rbac_update_user_profile(target uuid, patch jsonb)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    company uuid := NULLIF(current_setting('omnisight.company_id', true), '')::uuid;
BEGIN
    PERFORM u.id FROM public.dat_user u
    WHERE u.id = target AND NOT u.is_platform_root
      AND (u.primary_company_id IS NULL OR u.primary_company_id = company)
      AND EXISTS (SELECT FROM public.trx_user_company_access a WHERE a.user_id = u.id AND a.company_id = company)
    FOR UPDATE OF u;
    IF NOT FOUND OR EXISTS (SELECT FROM public.trx_user_company_access a
                            WHERE a.user_id = target AND a.company_id <> company) THEN
        RAISE EXCEPTION 'Perubahan identitas lintas perusahaan ditolak' USING ERRCODE = '42501';
    END IF;
    IF patch ? 'primary_company_id' AND (patch->>'primary_company_id')::uuid <> company THEN
        RAISE EXCEPTION 'Penempatan berada di luar konteks perusahaan' USING ERRCODE = '42501';
    END IF;

    UPDATE public.dat_user u SET
        username = COALESCE(patch->>'username', u.username),
        display_name = COALESCE(patch->>'full_name', u.display_name),
        email = CASE WHEN patch ? 'email' THEN patch->>'email' ELSE u.email END,
        local_password_hash = COALESCE(patch->>'local_password_hash', u.local_password_hash),
        is_hris_user = COALESCE((patch->>'is_hris_user')::boolean, u.is_hris_user),
        primary_company_id = CASE WHEN patch ? 'primary_company_id' THEN (patch->>'primary_company_id')::uuid ELSE u.primary_company_id END,
        primary_area_id = CASE WHEN patch ? 'primary_area_id' THEN (patch->>'primary_area_id')::uuid ELSE u.primary_area_id END,
        status = COALESCE(patch->>'status', u.status)
    WHERE u.id = target;
END;
$$;
REVOKE ALL ON FUNCTION public.rbac_update_user_profile(uuid, jsonb) FROM PUBLIC;

CREATE FUNCTION public.rbac_grant_runtime()
RETURNS void LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        RETURN;
    END IF;
    GRANT SELECT (display_name, email, is_hris_user, mfa_enabled, primary_company_id, primary_area_id, created_at),
        INSERT (username, display_name, email, local_password_hash, is_hris_user, primary_company_id, primary_area_id, status)
        ON public.dat_user TO omnisight_user;
    GRANT INSERT (user_id, company_id), DELETE ON public.trx_user_company_access TO omnisight_user;
    GRANT SELECT (id, company_id, name) ON public.dat_area TO omnisight_user;
    GRANT SELECT (name), INSERT (company_id, code, name, description),
        UPDATE (code, name, description), DELETE ON public.dat_role TO omnisight_user;
    GRANT INSERT (user_id, company_id, role_id), UPDATE (is_active)
        ON public.trx_user_company_role TO omnisight_user;
    GRANT INSERT, DELETE ON public.trx_role_permission TO omnisight_user;
    GRANT EXECUTE ON FUNCTION public.rbac_update_user_profile(uuid, jsonb) TO omnisight_user;
END;
$$;
REVOKE ALL ON FUNCTION public.rbac_grant_runtime() FROM PUBLIC;

-- 03. Katalog sistem dan akun root

INSERT INTO public.dat_module (code, name) VALUES
    ('SM', 'System Management'),
    ('GW', 'Gateway Service'),
    ('CM', 'Container Management'),
    ('MS', 'Monitoring System'),
    ('NM', 'Network Infrastructure'),
    ('AM', 'Asset & CMDB System'),
    ('TC', 'Ticketing & Service Desk'),
    ('SC', 'Security & SIEM'),
    ('PM', 'Privileged Access')
ON CONFLICT (code) DO NOTHING;

CREATE TEMP TABLE seed_submodule (module_code text, code text, name text) ON COMMIT DROP;
INSERT INTO seed_submodule VALUES
    ('SM', 'SM01', 'User & RBAC Management'),
    ('SM', 'SM02', 'Dynamic Schema'),
    ('GW', 'GW01', 'MCP Routing Engine'),
    ('CM', 'CM01', 'Docker Stacks'),
    ('CM', 'CM02', 'Container Security'),
    ('MS', 'MS01', 'Lightweight Telemetry'),
    ('MS', 'MS02', 'Uptime & Status Page'),
    ('MS', 'MS03', 'Enterprise Metrics'),
    ('NM', 'NM01', 'Reverse Proxy UI'),
    ('NM', 'NM02', 'SNMP Network Engine'),
    ('AM', 'AM01', 'Asset Tracking'),
    ('AM', 'AM02', 'DCIM & IPAM'),
    ('AM', 'AM03', 'Hardware Lifecycle'),
    ('TC', 'TC01', 'ITIL Service Desk'),
    ('SC', 'SC01', 'Threat Detection SIEM'),
    ('PM', 'PM01', 'Bastion Host PAM');

INSERT INTO public.dat_sub_module (module_id, sub_code, sub_name)
SELECT m.id, s.code, s.name
FROM seed_submodule s JOIN public.dat_module m ON m.code = s.module_code
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.dat_permission (submodule_id, code, name)
SELECT s.sub_module_id, seed.code || '.' || action.code, action.label
FROM seed_submodule seed
JOIN public.dat_module m ON m.code = seed.module_code
JOIN public.dat_sub_module s ON s.module_id = m.id AND s.sub_code = seed.code
CROSS JOIN (VALUES
    ('READ', 'Lihat'), ('CREATE', 'Buat'), ('UPDATE', 'Ubah'),
    ('DELETE', 'Hapus'), ('EXPORT', 'Ekspor')
) AS action(code, label)
ON CONFLICT (submodule_id, code) DO NOTHING;

-- Akun platform diprovisi terpisah sebelum dapat digunakan.
INSERT INTO public.dat_user (username, display_name, status, is_platform_root)
VALUES ('root', 'Administrator OmniSight', 'INACTIVE', true);

INSERT INTO public.dat_module AS module (code, name, icon, sort_order) VALUES
    ('SM', 'System Management', 'Users', 10),
    ('GW', 'Gateway Service', 'Waypoints', 20),
    ('AM', 'Asset & CMDB System', 'Database', 30),
    ('SC', 'Security & SIEM', 'Shield', 40),
    ('PM', 'Privileged Access', 'KeyRound', 50),
    ('MS', 'Monitoring System', 'Activity', 60),
    ('TL', 'Telemetry', 'Radio', 70)
ON CONFLICT (code) DO UPDATE SET
    icon = COALESCE(module.icon, EXCLUDED.icon),
    sort_order = CASE WHEN module.sort_order = 0 THEN EXCLUDED.sort_order ELSE module.sort_order END;

INSERT INTO public.dat_sub_module AS submodule (module_id, sub_code, sub_name, route_path)
SELECT module.id, spec.code, spec.name, spec.route
FROM public.dat_module module
CROSS JOIN (VALUES
    ('SM01', 'User Management', '/users'),
    ('SM02', 'Role & Permission', '/roles')
) AS spec(code, name, route)
WHERE module.code = 'SM'
ON CONFLICT (module_id, sub_code) DO UPDATE SET
    sub_name = CASE WHEN submodule.sub_name IN ('User & RBAC Management', 'Dynamic Schema')
                    THEN EXCLUDED.sub_name ELSE submodule.sub_name END,
    route_path = COALESCE(submodule.route_path, EXCLUDED.route_path);

INSERT INTO public.dat_role (code, name, description) VALUES
    ('SUPER_ADMIN', 'Super Administrator', 'Administrasi penuh setelah role ditugaskan ke perusahaan.'),
    ('COMPANY_ADMIN', 'Company Administrator', 'Administrasi pengguna dan peran pada perusahaan penugasan.'),
    ('OPERATOR', 'Operator', 'Hak operasional diberikan melalui matriks perusahaan.'),
    ('AUDITOR', 'Auditor', 'Akses untuk melihat pengguna dan peran pada perusahaan penugasan.')
ON CONFLICT (code) WHERE company_id IS NULL DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
SELECT r.id, s.sub_module_id, true,
       r.code IN ('SUPER_ADMIN', 'COMPANY_ADMIN'),
       r.code IN ('SUPER_ADMIN', 'COMPANY_ADMIN'),
       r.code = 'SUPER_ADMIN', r.code = 'SUPER_ADMIN'
FROM public.dat_role r
CROSS JOIN public.dat_sub_module s
WHERE r.company_id IS NULL
  AND (r.code = 'SUPER_ADMIN' OR (r.code IN ('COMPANY_ADMIN', 'AUDITOR') AND s.sub_code IN ('SM01', 'SM02')))
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

-- 04. Antrean dan fungsi agregasi

CREATE TABLE public.trx_summary_pending (
    company_id uuid NOT NULL REFERENCES public.dat_company (id) ON DELETE CASCADE,
    summary_date date NOT NULL,
    PRIMARY KEY (company_id, summary_date)
);

-- Fungsi ini hanya dipanggil trigger dengan kumpulan baris transisi.
CREATE FUNCTION public.fn_queue_summary_refresh() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        INSERT INTO public.trx_summary_pending (company_id, summary_date)
        SELECT DISTINCT c.id, (n.created_at AT TIME ZONE 'UTC')::date
        FROM new_rows n JOIN public.dat_company c ON c.id = n.company_id
        ORDER BY 1, 2 ON CONFLICT (company_id, summary_date) DO UPDATE
        SET summary_date = EXCLUDED.summary_date;
    ELSIF TG_OP = 'DELETE' THEN
        INSERT INTO public.trx_summary_pending (company_id, summary_date)
        SELECT DISTINCT c.id, (o.created_at AT TIME ZONE 'UTC')::date
        FROM old_rows o JOIN public.dat_company c ON c.id = o.company_id
        ORDER BY 1, 2 ON CONFLICT (company_id, summary_date) DO UPDATE
        SET summary_date = EXCLUDED.summary_date;
    ELSE
        INSERT INTO public.trx_summary_pending (company_id, summary_date)
        SELECT c.id, changed.summary_date
        FROM (
            SELECT company_id, (created_at AT TIME ZONE 'UTC')::date AS summary_date FROM old_rows
            UNION
            SELECT company_id, (created_at AT TIME ZONE 'UTC')::date FROM new_rows
        ) changed JOIN public.dat_company c ON c.id = changed.company_id
        ORDER BY 1, 2 ON CONFLICT (company_id, summary_date) DO UPDATE
        SET summary_date = EXCLUDED.summary_date;
    END IF;
    RETURN NULL;
END;
$$;
REVOKE ALL ON FUNCTION public.fn_queue_summary_refresh() FROM PUBLIC;

DO $$
DECLARE
    source_name text;
BEGIN
    FOREACH source_name IN ARRAY ARRAY['log_activity', 'log_system_event'] LOOP
        EXECUTE format('CREATE TRIGGER queue_summary_insert AFTER INSERT ON public.%I
            REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT
            EXECUTE FUNCTION public.fn_queue_summary_refresh()', source_name);
        EXECUTE format('CREATE TRIGGER queue_summary_update AFTER UPDATE ON public.%I
            REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT
            EXECUTE FUNCTION public.fn_queue_summary_refresh()', source_name);
        EXECUTE format('CREATE TRIGGER queue_summary_delete AFTER DELETE ON public.%I
            REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT
            EXECUTE FUNCTION public.fn_queue_summary_refresh()', source_name);
    END LOOP;
END
$$;

CREATE FUNCTION public.fn_aggregate_daily_summary(p_company_id uuid, p_date date)
RETURNS void LANGUAGE plpgsql SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    day_start timestamptz;
    day_end timestamptz;
    month_start date;
    month_end date;
BEGIN
    IF p_company_id IS NULL OR p_date IS NULL OR NOT isfinite(p_date) THEN
        RAISE EXCEPTION 'company_id dan tanggal harus valid';
    END IF;

    day_start := p_date::timestamp AT TIME ZONE 'UTC';
    day_end := (p_date + 1)::timestamp AT TIME ZONE 'UTC';
    month_start := date_trunc('month', p_date::timestamp)::date;
    month_end := (month_start + interval '1 month')::date;
    PERFORM pg_advisory_xact_lock(hashtextextended(
        'omnisight.summary:' || p_company_id::text || ':' || month_start::text, 0));

    DELETE FROM public.trx_summary_daily
    WHERE company_id = p_company_id AND summary_date = p_date
      AND metric_code IN ('log.activity.count', 'log.system_event.count');

    INSERT INTO public.trx_summary_daily (company_id, area_id, summary_date, metric_code, metric_value)
    SELECT p_company_id, counts.area_id, p_date, counts.metric_code, counts.amount
    FROM (
        SELECT area_id, 'log.activity.count' AS metric_code, count(*) AS amount
        FROM public.log_activity
        WHERE company_id = p_company_id AND created_at >= day_start AND created_at < day_end
        GROUP BY GROUPING SETS ((area_id), ())
        HAVING count(*) > 0 AND (grouping(area_id) = 1 OR area_id IS NOT NULL)
        UNION ALL
        SELECT area_id, 'log.system_event.count', count(*)
        FROM public.log_system_event
        WHERE company_id = p_company_id AND created_at >= day_start AND created_at < day_end
        GROUP BY GROUPING SETS ((area_id), ())
        HAVING count(*) > 0 AND (grouping(area_id) = 1 OR area_id IS NOT NULL)
    ) counts;

    DELETE FROM public.trx_summary_monthly
    WHERE company_id = p_company_id AND summary_month = month_start
      AND metric_code IN ('log.activity.count', 'log.system_event.count');

    INSERT INTO public.trx_summary_monthly (company_id, area_id, summary_month, metric_code, metric_value)
    SELECT p_company_id, area_id, month_start, metric_code, sum(metric_value)
    FROM public.trx_summary_daily
    WHERE company_id = p_company_id AND summary_date >= month_start AND summary_date < month_end
      AND metric_code IN ('log.activity.count', 'log.system_event.count')
    GROUP BY area_id, metric_code;
END;
$$;
REVOKE ALL ON FUNCTION public.fn_aggregate_daily_summary(uuid, date) FROM PUBLIC;

CREATE FUNCTION public.fn_refresh_pending_summaries(p_limit integer DEFAULT 20)
RETURNS integer LANGUAGE plpgsql SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    pending record;
    refreshed integer := 0;
BEGIN
    IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
        RAISE EXCEPTION 'Batas batch harus antara 1 dan 100';
    END IF;
    IF NOT pg_try_advisory_xact_lock(hashtextextended('omnisight.summary.worker', 0)) THEN
        RETURN 0;
    END IF;

    FOR pending IN
        SELECT company_id, summary_date FROM public.trx_summary_pending
        ORDER BY company_id, summary_date LIMIT p_limit FOR UPDATE SKIP LOCKED
    LOOP
        PERFORM public.fn_aggregate_daily_summary(pending.company_id, pending.summary_date);
        DELETE FROM public.trx_summary_pending
        WHERE company_id = pending.company_id AND summary_date = pending.summary_date;
        refreshed := refreshed + 1;
    END LOOP;
    RETURN refreshed;
END;
$$;
REVOKE ALL ON FUNCTION public.fn_refresh_pending_summaries(integer) FROM PUBLIC;

-- 05. Agen dan ingest telemetri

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

ALTER TABLE public.trx_agent_telemetry ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_agent_telemetry
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

-- 06. CMDB, IPAM, dan cakupan area

CREATE TABLE public.dat_store (
    store_code text PRIMARY KEY CHECK (store_code ~ '^[A-Z0-9][A-Z0-9_-]{0,31}$'),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid NOT NULL,
    store_name text NOT NULL,
    ip_address inet CHECK (masklen(ip_address) = CASE family(ip_address) WHEN 4 THEN 32 ELSE 128 END),
    phone_type text,
    phone_number text,
    phone_imei text CHECK (phone_imei ~ '^[0-9]{15}$'),
    status text NOT NULL DEFAULT 'OFFLINE' CHECK (status IN ('ONLINE', 'OFFLINE', 'MAINTENANCE')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT dat_store_area_fkey FOREIGN KEY (company_id, area_id)
        REFERENCES public.dat_area (company_id, id),
    UNIQUE (company_id, area_id, store_code),
    CONSTRAINT dat_store_company_code_key UNIQUE (company_id, store_code)
);

CREATE INDEX dat_store_company_ip_idx ON public.dat_store (company_id, ip_address)
    WHERE ip_address IS NOT NULL;

CREATE TABLE public.dat_store_pos (
    pos_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    store_code text NOT NULL REFERENCES public.dat_store (store_code) ON UPDATE CASCADE ON DELETE CASCADE,
    pos_type text NOT NULL CHECK (pos_type IN ('SS', 'C1', 'C2')),
    hardware_model text NOT NULL,
    ram_capacity text,
    printer_model text,
    release_year smallint CHECK (release_year BETWEEN 1970 AND 9999),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (store_code, pos_type)
);

CREATE TABLE public.dat_store_account (
    account_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    store_code text NOT NULL REFERENCES public.dat_store (store_code) ON UPDATE CASCADE ON DELETE CASCADE,
    account_type text NOT NULL CHECK (account_type IN ('SHOPEE_FOOD', 'GMAIL', 'GRAB_MERCHANT', 'GOBIZ')),
    username text NOT NULL,
    -- Enkripsi dan kunci berada di lapisan aplikasi. Simpan hanya envelope AEAD.
    password_encrypted bytea CHECK (octet_length(password_encrypted) >= 29),
    phone_number text,
    sid text,
    mid text,
    merchant_uuid uuid,
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (store_code, account_type, username)
);

CREATE TABLE public.dat_store_edc (
    edc_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    store_code text NOT NULL REFERENCES public.dat_store (store_code) ON UPDATE CASCADE ON DELETE CASCADE,
    bank_name text NOT NULL CHECK (bank_name IN ('BCA', 'MDR', 'BRI')),
    edc_model text NOT NULL,
    connection_type text NOT NULL CHECK (connection_type IN ('LAN', 'H2H')),
    connected_to text,
    mid text,
    tid text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (store_code, connected_to) REFERENCES public.dat_store_pos (store_code, pos_type)
        ON UPDATE CASCADE ON DELETE SET NULL (connected_to),
    UNIQUE (store_code, bank_name, tid)
);

CREATE INDEX dat_store_edc_pos_idx ON public.dat_store_edc (store_code, connected_to)
    WHERE connected_to IS NOT NULL;

CREATE TABLE public.dat_store_digisign (
    ds_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    store_code text NOT NULL UNIQUE REFERENCES public.dat_store (store_code) ON UPDATE CASCADE ON DELETE CASCADE,
    pc_model text NOT NULL,
    pc_serial_number text,
    is_rented boolean NOT NULL DEFAULT false,
    tv_count smallint NOT NULL DEFAULT 0,
    tv_units jsonb NOT NULL DEFAULT '[]',
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT dat_store_digisign_tv_units_check CHECK (
        CASE WHEN jsonb_typeof(tv_units) = 'array' THEN
            jsonb_array_length(tv_units) = tv_count AND
            jsonb_path_query_array(tv_units,
                '$[*] ? (@.type() == "object" && @.brand.type() == "string" && @.brand != "" && @.serial_number.type() == "string" && @.serial_number != "")'
            ) = tv_units
        ELSE false END
    )
);

CREATE TABLE public.dat_server (
    server_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    hostname text NOT NULL,
    ip_address inet NOT NULL CHECK (masklen(ip_address) = CASE family(ip_address) WHEN 4 THEN 32 ELSE 128 END),
    os_name text,
    location text,
    status text NOT NULL DEFAULT 'OFFLINE' CHECK (status IN ('ONLINE', 'OFFLINE', 'MAINTENANCE')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id, hostname)
);

CREATE INDEX dat_server_company_ip_idx ON public.dat_server (company_id, ip_address);

CREATE TABLE public.dat_ip_subnet (
    subnet_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid NOT NULL,
    store_code text,
    subnet cidr NOT NULL,
    gateway inet CHECK (
        gateway <<= subnet AND masklen(gateway) = CASE family(gateway) WHEN 4 THEN 32 ELSE 128 END
    ),
    vlan_id integer CHECK (vlan_id BETWEEN 1 AND 4094),
    description text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, area_id) REFERENCES public.dat_area (company_id, id),
    FOREIGN KEY (company_id, area_id, store_code)
        REFERENCES public.dat_store (company_id, area_id, store_code) ON UPDATE CASCADE ON DELETE SET NULL (store_code),
    UNIQUE (company_id, area_id, subnet)
);

CREATE INDEX dat_ip_subnet_store_idx ON public.dat_ip_subnet (company_id, area_id, store_code)
    WHERE store_code IS NOT NULL;

CREATE FUNCTION public.cmdb_touch_updated_at() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.updated_at := statement_timestamp();
    RETURN NEW;
END;
$$;

DO $$
DECLARE
    relation_name text;
BEGIN
    FOREACH relation_name IN ARRAY ARRAY['dat_area', 'dat_store', 'dat_store_pos', 'dat_store_account',
        'dat_store_edc', 'dat_store_digisign', 'dat_server', 'dat_ip_subnet'] LOOP
        EXECUTE format('CREATE TRIGGER cmdb_touch_updated_at BEFORE UPDATE ON public.%I
            FOR EACH ROW EXECUTE FUNCTION public.cmdb_touch_updated_at()', relation_name);
        IF relation_name <> 'dat_area' THEN
            EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', relation_name);
        END IF;
    END LOOP;
END;
$$;

-- Transaksi backend mengikat company_id dan user_id dari sesi sah. area_id dapat mempersempit pilihan UI.
CREATE FUNCTION public.cmdb_area_allowed(target_company uuid, target_area uuid)
RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT (NULLIF(current_setting('omnisight.area_id', true), '')::uuid IS NULL
            OR target_area = NULLIF(current_setting('omnisight.area_id', true), '')::uuid)
       AND EXISTS (
           SELECT FROM public.trx_user_area_access access
           WHERE access.user_id = NULLIF(current_setting('omnisight.user_id', true), '')::uuid
             AND access.company_id = target_company AND access.area_id = target_area
       );
$$;

CREATE POLICY tenant_scope ON public.dat_store USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND public.cmdb_area_allowed(company_id, area_id)
);
CREATE POLICY tenant_scope ON public.dat_ip_subnet USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND public.cmdb_area_allowed(company_id, area_id)
);
CREATE POLICY tenant_scope ON public.dat_server USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND EXISTS (
        SELECT FROM public.trx_user_company_access access
        WHERE access.user_id = NULLIF(current_setting('omnisight.user_id', true), '')::uuid
          AND access.company_id = dat_server.company_id
    )
);

DO $$
DECLARE
    child_table text;
BEGIN
    FOREACH child_table IN ARRAY ARRAY['dat_store_pos', 'dat_store_account', 'dat_store_edc', 'dat_store_digisign'] LOOP
        EXECUTE format('CREATE POLICY tenant_scope ON public.%I USING (
            EXISTS (SELECT FROM public.dat_store store WHERE store.store_code = %I.store_code)
        )', child_table, child_table);
    END LOOP;
END;
$$;

INSERT INTO public.dat_sub_module (module_id, sub_code, sub_name, route_path)
SELECT module.id, feature.code, feature.name, feature.path
FROM public.dat_module module
CROSS JOIN (VALUES
    ('AM04', 'Server', '/cmdb/servers'),
    ('AM05', 'Aset Toko', '/cmdb/stores'),
    ('AM06', 'IPAM', '/cmdb/ipam'),
    ('AM07', 'Digisign', '/cmdb/digisign')
) AS feature(code, name, path)
WHERE module.code = 'AM'
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
SELECT role.id, submodule.sub_module_id, true, true, true, true, true
FROM public.dat_role role CROSS JOIN public.dat_sub_module submodule
WHERE ((role.company_id IS NULL AND role.code = 'SUPER_ADMIN')
       OR (role.company_id IS NOT NULL AND role.code = 'ROLE_SUPER_ADMIN'))
  AND submodule.sub_code IN ('AM04', 'AM05', 'AM06', 'AM07')
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

CREATE FUNCTION public.cmdb_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        RETURN;
    END IF;

    GRANT SELECT (area_id, area_code, area_name) ON public.dat_area TO omnisight_user;
    GRANT SELECT, INSERT, UPDATE, DELETE ON public.dat_store, public.dat_store_pos, public.dat_store_edc,
        public.dat_store_digisign, public.dat_server, public.dat_ip_subnet TO omnisight_user;
    GRANT SELECT (account_id, store_code, account_type, username, phone_number, sid, mid, merchant_uuid, updated_at),
        INSERT, UPDATE, DELETE ON public.dat_store_account TO omnisight_user;
END;
$$;

REVOKE ALL ON FUNCTION public.cmdb_grant_runtime() FROM PUBLIC;

-- 07. Pengaturan perusahaan dan area

CREATE TRIGGER settings_touch_company_updated_at BEFORE UPDATE ON public.dat_company
    FOR EACH ROW EXECUTE FUNCTION public.cmdb_touch_updated_at();

INSERT INTO public.dat_sub_module (module_id, sub_code, sub_name, route_path)
SELECT id, 'SM00', 'Organization Settings', '/settings/companies'
FROM public.dat_module WHERE code = 'SM'
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
SELECT r.id, m.sub_module_id, true, true, true,
       r.code IN ('SUPER_ADMIN', 'ROLE_SUPER_ADMIN'), r.code IN ('SUPER_ADMIN', 'ROLE_SUPER_ADMIN')
FROM public.dat_role r CROSS JOIN public.dat_sub_module m
WHERE m.sub_code = 'SM00'
  AND ((r.company_id IS NULL AND r.code IN ('SUPER_ADMIN', 'COMPANY_ADMIN'))
    OR (r.company_id IS NOT NULL AND r.code IN ('ROLE_SUPER_ADMIN', 'ROLE_COMPANY_ADMIN')))
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

CREATE VIEW public.settings_company_record AS
SELECT company_id, company_code, company_name, hris_link, is_active, created_at, updated_at
FROM public.dat_company;

-- Fungsi lintas perusahaan memvalidasi sesi, peran aktif, dan aksi SM00 dari database.
CREATE FUNCTION public.settings_company_access(actor uuid, session_id uuid, action_code text)
RETURNS boolean LANGUAGE plpgsql STABLE SET search_path = pg_catalog AS $$
DECLARE
    scope_id uuid := NULLIF(current_setting('omnisight.company_id', true), '')::uuid;
    platform boolean;
BEGIN
    SELECT bool_or(r.company_id IS NULL AND r.code = 'SUPER_ADMIN') INTO platform
    FROM public.trx_auth_session s
    JOIN public.dat_company c ON c.id = s.company_id AND c.is_active
    JOIN public.dat_user u ON u.id = s.user_id AND u.status = 'ACTIVE'
    JOIN public.trx_user_company_role a ON (a.company_id, a.user_id) = (s.company_id, s.user_id) AND a.is_active
    JOIN public.dat_role r ON r.id = a.role_id
    JOIN public.trx_role_permission p ON p.role_id = r.id
    JOIN public.dat_sub_module m ON m.sub_module_id = p.sub_module_id AND m.sub_code = 'SM00'
    WHERE s.company_id = scope_id AND s.user_id = actor AND s.id = session_id
      AND s.refresh_id IS NOT NULL AND s.expires_at > now()
      AND CASE action_code WHEN 'view' THEN p.can_view WHEN 'create' THEN p.can_create
          WHEN 'update' THEN p.can_update WHEN 'delete' THEN p.can_delete ELSE false END;
    IF platform IS NULL OR (action_code <> 'view' AND NOT platform) THEN
        RAISE EXCEPTION 'Akses Settings perusahaan ditolak' USING ERRCODE = '42501';
    END IF;
    RETURN platform;
END;
$$;

CREATE FUNCTION public.settings_list_companies(actor uuid, session_id uuid)
RETURNS SETOF public.settings_company_record
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    platform boolean := public.settings_company_access(actor, session_id, 'view');
BEGIN
    RETURN QUERY SELECT c.* FROM public.settings_company_record c
    WHERE c.is_active AND (platform OR c.company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    ORDER BY c.company_code, c.company_id;
END;
$$;

CREATE FUNCTION public.settings_write_company(actor uuid, session_id uuid, target uuid, patch jsonb)
RETURNS SETOF public.settings_company_record
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    target_id uuid;
    was_active boolean;
BEGIN
    PERFORM public.settings_company_access(actor, session_id, CASE WHEN target IS NULL THEN 'create' ELSE 'update' END);
    IF target IS NULL THEN
        INSERT INTO public.dat_company (code, name, hris_url, is_active)
        VALUES (patch->>'company_code', patch->>'company_name', patch->>'hris_link', COALESCE((patch->>'is_active')::boolean, true))
        RETURNING id INTO target_id;

        INSERT INTO public.trx_user_company_access (user_id, company_id) VALUES (actor, target_id);
        INSERT INTO public.trx_user_company_role (user_id, company_id, role_id)
        VALUES (actor, target_id, (SELECT id FROM public.dat_role WHERE company_id IS NULL AND code = 'SUPER_ADMIN'));
    ELSE
        SELECT is_active INTO was_active FROM public.dat_company WHERE id = target FOR UPDATE;
        IF NOT FOUND THEN
            RETURN;
        END IF;
        UPDATE public.dat_company SET
            code = COALESCE(patch->>'company_code', code),
            name = COALESCE(patch->>'company_name', name),
            hris_url = CASE WHEN patch ? 'hris_link' THEN patch->>'hris_link' ELSE hris_url END,
            is_active = COALESCE((patch->>'is_active')::boolean, is_active)
        WHERE id = target RETURNING id INTO target_id;

        IF was_active AND (patch->>'is_active')::boolean IS FALSE THEN
            DELETE FROM public.trx_auth_session WHERE company_id = target;
        END IF;
    END IF;
    RETURN QUERY SELECT c.* FROM public.settings_company_record c WHERE c.company_id = target_id;
END;
$$;

CREATE FUNCTION public.settings_delete_company(actor uuid, session_id uuid, target uuid)
RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM public.settings_company_access(actor, session_id, 'delete');
    DELETE FROM public.dat_company WHERE id = target;
    RETURN FOUND;
END;
$$;

CREATE FUNCTION public.settings_check_area_deactivation()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    IF OLD.is_active AND NOT NEW.is_active AND EXISTS (
        SELECT FROM public.dat_store s WHERE (s.company_id, s.area_id) = (OLD.company_id, OLD.id)
          AND s.status IN ('ONLINE', 'MAINTENANCE')
    ) THEN
        RAISE EXCEPTION 'Area masih memiliki toko operasional' USING ERRCODE = '23514',
            CONSTRAINT = 'settings_area_operational_store';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER settings_check_area_deactivation BEFORE UPDATE OF is_active ON public.dat_area
    FOR EACH ROW EXECUTE FUNCTION public.settings_check_area_deactivation();

CREATE FUNCTION public.settings_verify_session_company()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM FROM public.dat_company WHERE id = NEW.company_id AND is_active FOR SHARE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'Perusahaan sesi tidak aktif' USING ERRCODE = '42501';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER settings_company_session_guard BEFORE INSERT ON public.trx_auth_session
    FOR EACH ROW EXECUTE FUNCTION public.settings_verify_session_company();

REVOKE ALL ON FUNCTION public.settings_company_access(uuid, uuid, text),
    public.settings_list_companies(uuid, uuid), public.settings_write_company(uuid, uuid, uuid, jsonb),
    public.settings_delete_company(uuid, uuid, uuid), public.settings_check_area_deactivation(),
    public.settings_verify_session_company()
FROM PUBLIC;

CREATE FUNCTION public.settings_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        RETURN;
    END IF;
    GRANT SELECT (company_id, company_code, company_name, hris_link, is_active, created_at, updated_at)
        ON public.dat_company TO omnisight_user;
    GRANT SELECT (area_id, company_id, area_code, area_name, is_active, created_at, updated_at),
        INSERT (company_id, code, name, is_active), UPDATE (code, name, is_active), DELETE
        ON public.dat_area TO omnisight_user;
    GRANT EXECUTE ON FUNCTION public.settings_list_companies(uuid, uuid),
        public.settings_write_company(uuid, uuid, uuid, jsonb),
        public.settings_delete_company(uuid, uuid, uuid) TO omnisight_user;
END;
$$;
REVOKE ALL ON FUNCTION public.settings_grant_runtime() FROM PUBLIC;

CREATE FUNCTION public.settings_list_companies(actor uuid, session_id uuid, include_inactive boolean)
RETURNS SETOF public.settings_company_record
LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    platform boolean := public.settings_company_access(actor, session_id, 'view');
BEGIN
    RETURN QUERY SELECT c.* FROM public.settings_company_record c
    WHERE (c.is_active OR (platform AND include_inactive))
      AND (platform OR c.company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    ORDER BY c.company_code, c.company_id;
END;
$$;

REVOKE ALL ON FUNCTION public.settings_list_companies(uuid, uuid, boolean) FROM PUBLIC;

-- 08. Registri konektor MCP dan log pemanggilan

CREATE TABLE public.dat_mcp_tools (
    tool_id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    tool_name text NOT NULL CHECK (tool_name = 'health_check'),
    endpoint_url text NOT NULL CHECK (length(endpoint_url) BETWEEN 1 AND 2048),
    auth_type text NOT NULL CHECK (auth_type IN ('none', 'bearer', 'api_key')),
    api_key_encrypted bytea CHECK (octet_length(api_key_encrypted) BETWEEN 29 AND 1052),
    is_active boolean NOT NULL DEFAULT true,
    rate_limit_per_min integer NOT NULL CHECK (rate_limit_per_min BETWEEN 1 AND 60),
    consecutive_failures integer NOT NULL DEFAULT 0 CHECK (consecutive_failures BETWEEN 0 AND 3),
    circuit_open_until timestamptz,
    lease_id uuid,
    lease_until timestamptz,
    UNIQUE (company_id, tool_id),
    UNIQUE (company_id, endpoint_url, tool_name),
    CHECK ((auth_type = 'none') = (api_key_encrypted IS NULL)),
    CHECK ((lease_id IS NULL) = (lease_until IS NULL))
);

CREATE TABLE public.log_mcp_invocations (
    log_id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    tool_id uuid NOT NULL,
    user_id uuid NOT NULL REFERENCES public.dat_user (id),
    request_payload jsonb NOT NULL DEFAULT '{"name":"health_check"}',
    response_status integer CHECK (response_status BETWEEN 100 AND 599),
    duration_ms integer CHECK (duration_ms >= 0),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY (company_id, tool_id) REFERENCES public.dat_mcp_tools (company_id, tool_id),
    CHECK (request_payload = '{"name":"health_check"}'::jsonb),
    CHECK ((response_status IS NULL) = (duration_ms IS NULL))
);

CREATE INDEX mcp_invocation_logs_quota_idx
    ON public.log_mcp_invocations (company_id, tool_id, created_at DESC);
CREATE INDEX mcp_invocation_logs_recent_idx
    ON public.log_mcp_invocations (company_id, created_at DESC, log_id DESC);

ALTER TABLE public.dat_mcp_tools ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
ALTER TABLE public.log_mcp_invocations ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;

CREATE POLICY mcp_tools_company ON public.dat_mcp_tools
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);
CREATE POLICY mcp_logs_company ON public.log_mcp_invocations
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update)
SELECT r.id, s.sub_module_id, true, true, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE r.code = CASE WHEN r.company_id IS NULL THEN 'SUPER_ADMIN' ELSE 'ROLE_SUPER_ADMIN' END
  AND s.sub_code = 'GW01'
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

-- 09. Pengelolaan reverse proxy

CREATE TABLE public.dat_nginx_hosts (
    host_id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    domain_name text NOT NULL UNIQUE,
    upstream_url text NOT NULL,
    ssl_enabled boolean NOT NULL DEFAULT false,
    ssl_cert_path text,
    ssl_key_path text,
    is_active boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, host_id),
    CHECK (domain_name = lower(domain_name)),
    CHECK ((ssl_cert_path IS NULL) = (ssl_key_path IS NULL)),
    CHECK (NOT ssl_enabled OR ssl_cert_path IS NOT NULL)
);

CREATE TABLE public.dat_nginx_upstreams (
    company_id uuid NOT NULL,
    host_id uuid NOT NULL,
    position smallint NOT NULL CHECK (position BETWEEN 1 AND 16),
    upstream_url text NOT NULL,
    PRIMARY KEY (company_id, host_id, position),
    UNIQUE (company_id, host_id, upstream_url),
    FOREIGN KEY (company_id, host_id)
        REFERENCES public.dat_nginx_hosts (company_id, host_id) ON DELETE CASCADE
);

ALTER TABLE public.dat_nginx_hosts ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
ALTER TABLE public.dat_nginx_upstreams ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;

CREATE POLICY nginx_hosts_company ON public.dat_nginx_hosts
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);
CREATE POLICY nginx_upstreams_company ON public.dat_nginx_upstreams
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

CREATE FUNCTION public.nginx_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT, INSERT, DELETE ON public.dat_nginx_hosts, public.dat_nginx_upstreams TO omnisight_user;
        GRANT UPDATE (upstream_url, ssl_enabled, ssl_cert_path, ssl_key_path, is_active)
            ON public.dat_nginx_hosts TO omnisight_user;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.nginx_grant_runtime() FROM PUBLIC;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete)
SELECT r.id, s.sub_module_id, true, true, true, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE r.code = CASE WHEN r.company_id IS NULL THEN 'SUPER_ADMIN' ELSE 'ROLE_SUPER_ADMIN' END
  AND s.sub_code = 'NM01'
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

-- 10. Monitoring dan retensi metrik

CREATE TABLE public.dat_monitors (
    monitor_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    type text NOT NULL CHECK (type IN ('http', 'https', 'tcp', 'icmp', 'dns')),
    target_url text NOT NULL CHECK (char_length(target_url) BETWEEN 1 AND 2048),
    interval_sec integer NOT NULL CHECK (interval_sec BETWEEN 1 AND 86400),
    timeout_sec integer NOT NULL CHECK (timeout_sec BETWEEN 1 AND 30 AND timeout_sec <= interval_sec),
    is_active boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, monitor_id)
);

CREATE INDEX dat_monitors_active_company_idx
    ON public.dat_monitors (company_id, monitor_id) WHERE is_active;

CREATE TABLE public.log_monitor_checks (
    check_id uuid NOT NULL,
    company_id uuid NOT NULL,
    monitor_id uuid NOT NULL,
    status_code integer CHECK (status_code BETWEEN 100 AND 599),
    response_time_ms integer NOT NULL CHECK (response_time_ms >= 0),
    is_up boolean NOT NULL,
    checked_at timestamptz NOT NULL,
    PRIMARY KEY (company_id, check_id),
    FOREIGN KEY (company_id, monitor_id) REFERENCES public.dat_monitors (company_id, monitor_id)
);

CREATE INDEX log_monitor_checks_company_time_idx
    ON public.log_monitor_checks (company_id, monitor_id, checked_at DESC, check_id DESC);
CREATE INDEX log_monitor_checks_retention_idx ON public.log_monitor_checks (checked_at);

CREATE TABLE public.trx_monitor_daily (
    company_id uuid NOT NULL,
    monitor_id uuid NOT NULL,
    day date NOT NULL,
    check_count bigint NOT NULL,
    up_count bigint NOT NULL,
    total_response_time_ms bigint NOT NULL,
    PRIMARY KEY (company_id, monitor_id, day),
    FOREIGN KEY (company_id, monitor_id) REFERENCES public.dat_monitors (company_id, monitor_id)
);

CREATE INDEX trx_monitor_daily_retention_idx ON public.trx_monitor_daily (day);
CREATE INDEX trx_agent_telemetry_retention_idx ON public.trx_agent_telemetry (received_at);

DO $policies$
DECLARE
    relation text;
BEGIN
    FOREACH relation IN ARRAY ARRAY['dat_monitors', 'log_monitor_checks', 'trx_monitor_daily']
    LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', relation);
        EXECUTE format(
            'CREATE POLICY tenant_scope ON public.%I
                USING (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)
                WITH CHECK (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)',
            relation
        );
    END LOOP;
END
$policies$;

-- Pemeliharaan lintas tenant hanya dapat menghapus data kedaluwarsa.
CREATE FUNCTION public.monitoring_purge_expired() RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog
AS $purge$
    DELETE FROM public.log_monitor_checks
    WHERE (company_id, check_id) IN (
        SELECT company_id, check_id FROM public.log_monitor_checks
        WHERE checked_at < now() - interval '720 hours'
        ORDER BY checked_at LIMIT 10000 FOR UPDATE SKIP LOCKED
    );

    DELETE FROM public.trx_agent_telemetry
    WHERE id IN (
        SELECT id FROM public.trx_agent_telemetry
        WHERE received_at < now() - interval '720 hours'
        ORDER BY received_at LIMIT 10000 FOR UPDATE SKIP LOCKED
    );

    DELETE FROM public.trx_monitor_daily
    WHERE (company_id, monitor_id, day) IN (
        SELECT company_id, monitor_id, day FROM public.trx_monitor_daily
        WHERE day < (now() AT TIME ZONE 'UTC')::date - 89
        ORDER BY day LIMIT 10000 FOR UPDATE SKIP LOCKED
    );
$purge$;

REVOKE ALL ON FUNCTION public.monitoring_purge_expired() FROM PUBLIC;

CREATE FUNCTION public.monitoring_grant_runtime() RETURNS void
LANGUAGE sql SET search_path = pg_catalog
AS $grants$
    GRANT SELECT, INSERT ON public.dat_monitors TO omnisight_user;
    GRANT UPDATE (name, type, target_url, interval_sec, timeout_sec, is_active)
        ON public.dat_monitors TO omnisight_user;
    GRANT SELECT, INSERT ON public.log_monitor_checks, public.trx_monitor_daily TO omnisight_user;
    GRANT UPDATE (check_count, up_count, total_response_time_ms)
        ON public.trx_monitor_daily TO omnisight_user;
    GRANT EXECUTE ON FUNCTION public.monitoring_purge_expired() TO omnisight_user;
$grants$;
REVOKE ALL ON FUNCTION public.monitoring_grant_runtime() FROM PUBLIC;

-- 11. Aturan peringatan, insiden, dan antrean pengiriman

CREATE TABLE public.dat_alert_rules (
    rule_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    monitor_id uuid,
    agent_id text,
    metric_type text NOT NULL,
    condition text NOT NULL CHECK (condition IN ('gt', 'gte', 'lt', 'lte', 'eq', 'ne')),
    threshold_value double precision NOT NULL
        CHECK (threshold_value > '-Infinity'::double precision AND threshold_value < 'Infinity'::double precision),
    duration_sec integer NOT NULL CHECK (duration_sec BETWEEN 0 AND 86400),
    max_sample_gap_sec integer NOT NULL CHECK (max_sample_gap_sec BETWEEN 1 AND 172800),
    is_active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (company_id, rule_id),
    FOREIGN KEY (company_id, monitor_id) REFERENCES public.dat_monitors (company_id, monitor_id),
    FOREIGN KEY (company_id, agent_id) REFERENCES public.dat_agent (company_id, agent_id),
    CHECK (
        (monitor_id IS NOT NULL AND agent_id IS NULL
         AND metric_type IN ('is_up', 'response_time_ms', 'status_code'))
        OR (monitor_id IS NULL AND agent_id IS NOT NULL
         AND metric_type IN ('cpu_percent', 'memory_percent', 'disk_percent',
                             'network_bytes_sent', 'network_bytes_received'))
    )
);

CREATE INDEX dat_alert_rules_active_monitor_idx
    ON public.dat_alert_rules (company_id, monitor_id) WHERE is_active AND monitor_id IS NOT NULL;
CREATE INDEX dat_alert_rules_active_agent_idx
    ON public.dat_alert_rules (company_id, agent_id) WHERE is_active AND agent_id IS NOT NULL;

CREATE TABLE public.trx_incidents (
    incident_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    rule_id uuid NOT NULL,
    company_id uuid NOT NULL,
    status text NOT NULL CHECK (status IN ('TRIGGERED', 'ACKNOWLEDGED', 'RESOLVED')),
    triggered_at timestamptz NOT NULL,
    acknowledged_at timestamptz,
    resolved_at timestamptz,
    UNIQUE (company_id, incident_id),
    FOREIGN KEY (company_id, rule_id) REFERENCES public.dat_alert_rules (company_id, rule_id),
    CHECK ((status = 'RESOLVED') = (resolved_at IS NOT NULL)),
    CHECK (status <> 'TRIGGERED' OR acknowledged_at IS NULL),
    CHECK (status <> 'ACKNOWLEDGED' OR acknowledged_at IS NOT NULL)
);

CREATE UNIQUE INDEX dat_incidents_one_open_idx
    ON public.trx_incidents (company_id, rule_id) WHERE status IN ('TRIGGERED', 'ACKNOWLEDGED');
CREATE INDEX dat_incidents_company_time_idx ON public.trx_incidents (company_id, triggered_at DESC, incident_id);

CREATE TABLE public.dat_notification_channels (
    channel_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    type text NOT NULL CHECK (type IN ('telegram', 'whatsapp', 'webhook')),
    config_json_encrypted bytea NOT NULL CHECK (octet_length(config_json_encrypted) >= 28),
    is_active boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, channel_id)
);

CREATE TABLE public.trx_alert_rule_state (
    company_id uuid NOT NULL,
    rule_id uuid NOT NULL,
    last_sample_at timestamptz NOT NULL,
    violating_since timestamptz,
    PRIMARY KEY (company_id, rule_id),
    FOREIGN KEY (company_id, rule_id) REFERENCES public.dat_alert_rules (company_id, rule_id)
);

CREATE TABLE public.trx_alert_samples (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    monitor_id uuid,
    agent_id text,
    sampled_at timestamptz NOT NULL,
    payload jsonb NOT NULL,
    CHECK ((monitor_id IS NULL) <> (agent_id IS NULL))
);
CREATE INDEX trx_alert_samples_company_order_idx ON public.trx_alert_samples (company_id, id);

CREATE TABLE public.trx_alert_deliveries (
    delivery_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL,
    incident_id uuid NOT NULL,
    channel_id uuid NOT NULL,
    event text NOT NULL CHECK (event IN ('TRIGGERED', 'RESOLVED')),
    payload jsonb NOT NULL,
    available_at timestamptz NOT NULL DEFAULT now(),
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 3),
    finished_at timestamptz,
    outcome text CHECK (outcome IN ('delivered', 'failed')),
    FOREIGN KEY (company_id, incident_id) REFERENCES public.trx_incidents (company_id, incident_id),
    FOREIGN KEY (company_id, channel_id) REFERENCES public.dat_notification_channels (company_id, channel_id),
    UNIQUE (company_id, incident_id, channel_id, event),
    CHECK ((finished_at IS NULL) = (outcome IS NULL))
);
CREATE INDEX trx_alert_deliveries_pending_idx ON public.trx_alert_deliveries (company_id, available_at, delivery_id)
    WHERE finished_at IS NULL;
CREATE INDEX trx_alert_deliveries_cleanup_idx ON public.trx_alert_deliveries (finished_at)
    WHERE finished_at IS NOT NULL;

CREATE TABLE public.trx_alert_delivery_budget (
    company_id uuid PRIMARY KEY REFERENCES public.dat_company (id),
    next_attempt_at timestamptz NOT NULL
);

DO $policies$
DECLARE
    relation text;
BEGIN
    FOREACH relation IN ARRAY ARRAY[
        'dat_alert_rules', 'trx_incidents', 'dat_notification_channels', 'trx_alert_rule_state',
        'trx_alert_samples', 'trx_alert_deliveries', 'trx_alert_delivery_budget'
    ]
    LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', relation);
        EXECUTE format(
            'CREATE POLICY tenant_scope ON public.%I
             USING (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)
             WITH CHECK (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)',
            relation
        );
    END LOOP;
END
$policies$;

CREATE FUNCTION public.alert_enqueue_monitor() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog
AS $body$
BEGIN
    INSERT INTO public.trx_alert_samples (company_id, monitor_id, sampled_at, payload)
    SELECT s.company_id, s.monitor_id, s.checked_at,
           jsonb_build_object('is_up', s.is_up, 'response_time_ms', s.response_time_ms, 'status_code', s.status_code)
    FROM inserted_samples s
    WHERE EXISTS (SELECT FROM public.dat_alert_rules r WHERE r.company_id = s.company_id
                   AND r.monitor_id = s.monitor_id AND r.is_active AND r.created_at <= s.checked_at)
    ORDER BY s.checked_at, s.check_id;
    RETURN NULL;
END;
$body$;

CREATE TRIGGER alert_enqueue_monitor
    AFTER INSERT ON public.log_monitor_checks REFERENCING NEW TABLE AS inserted_samples
    FOR EACH STATEMENT EXECUTE FUNCTION public.alert_enqueue_monitor();

CREATE FUNCTION public.alert_enqueue_system() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog
AS $body$
BEGIN
    INSERT INTO public.trx_alert_samples (company_id, agent_id, sampled_at, payload)
    SELECT s.company_id, s.agent_id, s.received_at, s.payload
    FROM inserted_samples s
    WHERE EXISTS (SELECT FROM public.dat_alert_rules r WHERE r.company_id = s.company_id
                   AND r.agent_id = s.agent_id AND r.is_active AND r.created_at <= s.received_at)
    ORDER BY s.received_at, s.id;
    RETURN NULL;
END;
$body$;

CREATE TRIGGER alert_enqueue_system
    AFTER INSERT ON public.trx_agent_telemetry REFERENCING NEW TABLE AS inserted_samples
    FOR EACH STATEMENT EXECUTE FUNCTION public.alert_enqueue_system();

-- Hanya mengembalikan identitas tenant dengan pekerjaan tertunda. Payload tetap mengikuti RLS.
CREATE FUNCTION public.alert_evaluation_companies() RETURNS SETOF uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog
AS $body$
    SELECT company_id FROM public.trx_alert_samples GROUP BY company_id ORDER BY min(id) LIMIT 16;
$body$;

CREATE FUNCTION public.alert_delivery_companies() RETURNS SETOF uuid
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog
AS $body$
    SELECT d.company_id
    FROM public.trx_alert_deliveries d
    LEFT JOIN public.trx_alert_delivery_budget b USING (company_id)
    WHERE d.finished_at IS NULL AND d.available_at <= now() AND (b.next_attempt_at IS NULL OR b.next_attempt_at <= now())
      AND (d.event = 'TRIGGERED' OR NOT EXISTS (
          SELECT FROM public.trx_alert_deliveries prior
          WHERE (prior.company_id, prior.incident_id, prior.channel_id) = (d.company_id, d.incident_id, d.channel_id)
                AND prior.event = 'TRIGGERED' AND prior.finished_at IS NULL
      ))
    GROUP BY d.company_id ORDER BY min(d.available_at) LIMIT 16;
$body$;

CREATE FUNCTION public.alert_prune_deliveries() RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog
AS $body$
    DELETE FROM public.trx_alert_deliveries WHERE delivery_id IN (
        SELECT delivery_id FROM public.trx_alert_deliveries
        WHERE finished_at < now() - interval '720 hours'
        ORDER BY finished_at LIMIT 10000 FOR UPDATE SKIP LOCKED
    );
$body$;

REVOKE ALL ON FUNCTION public.alert_evaluation_companies(), public.alert_delivery_companies(),
    public.alert_prune_deliveries(), public.alert_enqueue_monitor(), public.alert_enqueue_system() FROM PUBLIC;

CREATE FUNCTION public.alert_grant_runtime() RETURNS void
LANGUAGE sql SET search_path = pg_catalog
AS $body$
    GRANT SELECT, INSERT ON public.dat_alert_rules, public.trx_incidents,
        public.dat_notification_channels, public.trx_alert_rule_state,
        public.trx_alert_samples, public.trx_alert_deliveries, public.trx_alert_delivery_budget TO omnisight_user;
    GRANT UPDATE (status, acknowledged_at, resolved_at) ON public.trx_incidents TO omnisight_user;
    GRANT UPDATE (last_sample_at, violating_since) ON public.trx_alert_rule_state TO omnisight_user;
    GRANT UPDATE (available_at, attempts, finished_at, outcome) ON public.trx_alert_deliveries TO omnisight_user;
    GRANT UPDATE (next_attempt_at) ON public.trx_alert_delivery_budget TO omnisight_user;
    GRANT DELETE ON public.trx_alert_samples TO omnisight_user;
    GRANT EXECUTE ON FUNCTION public.alert_evaluation_companies(), public.alert_delivery_companies(),
        public.alert_prune_deliveries(), public.alert_enqueue_monitor(), public.alert_enqueue_system() TO omnisight_user;
$body$;
REVOKE ALL ON FUNCTION public.alert_grant_runtime() FROM PUBLIC;

-- 12. Log dan aturan SIEM

CREATE TABLE public.log_security_events (
    event_id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company(id),
    source_ip inet NOT NULL CHECK (masklen(source_ip) = CASE family(source_ip) WHEN 4 THEN 32 ELSE 128 END),
    attack_pattern text NOT NULL CHECK (attack_pattern IN ('sql_injection', 'xss', 'brute_force', 'rate_limit_abuse', 'http_error_burst')),
    severity text NOT NULL CHECK (severity IN ('medium', 'high')),
    raw_log text NOT NULL CHECK (length(raw_log) <= 512),
    detected_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX siem_events_company_date ON public.log_security_events (company_id, detected_at DESC, event_id DESC);

CREATE TABLE public.dat_banned_ips (
    ban_id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company(id),
    ip_address inet NOT NULL CHECK (masklen(ip_address) = CASE family(ip_address) WHEN 4 THEN 32 ELSE 128 END),
    reason text NOT NULL CHECK (length(reason) BETWEEN 1 AND 200),
    jail_expires_at timestamptz NOT NULL,
    is_active boolean NOT NULL DEFAULT true,
    banned_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id, ip_address)
);
CREATE INDEX siem_jail_company_expiry ON public.dat_banned_ips (company_id, jail_expires_at) WHERE is_active;

ALTER TABLE public.log_security_events ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
ALTER TABLE public.dat_banned_ips ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;

CREATE POLICY siem_events_tenant ON public.log_security_events
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);
CREATE POLICY siem_jail_tenant ON public.dat_banned_ips
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

CREATE FUNCTION public.siem_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT, INSERT ON public.log_security_events, public.dat_banned_ips TO omnisight_user;
        GRANT UPDATE (reason, jail_expires_at, is_active, banned_at) ON public.dat_banned_ips TO omnisight_user;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.siem_grant_runtime() FROM PUBLIC;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete)
SELECT r.id, s.sub_module_id, true, true, false, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE r.code = CASE WHEN r.company_id IS NULL THEN 'SUPER_ADMIN' ELSE 'ROLE_SUPER_ADMIN' END
  AND s.sub_code = 'SC01'
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

-- 13. Sesi dan aset PAM

CREATE TABLE public.dat_pam_vault (
    vault_id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company(id),
    ciphertext bytea NOT NULL,
    UNIQUE (company_id, vault_id)
);
CREATE TABLE public.dat_pam_assets (
    asset_id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company(id),
    name text NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
    asset_type text NOT NULL CHECK (asset_type IN ('server','desktop','application')),
    host_ip inet NOT NULL CHECK (masklen(host_ip) = CASE family(host_ip) WHEN 4 THEN 32 ELSE 128 END),
    port integer NOT NULL CHECK (port BETWEEN 1 AND 65535),
    protocol text NOT NULL CHECK (protocol IN ('ssh','rdp','browser')),
    auth_type text NOT NULL CHECK (auth_type IN ('password','none')),
    credential_vault_id uuid,
    is_active boolean NOT NULL DEFAULT true,
    UNIQUE (company_id, asset_id),
    FOREIGN KEY (company_id, credential_vault_id) REFERENCES public.dat_pam_vault(company_id, vault_id),
    CHECK ((auth_type = 'password') = (credential_vault_id IS NOT NULL))
);
CREATE INDEX pam_assets_company ON public.dat_pam_assets (company_id, asset_id);
CREATE TABLE public.trx_pam_sessions (
    session_id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company(id),
    user_id uuid NOT NULL REFERENCES public.dat_user(id),
    asset_id uuid NOT NULL,
    protocol text NOT NULL CHECK (protocol IN ('ssh','rdp','browser')),
    container_id text,
    started_at timestamptz NOT NULL DEFAULT now(),
    ended_at timestamptz,
    status text NOT NULL CHECK (status IN ('provisioning','ready','closed','failed')),
    FOREIGN KEY (company_id, asset_id) REFERENCES public.dat_pam_assets(company_id, asset_id),
    CHECK ((status IN ('closed','failed')) = (ended_at IS NOT NULL)),
    CONSTRAINT pam_sessions_company_session_key UNIQUE (company_id, session_id)
);
CREATE INDEX pam_sessions_owner ON public.trx_pam_sessions (company_id, user_id, started_at DESC);
DO $$
DECLARE tbl text;
BEGIN
    FOREACH tbl IN ARRAY ARRAY['dat_pam_vault','dat_pam_assets','trx_pam_sessions']
    LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', tbl);
        EXECUTE format('CREATE POLICY pam_tenant ON public.%I USING (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)', tbl);
    END LOOP;
END;
$$;
CREATE FUNCTION public.pam_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT, INSERT ON public.dat_pam_vault, public.dat_pam_assets, public.trx_pam_sessions TO omnisight_user;
        GRANT UPDATE (container_id, status, ended_at) ON public.trx_pam_sessions TO omnisight_user;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.pam_grant_runtime() FROM PUBLIC;
INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete)
SELECT r.id, s.sub_module_id, true, true, false, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE r.code = CASE WHEN r.company_id IS NULL THEN 'SUPER_ADMIN' ELSE 'ROLE_SUPER_ADMIN' END
  AND s.sub_code = 'PM01'
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

-- Rekaman dan audit sesi PAM

CREATE TABLE public.log_pam_recordings (
    recording_id uuid PRIMARY KEY,
    session_id uuid NOT NULL,
    company_id uuid NOT NULL,
    file_path text NOT NULL UNIQUE CHECK (file_path = recording_id::text || '.pam'),
    file_size_bytes bigint NOT NULL CHECK (file_size_bytes > 0),
    encrypted_size_bytes bigint NOT NULL CHECK (encrypted_size_bytes > file_size_bytes),
    duration_sec integer NOT NULL CHECK (duration_sec >= 0),
    is_complete boolean NOT NULL,
    recording_type text NOT NULL CHECK (recording_type IN ('asciicast', 'guacamole_frames', 'rfb_frames')),
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id, session_id),
    FOREIGN KEY (company_id, session_id) REFERENCES public.trx_pam_sessions (company_id, session_id)
);

CREATE TABLE public.log_pam_commands (
    command_id uuid PRIMARY KEY,
    session_id uuid NOT NULL,
    company_id uuid NOT NULL,
    command_text text NOT NULL CHECK (length(command_text) BETWEEN 1 AND 120),
    executed_at timestamptz NOT NULL,
    is_flagged boolean NOT NULL,
    sequence integer NOT NULL CHECK (sequence > 0),
    UNIQUE (company_id, session_id, sequence),
    FOREIGN KEY (company_id, session_id) REFERENCES public.trx_pam_sessions (company_id, session_id)
);

CREATE FUNCTION public.pam_recording_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'PAM audit records are append-only' USING ERRCODE = '55000';
END;
$$;

DO $$
DECLARE tbl text;
BEGIN
    FOREACH tbl IN ARRAY ARRAY['log_pam_recordings','log_pam_commands']
    LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', tbl);
        EXECUTE format('CREATE POLICY pam_audit_tenant ON public.%I USING (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)', tbl);
        EXECUTE format('CREATE TRIGGER pam_audit_immutable BEFORE UPDATE OR DELETE OR TRUNCATE ON public.%I FOR EACH STATEMENT EXECUTE FUNCTION public.pam_recording_immutable()', tbl);
    END LOOP;
END;
$$;

CREATE FUNCTION public.pam_recording_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT, INSERT ON public.log_pam_recordings, public.log_pam_commands TO omnisight_user;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.pam_recording_grant_runtime() FROM PUBLIC;

-- 14. Partisi audit dan perlindungan riwayat

CREATE TABLE public.log_audit_trail (
    log_id uuid NOT NULL DEFAULT gen_random_uuid(),
    -- Audit platform boleh tanpa tenant. RLS tenant tidak memberi akses ke baris tersebut.
    company_id uuid REFERENCES public.dat_company (id),
    user_id uuid REFERENCES public.dat_user (id),
    action_type varchar NOT NULL,
    module_code varchar NOT NULL,
    resource_id varchar NOT NULL,
    old_state jsonb,
    new_state jsonb,
    ip_address inet,
    user_agent text,
    duration_ms integer CHECK (duration_ms >= 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    http_status smallint CHECK (http_status BETWEEN 100 AND 599),
    PRIMARY KEY (log_id, created_at)
) PARTITION BY RANGE (created_at);

CREATE INDEX log_audit_trail_company_time_idx
    ON public.log_audit_trail (company_id, created_at DESC);
CREATE INDEX log_audit_trail_user_time_idx
    ON public.log_audit_trail (user_id, created_at DESC);
CREATE INDEX log_audit_trail_module_time_idx
    ON public.log_audit_trail (module_code, created_at DESC);

REVOKE ALL ON public.log_audit_trail FROM PUBLIC;
ALTER TABLE public.log_audit_trail ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.log_audit_trail
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

CREATE FUNCTION public.reject_audit_trail_mutation()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'Audit trail records are immutable and cannot be updated or deleted'
        USING ERRCODE = 'P0001';
END;
$$;
REVOKE ALL ON FUNCTION public.reject_audit_trail_mutation() FROM PUBLIC;

CREATE TRIGGER trg_audit_log_immutability
    BEFORE UPDATE OR DELETE ON public.log_audit_trail
    FOR EACH ROW EXECUTE FUNCTION public.reject_audit_trail_mutation();
ALTER TABLE public.log_audit_trail ENABLE ALWAYS TRIGGER trg_audit_log_immutability;

-- Trigger tingkat pernyataan juga menolak operasi yang tidak cocok dengan baris mana pun.
CREATE TRIGGER trg_audit_log_immutability_statement
    BEFORE UPDATE OR DELETE OR TRUNCATE ON public.log_audit_trail
    FOR EACH STATEMENT EXECUTE FUNCTION public.reject_audit_trail_mutation();
ALTER TABLE public.log_audit_trail ENABLE ALWAYS TRIGGER trg_audit_log_immutability_statement;

CREATE FUNCTION public.create_monthly_audit_partition(target_date date)
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
SET TimeZone = 'UTC'
AS $$
DECLARE
    month_start timestamp;
    next_month_start timestamp;
    partition_name text;
BEGIN
    IF target_date IS NULL OR NOT isfinite(target_date)
        OR extract(year FROM target_date) NOT BETWEEN 1 AND 9999
    THEN
        RAISE EXCEPTION 'Audit partition date must be in years 0001 through 9999'
            USING ERRCODE = '22023';
    END IF;

    month_start := date_trunc('month', target_date::timestamp);
    next_month_start := month_start + interval '1 month';
    partition_name := 'log_audit_trail_' || to_char(month_start, '"y"YYYY"m"MM');

    -- Satu lock untuk seluruh pemeliharaan partisi tabel audit dalam transaksi.
    PERFORM pg_advisory_xact_lock('public.log_audit_trail'::regclass::oid::bigint);
    IF EXISTS (
        SELECT FROM pg_inherits
        WHERE inhparent = 'public.log_audit_trail'::regclass
          AND inhrelid = to_regclass(format('public.%I', partition_name))
          AND NOT inhdetachpending
    ) THEN
        RETURN;
    END IF;

    EXECUTE format(
        'CREATE TABLE public.%I PARTITION OF public.log_audit_trail FOR VALUES FROM (%L) TO (%L)',
        partition_name, month_start AT TIME ZONE 'UTC', next_month_start AT TIME ZONE 'UTC'
    );

    -- Akses aplikasi diarahkan melalui tabel induk dan kebijakan tenant-nya.
    EXECUTE format('REVOKE ALL ON public.%I FROM PUBLIC', partition_name);
    EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY', partition_name);
    EXECUTE format('ALTER TABLE public.%I FORCE ROW LEVEL SECURITY', partition_name);
    EXECUTE format(
        'CREATE TRIGGER trg_audit_log_immutability_statement
         BEFORE UPDATE OR DELETE OR TRUNCATE ON public.%I
         FOR EACH STATEMENT EXECUTE FUNCTION public.reject_audit_trail_mutation()',
        partition_name
    );
    EXECUTE format(
        'ALTER TABLE public.%I ENABLE ALWAYS TRIGGER trg_audit_log_immutability_statement',
        partition_name
    );
END;
$$;
REVOKE ALL ON FUNCTION public.create_monthly_audit_partition(date) FROM PUBLIC;

-- Rotasi menyiapkan tujuan tulis untuk pergantian bulan dan menyimpan partisi historis.
CREATE FUNCTION public.rotate_audit_partitions(
    reference_date date DEFAULT (now() AT TIME ZONE 'UTC')::date
)
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
BEGIN
    PERFORM public.create_monthly_audit_partition(reference_date);
    PERFORM public.create_monthly_audit_partition(
        (date_trunc('month', reference_date::timestamp) + interval '1 month')::date
    );
END;
$$;
REVOKE ALL ON FUNCTION public.rotate_audit_partitions(date) FROM PUBLIC;

SELECT public.rotate_audit_partitions();

INSERT INTO public.dat_sub_module (module_id, sub_code, sub_name, route_path)
SELECT id, 'SM03', 'Audit Trail Viewer', '/audit-trail'
FROM public.dat_module
WHERE code = 'SM'
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view)
SELECT role.id, submodule.sub_module_id, true
FROM public.dat_role AS role
CROSS JOIN public.dat_sub_module AS submodule
WHERE submodule.sub_code = 'SM03'
  AND ((role.company_id IS NULL AND role.code IN ('SUPER_ADMIN', 'AUDITOR'))
       OR (role.company_id IS NOT NULL AND role.code IN ('ROLE_SUPER_ADMIN', 'ROLE_AUDITOR')))
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

CREATE FUNCTION public.audit_grant_runtime()
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT, INSERT ON public.log_audit_trail TO omnisight_user;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.audit_grant_runtime() FROM PUBLIC;

-- 15. Dokumen, versi, dan persetujuan

CREATE TABLE public.dat_dms_documents (
    doc_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    doc_number text NOT NULL,
    title text NOT NULL CHECK (char_length(btrim(title)) BETWEEN 1 AND 255),
    category text NOT NULL CHECK (category COLLATE "C" ~ '^[A-Z0-9]{1,16}$'),
    status text NOT NULL DEFAULT 'DRAFT'
        CHECK (status IN ('DRAFT', 'PENDING_REVIEW', 'APPROVED', 'REJECTED', 'ARCHIVED')),
    current_version_id uuid,
    owner_user_id uuid NOT NULL REFERENCES public.dat_user (id),
    is_active boolean NOT NULL DEFAULT true,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id, doc_id),
    UNIQUE (company_id, doc_number),
    CHECK (status NOT IN ('PENDING_REVIEW', 'APPROVED', 'REJECTED') OR current_version_id IS NOT NULL)
);

CREATE INDEX dat_dms_documents_company_recent_idx
    ON public.dat_dms_documents (company_id, created_at DESC, doc_id DESC);
CREATE INDEX dat_dms_documents_company_status_idx
    ON public.dat_dms_documents (company_id, status, created_at DESC, doc_id DESC);
CREATE INDEX dat_dms_documents_company_category_idx
    ON public.dat_dms_documents (company_id, category, created_at DESC, doc_id DESC);

CREATE TABLE public.dat_dms_versions (
    version_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL,
    doc_id uuid NOT NULL,
    version_major integer NOT NULL CHECK (version_major > 0),
    version_minor integer NOT NULL CHECK (version_minor >= 0),
    version_number text GENERATED ALWAYS AS (version_major::text || '.' || version_minor::text) STORED,
    file_path text NOT NULL UNIQUE,
    file_name text NOT NULL CHECK (octet_length(file_name) BETWEEN 1 AND 255),
    file_size_bytes bigint NOT NULL CHECK (file_size_bytes > 0),
    mime_type text NOT NULL,
    uploaded_by uuid NOT NULL REFERENCES public.dat_user (id),
    change_log text CHECK (char_length(change_log) <= 2000),
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, doc_id) REFERENCES public.dat_dms_documents (company_id, doc_id),
    UNIQUE (company_id, doc_id, version_id),
    UNIQUE (company_id, doc_id, version_major, version_minor),
    CHECK (file_path = 'dms/' || company_id || '/' || doc_id || '/' || version_id)
);

-- Tabel dokumen dan versi saling merujuk. Pasang relasi kedua setelah keduanya tersedia.
ALTER TABLE public.dat_dms_documents ADD CONSTRAINT dat_dms_documents_current_version_fkey
    FOREIGN KEY (company_id, doc_id, current_version_id)
    REFERENCES public.dat_dms_versions (company_id, doc_id, version_id);

CREATE TABLE public.trx_dms_approvals (
    approval_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL,
    doc_id uuid NOT NULL,
    version_id uuid NOT NULL,
    approver_user_id uuid NOT NULL REFERENCES public.dat_user (id),
    status text NOT NULL CHECK (status IN ('APPROVED', 'REJECTED')),
    comments text CHECK (char_length(comments) <= 2000),
    action_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, doc_id, version_id)
        REFERENCES public.dat_dms_versions (company_id, doc_id, version_id),
    UNIQUE (company_id, doc_id, version_id)
);

CREATE TABLE public.trx_dms_document_counter (
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    category_code text NOT NULL CHECK (category_code COLLATE "C" ~ '^[A-Z0-9]{1,16}$'),
    dept_code text NOT NULL CHECK (dept_code COLLATE "C" ~ '^[A-Z0-9]{1,16}$'),
    number_year integer NOT NULL,
    last_sequence bigint NOT NULL CHECK (last_sequence > 0),
    PRIMARY KEY (company_id, category_code, dept_code, number_year)
);

DO $$
DECLARE
    table_name text;
BEGIN
    FOREACH table_name IN ARRAY ARRAY[
        'dat_dms_documents', 'dat_dms_versions', 'trx_dms_approvals', 'trx_dms_document_counter'
    ] LOOP
        EXECUTE format('REVOKE ALL ON public.%I FROM PUBLIC', table_name);
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', table_name);
        EXECUTE format(
            'CREATE POLICY tenant_scope ON public.%I
            USING (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)
            WITH CHECK (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)',
            table_name
        );
    END LOOP;
END;
$$;

CREATE FUNCTION public.generate_dms_doc_number(company_id uuid, category_code text, dept_code text)
RETURNS text
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
DECLARE
    allocation_year integer := extract(year FROM statement_timestamp() AT TIME ZONE 'UTC');
    allocated text;
BEGIN
    IF company_id IS NULL OR category_code IS NULL OR dept_code IS NULL
        OR category_code COLLATE "C" !~ '^[A-Z0-9]{1,16}$'
        OR dept_code COLLATE "C" !~ '^[A-Z0-9]{1,16}$'
    THEN
        RAISE EXCEPTION 'Kode kategori atau departemen DMS tidak valid' USING ERRCODE = '22023';
    END IF;

    -- Pembaruan atomik menserialkan alokasi pada satu perusahaan, kategori, departemen, dan tahun.
    INSERT INTO public.trx_dms_document_counter AS counter
        (company_id, category_code, dept_code, number_year, last_sequence)
    VALUES ($1, $2, $3, allocation_year, 1)
    ON CONFLICT ON CONSTRAINT trx_dms_document_counter_pkey
    DO UPDATE SET last_sequence = counter.last_sequence + 1
    RETURNING last_sequence::text INTO allocated;

    RETURN format('%s-%s-%s-%s', category_code, dept_code, allocation_year,
        lpad(allocated, greatest(3, length(allocated)), '0'));
END;
$$;
REVOKE ALL ON FUNCTION public.generate_dms_doc_number(uuid, text, text) FROM PUBLIC;

INSERT INTO public.dat_module (code, name)
VALUES ('DM', 'Data Management')
ON CONFLICT (code) DO NOTHING;

INSERT INTO public.dat_sub_module (module_id, sub_code, sub_name, route_path)
SELECT id, 'DM01', 'Manajemen Dokumen ISO/SOP', '/dms/documents'
FROM public.dat_module WHERE code = 'DM'
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update)
SELECT role.id, submodule.sub_module_id, true, true, true
FROM public.dat_role AS role
CROSS JOIN public.dat_sub_module AS submodule
WHERE submodule.sub_code = 'DM01'
  AND ((role.company_id IS NULL AND role.code = 'SUPER_ADMIN')
       OR (role.company_id IS NOT NULL AND role.code = 'ROLE_SUPER_ADMIN'))
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

CREATE FUNCTION public.dms_grant_runtime()
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT, INSERT ON public.dat_dms_documents, public.dat_dms_versions,
            public.trx_dms_approvals TO omnisight_user;
        GRANT UPDATE (current_version_id, status) ON public.dat_dms_documents TO omnisight_user;
        GRANT INSERT, SELECT ON public.trx_dms_document_counter TO omnisight_user;
        GRANT UPDATE (last_sequence) ON public.trx_dms_document_counter TO omnisight_user;
        GRANT EXECUTE ON FUNCTION public.generate_dms_doc_number(uuid, text, text) TO omnisight_user;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.dms_grant_runtime() FROM PUBLIC;

-- 16. Biaya dan anggaran

CREATE TABLE public.dat_asset_costs (
    cost_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    asset_id uuid NOT NULL,
    store_id text,
    category text NOT NULL DEFAULT 'UNCLASSIFIED' CHECK (category COLLATE "C" ~ '^[A-Z][A-Z0-9_]{0,31}$'),
    purchase_cost numeric NOT NULL CHECK (purchase_cost >= 0 AND purchase_cost < 1e14 AND scale(purchase_cost) <= 4),
    currency text NOT NULL DEFAULT 'IDR' CHECK (currency COLLATE "C" ~ '^[A-Z]{3}$'),
    purchase_date date NOT NULL CHECK (purchase_date BETWEEN DATE '0001-01-01' AND DATE '9999-12-31'),
    warranty_expiry_date date CHECK (warranty_expiry_date BETWEEN purchase_date AND DATE '9999-12-31'),
    depreciation_months integer NOT NULL CHECK (depreciation_months BETWEEN 1 AND 1200),
    depreciation_method text NOT NULL DEFAULT 'STRAIGHT_LINE'
        CHECK (depreciation_method IN ('STRAIGHT_LINE', 'DECLINING_BALANCE')),
    salvage_value numeric NOT NULL DEFAULT 0 CHECK (salvage_value BETWEEN 0 AND purchase_cost AND scale(salvage_value) <= 4),
    is_active boolean NOT NULL DEFAULT true,
    FOREIGN KEY (company_id, store_id) REFERENCES public.dat_store (company_id, store_code) ON UPDATE CASCADE,
    UNIQUE (company_id, asset_id),
    UNIQUE (company_id, asset_id, store_id)
);

CREATE INDEX dat_asset_costs_store_purchase_idx ON public.dat_asset_costs (company_id, store_id, purchase_date, cost_id);
CREATE INDEX dat_asset_costs_purchase_idx ON public.dat_asset_costs (company_id, purchase_date, cost_id);

CREATE TABLE public.trx_digisign_rentals (
    rental_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    store_id text NOT NULL,
    vendor_name text NOT NULL CHECK (char_length(btrim(vendor_name)) BETWEEN 1 AND 200),
    monthly_fee numeric NOT NULL CHECK (monthly_fee > 0 AND monthly_fee < 1e14 AND scale(monthly_fee) <= 4),
    currency text NOT NULL DEFAULT 'IDR' CHECK (currency COLLATE "C" ~ '^[A-Z]{3}$'),
    contract_start date NOT NULL CHECK (contract_start BETWEEN DATE '0001-01-01' AND DATE '9999-12-31'),
    contract_end date NOT NULL CHECK (contract_end BETWEEN contract_start AND DATE '9999-12-31'),
    billing_cycle text NOT NULL CHECK (billing_cycle IN ('MONTHLY', 'QUARTERLY', 'ANNUAL')),
    payment_status text NOT NULL DEFAULT 'PENDING' CHECK (payment_status IN ('PENDING', 'PAID', 'OVERDUE')),
    FOREIGN KEY (company_id, store_id) REFERENCES public.dat_store (company_id, store_code) ON UPDATE CASCADE
);

CREATE INDEX dat_digisign_rentals_store_dates_idx ON public.trx_digisign_rentals (company_id, store_id, contract_start, contract_end);
CREATE INDEX dat_digisign_rentals_dates_idx ON public.trx_digisign_rentals (company_id, contract_start, rental_id);

CREATE TABLE public.trx_operational_expenses (
    expense_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    asset_id uuid,
    store_id text,
    expense_type text NOT NULL CHECK (char_length(btrim(expense_type)) BETWEEN 1 AND 64),
    amount numeric NOT NULL CHECK (amount > 0 AND amount < 1e14 AND scale(amount) <= 4),
    currency text NOT NULL DEFAULT 'IDR' CHECK (currency COLLATE "C" ~ '^[A-Z]{3}$'),
    expense_date date NOT NULL CHECK (expense_date BETWEEN DATE '0001-01-01' AND DATE '9999-12-31'),
    description text CHECK (char_length(description) <= 2000),
    CHECK (asset_id IS NOT NULL OR store_id IS NOT NULL),
    FOREIGN KEY (company_id, store_id) REFERENCES public.dat_store (company_id, store_code) ON UPDATE CASCADE,
    FOREIGN KEY (company_id, asset_id) REFERENCES public.dat_asset_costs (company_id, asset_id),
    FOREIGN KEY (company_id, asset_id, store_id) REFERENCES public.dat_asset_costs (company_id, asset_id, store_id)
        DEFERRABLE INITIALLY DEFERRED
);

CREATE INDEX trx_operational_expenses_store_date_idx ON public.trx_operational_expenses (company_id, store_id, expense_date);
CREATE INDEX trx_operational_expenses_date_idx ON public.trx_operational_expenses (company_id, expense_date);
CREATE INDEX trx_operational_expenses_asset_date_idx ON public.trx_operational_expenses (company_id, asset_id, expense_date);

DO $$
DECLARE
    table_name text;
BEGIN
    FOREACH table_name IN ARRAY ARRAY['dat_asset_costs', 'trx_digisign_rentals', 'trx_operational_expenses'] LOOP
        EXECUTE format('REVOKE ALL ON public.%I FROM PUBLIC', table_name);
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', table_name);
        EXECUTE format(
            'CREATE POLICY tenant_scope ON public.%1$I USING (
                company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid
                AND (store_id IS NULL OR EXISTS (
                    SELECT FROM public.dat_store s
                    WHERE s.company_id = %1$I.company_id AND s.store_code = %1$I.store_id
                ))
            )', table_name
        );
    END LOOP;
END;
$$;

-- Biaya aset mengikuti toko yang tercatat, termasuk ketika aset berada di luar toko.
CREATE POLICY expense_asset_scope ON public.trx_operational_expenses AS RESTRICTIVE
    USING (asset_id IS NULL OR EXISTS (
        SELECT FROM public.dat_asset_costs a
        WHERE a.company_id = trx_operational_expenses.company_id
          AND a.asset_id = trx_operational_expenses.asset_id
          AND a.store_id IS NOT DISTINCT FROM trx_operational_expenses.store_id
    ));

CREATE FUNCTION public.calculate_asset_depreciation(asset_id uuid, target_date date)
RETURNS numeric
LANGUAGE sql STABLE STRICT
SET search_path = pg_catalog
AS $$
    WITH asset AS (
        SELECT a.*,
            (extract(year FROM $2)::integer - extract(year FROM a.purchase_date)::integer) * 12
            + extract(month FROM $2)::integer - extract(month FROM a.purchase_date)::integer AS calendar_months
        FROM public.dat_asset_costs a
        WHERE a.company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
          AND a.asset_id = $1 AND $2 >= a.purchase_date
          AND $2 <= DATE '9999-12-31'
    ), depreciation AS (
        SELECT *, calendar_months - (($2 < (purchase_date + make_interval(months => calendar_months))::date)::integer) AS elapsed
        FROM asset
    ), fraction AS (
        SELECT salvage_value,
            CASE
                WHEN elapsed = 0 THEN purchase_cost
                WHEN elapsed >= depreciation_months THEN salvage_value
                WHEN depreciation_method = 'STRAIGHT_LINE'
                    THEN purchase_cost * (depreciation_months - elapsed) + salvage_value * elapsed
                ELSE purchase_cost * power(greatest(depreciation_months - 2, 0)::numeric, elapsed)
            END AS numerator,
            CASE
                WHEN elapsed = 0 OR elapsed >= depreciation_months THEN 1::numeric
                WHEN depreciation_method = 'STRAIGHT_LINE' THEN depreciation_months::numeric
                ELSE power(depreciation_months::numeric, elapsed)
            END AS denominator
        FROM depreciation
    )
    -- Pembulatan setengah ke atas pada empat desimal dengan operasi bilangan bulat.
    SELECT greatest(salvage_value, div(numerator * 20000 + denominator, denominator * 2) * 0.0001)::numeric(18,4)
    FROM fraction
$$;
REVOKE ALL ON FUNCTION public.calculate_asset_depreciation(uuid, date) FROM PUBLIC;

INSERT INTO public.dat_module (code, name) VALUES ('FB', 'Finance & Budgeting')
ON CONFLICT (code) DO NOTHING;

INSERT INTO public.dat_sub_module (module_id, sub_code, sub_name, route_path)
SELECT id, 'FB01', 'Biaya Aset dan Anggaran Infrastruktur', '/financial/costs'
FROM public.dat_module WHERE code = 'FB'
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create)
SELECT role.id, submodule.sub_module_id, true, true
FROM public.dat_role AS role
CROSS JOIN public.dat_sub_module AS submodule
WHERE submodule.sub_code = 'FB01'
  AND ((role.company_id IS NULL AND role.code = 'SUPER_ADMIN')
       OR (role.company_id IS NOT NULL AND role.code = 'ROLE_SUPER_ADMIN'))
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

CREATE FUNCTION public.financial_grant_runtime()
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT ON public.dat_asset_costs TO omnisight_user;
        GRANT SELECT, INSERT ON public.trx_digisign_rentals, public.trx_operational_expenses TO omnisight_user;
        GRANT EXECUTE ON FUNCTION public.calculate_asset_depreciation(uuid, date) TO omnisight_user;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.financial_grant_runtime() FROM PUBLIC;

-- 17. Ticketing, komentar, dan SLA

CREATE TABLE public.dat_sla_policies (
    policy_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    priority text NOT NULL CHECK (priority IN ('LOW', 'MEDIUM', 'HIGH', 'CRITICAL')),
    target_response_mins integer NOT NULL CHECK (target_response_mins > 0),
    target_resolution_mins integer NOT NULL CHECK (target_resolution_mins >= target_response_mins),
    is_active boolean NOT NULL DEFAULT true
);

CREATE UNIQUE INDEX dat_sla_policies_active_priority_idx
    ON public.dat_sla_policies (company_id, priority) WHERE is_active;

CREATE TABLE public.trx_ticket_number_counters (
    ticket_month text PRIMARY KEY,
    last_number bigint NOT NULL CHECK (last_number > 0)
);

CREATE FUNCTION public.generate_ticket_number() RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog
AS $$
DECLARE
    period text := to_char(statement_timestamp() AT TIME ZONE 'Asia/Jakarta', 'YYYYMM');
    number_text text;
BEGIN
    INSERT INTO public.trx_ticket_number_counters AS counter (ticket_month, last_number)
    VALUES (period, 1)
    ON CONFLICT (ticket_month) DO UPDATE SET last_number = counter.last_number + 1
    RETURNING last_number::text INTO number_text;

    RETURN 'TCK-' || period || '-' || lpad(number_text, greatest(4, length(number_text)), '0');
END;
$$;

CREATE TABLE public.trx_tickets (
    ticket_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    store_id text,
    ticket_number text NOT NULL UNIQUE DEFAULT public.generate_ticket_number(),
    title text NOT NULL CHECK (char_length(btrim(title)) BETWEEN 1 AND 200),
    description text NOT NULL CHECK (char_length(btrim(description)) BETWEEN 1 AND 8000),
    category text NOT NULL CHECK (category IN ('HARDWARE', 'SOFTWARE', 'NETWORK', 'ACCESS_REQUEST')),
    priority text NOT NULL CHECK (priority IN ('LOW', 'MEDIUM', 'HIGH', 'CRITICAL')),
    status text NOT NULL DEFAULT 'OPEN' CHECK (status IN ('OPEN', 'IN_PROGRESS', 'RESOLVED', 'CLOSED')),
    reporter_user_id uuid NOT NULL REFERENCES public.dat_user (id),
    assignee_user_id uuid REFERENCES public.dat_user (id),
    response_due_at timestamptz NOT NULL,
    resolution_due_at timestamptz NOT NULL,
    first_response_at timestamptz,
    resolved_at timestamptz,
    is_sla_breached boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    CHECK (response_due_at > created_at AND resolution_due_at >= response_due_at),
    UNIQUE (company_id, ticket_id),
    FOREIGN KEY (company_id, store_id) REFERENCES public.dat_store (company_id, store_code) ON UPDATE CASCADE
);

CREATE INDEX trx_tickets_company_status_priority_created_idx
    ON public.trx_tickets (company_id, status, priority, created_at DESC, ticket_id DESC);
CREATE INDEX trx_tickets_company_created_idx
    ON public.trx_tickets (company_id, created_at DESC, ticket_id DESC);
CREATE INDEX trx_tickets_company_assignee_created_idx
    ON public.trx_tickets (company_id, assignee_user_id, created_at DESC, ticket_id DESC);
CREATE INDEX trx_tickets_pending_sla_idx
    ON public.trx_tickets (resolution_due_at, ticket_id)
    WHERE NOT is_sla_breached AND status IN ('OPEN', 'IN_PROGRESS');

CREATE TABLE public.trx_ticket_comments (
    comment_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    ticket_id uuid NOT NULL,
    company_id uuid NOT NULL,
    author_user_id uuid NOT NULL REFERENCES public.dat_user (id),
    comment_text text NOT NULL CHECK (char_length(btrim(comment_text)) BETWEEN 1 AND 4000),
    is_internal boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    FOREIGN KEY (company_id, ticket_id) REFERENCES public.trx_tickets (company_id, ticket_id)
);

CREATE INDEX trx_ticket_comments_ticket_created_idx
    ON public.trx_ticket_comments (company_id, ticket_id, created_at, comment_id);

CREATE TABLE public.log_ticket_history (
    history_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    ticket_id uuid NOT NULL,
    company_id uuid NOT NULL,
    actor_user_id uuid NOT NULL REFERENCES public.dat_user (id),
    previous_status text,
    status text NOT NULL,
    previous_assignee_user_id uuid REFERENCES public.dat_user (id),
    assignee_user_id uuid REFERENCES public.dat_user (id),
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    FOREIGN KEY (company_id, ticket_id) REFERENCES public.trx_tickets (company_id, ticket_id)
);

CREATE INDEX log_ticket_history_ticket_created_idx
    ON public.log_ticket_history (company_id, ticket_id, created_at, history_id);

ALTER TABLE public.dat_sla_policies ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.dat_sla_policies USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
);

ALTER TABLE public.trx_tickets ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_tickets USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND (store_id IS NULL OR EXISTS (
        SELECT FROM public.dat_store s
        WHERE s.company_id = trx_tickets.company_id AND s.store_code = trx_tickets.store_id
    ))
);

ALTER TABLE public.trx_ticket_comments ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_ticket_comments USING (
    EXISTS (SELECT FROM public.trx_tickets t WHERE (t.company_id, t.ticket_id) =
        (trx_ticket_comments.company_id, trx_ticket_comments.ticket_id))
);
CREATE POLICY author_scope ON public.trx_ticket_comments AS RESTRICTIVE FOR INSERT WITH CHECK (
    author_user_id = NULLIF(current_setting('omnisight.user_id', true), '')::uuid
);
CREATE POLICY internal_comment_scope ON public.trx_ticket_comments AS RESTRICTIVE FOR SELECT USING (
    NOT is_internal OR author_user_id = NULLIF(current_setting('omnisight.user_id', true), '')::uuid
);

ALTER TABLE public.log_ticket_history ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.log_ticket_history FOR INSERT WITH CHECK (
    actor_user_id = NULLIF(current_setting('omnisight.user_id', true), '')::uuid
    AND EXISTS (SELECT FROM public.trx_tickets t WHERE (t.company_id, t.ticket_id) =
        (log_ticket_history.company_id, log_ticket_history.ticket_id))
);

-- Worker lintas tenant hanya dapat menandai tiket aktif yang lewat tenggat.
CREATE FUNCTION public.ticketing_mark_sla_breaches() RETURNS integer
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog
AS $$
    WITH overdue AS (
        SELECT ticket_id
        FROM public.trx_tickets
        WHERE NOT is_sla_breached AND status IN ('OPEN', 'IN_PROGRESS')
          AND resolution_due_at < statement_timestamp()
        ORDER BY resolution_due_at, ticket_id
        LIMIT 250 FOR UPDATE SKIP LOCKED
    ), updated AS (
        UPDATE public.trx_tickets t SET is_sla_breached = true
        FROM overdue WHERE t.ticket_id = overdue.ticket_id
        RETURNING 1
    )
    SELECT count(*)::integer FROM updated;
$$;

INSERT INTO public.dat_module (code, name) VALUES ('TC', 'Ticketing & Service Desk')
ON CONFLICT (code) DO NOTHING;

INSERT INTO public.dat_sub_module AS submodule (module_id, sub_code, sub_name, route_path)
SELECT id, 'TC01', 'ITIL Service Desk', '/tickets' FROM public.dat_module WHERE code = 'TC'
ON CONFLICT (module_id, sub_code) DO UPDATE SET route_path = COALESCE(submodule.route_path, EXCLUDED.route_path);

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update)
SELECT r.id, s.sub_module_id, true, true, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE s.sub_code = 'TC01'
  AND ((r.company_id IS NULL AND r.code = 'SUPER_ADMIN')
       OR (r.company_id IS NOT NULL AND r.code = 'ROLE_SUPER_ADMIN'))
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

CREATE FUNCTION public.ticketing_grant_runtime() RETURNS void
LANGUAGE plpgsql SET search_path = pg_catalog
AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT ON public.dat_sla_policies, public.trx_tickets TO omnisight_user;
        GRANT INSERT (company_id, store_id, title, description, category, priority,
                      reporter_user_id, response_due_at, resolution_due_at)
            ON public.trx_tickets TO omnisight_user;
        GRANT UPDATE (status, assignee_user_id, first_response_at, resolved_at, is_sla_breached)
            ON public.trx_tickets TO omnisight_user;
        GRANT INSERT ON public.trx_ticket_comments, public.log_ticket_history TO omnisight_user;
        GRANT SELECT ON public.trx_ticket_comments TO omnisight_user;
        GRANT EXECUTE ON FUNCTION public.generate_ticket_number(), public.ticketing_mark_sla_breaches()
            TO omnisight_user;
    END IF;
END;
$$;

REVOKE ALL ON FUNCTION public.generate_ticket_number(), public.ticketing_mark_sla_breaches(),
    public.ticketing_grant_runtime() FROM PUBLIC;

-- 18. Pelaporan, jadwal, dan antrean ekspor

CREATE TABLE public.dat_report_templates (
    template_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    code text NOT NULL CHECK (code IN ('EXECUTIVE_SUMMARY', 'ASSET_UTILIZATION', 'TICKET_SLA', 'SECURITY_AUDIT', 'DATA_EXPORT')),
    name text NOT NULL,
    format_type text NOT NULL CHECK (format_type IN ('PDF', 'XLSX')),
    parameters_schema jsonb NOT NULL,
    is_active boolean NOT NULL DEFAULT true,
    CHECK ((code = 'DATA_EXPORT') = (format_type = 'XLSX')),
    UNIQUE (company_id, code),
    UNIQUE (company_id, template_id)
);

CREATE TABLE public.trx_report_jobs (
    job_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    template_id uuid NOT NULL,
    requested_by_user_id uuid NOT NULL REFERENCES public.dat_user (id),
    status text NOT NULL DEFAULT 'QUEUED' CHECK (status IN ('QUEUED', 'RUNNING', 'COMPLETED', 'FAILED')),
    from_date date NOT NULL,
    to_date date NOT NULL CHECK (to_date - from_date BETWEEN 0 AND 365),
    file_path text,
    file_size_bytes bigint CHECK (file_size_bytes > 0),
    error_message text,
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    completed_at timestamptz,
    lease_id uuid,
    lease_until timestamptz,
    attempts integer NOT NULL DEFAULT 0,
    FOREIGN KEY (company_id, template_id) REFERENCES public.dat_report_templates (company_id, template_id),
    CHECK ((status = 'RUNNING') = (lease_id IS NOT NULL AND lease_until IS NOT NULL)),
    CHECK ((status = 'COMPLETED') = (file_path IS NOT NULL AND file_size_bytes IS NOT NULL)),
    CHECK ((status IN ('COMPLETED', 'FAILED')) = (completed_at IS NOT NULL))
);

CREATE INDEX trx_report_jobs_history_idx ON public.trx_report_jobs
    (company_id, requested_by_user_id, created_at DESC, job_id DESC);
CREATE INDEX trx_report_jobs_queue_idx ON public.trx_report_jobs (created_at, job_id) WHERE status = 'QUEUED';
CREATE INDEX trx_report_jobs_lease_idx ON public.trx_report_jobs (lease_until, job_id) WHERE status = 'RUNNING';

CREATE TABLE public.trx_report_summaries_daily (
    summary_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    summary_date date NOT NULL,
    total_assets bigint NOT NULL,
    active_monitors bigint NOT NULL,
    uptime_percentage numeric(7,4),
    total_tickets_opened bigint NOT NULL,
    total_tickets_resolved bigint NOT NULL,
    total_security_events bigint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    UNIQUE (company_id, summary_date)
);

CREATE TABLE public.trx_report_summaries_monthly (
    summary_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    summary_year integer NOT NULL,
    summary_month integer NOT NULL CHECK (summary_month BETWEEN 1 AND 12),
    total_depreciated_cost numeric NOT NULL,
    digisign_rental_cost numeric NOT NULL,
    sla_compliance_rate numeric(7,4),
    created_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    UNIQUE (company_id, summary_year, summary_month)
);

CREATE TABLE public.trx_report_aggregation_cursor (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    summary_date date NOT NULL
);

CREATE INDEX trx_tickets_company_resolved_reporting_idx ON public.trx_tickets (company_id, resolved_at)
    WHERE resolved_at IS NOT NULL;

DO $$
DECLARE relation text;
BEGIN
    FOREACH relation IN ARRAY ARRAY['dat_report_templates', 'trx_report_jobs',
        'trx_report_summaries_daily', 'trx_report_summaries_monthly']
    LOOP
        EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY', relation);
        EXECUTE format('CREATE POLICY tenant_scope ON public.%I USING
            (company_id = NULLIF(current_setting(''omnisight.company_id'', true), '''')::uuid)', relation);
    END LOOP;
END;
$$;

CREATE FUNCTION public.reporting_seed_templates(target_company uuid) RETURNS void
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog AS $$
    INSERT INTO public.dat_report_templates (company_id, code, name, format_type, parameters_schema)
    SELECT $1, code, name, format_type, '{
      "type":"object","required":["from","to"],"additionalProperties":false,
      "properties":{"from":{"type":"string","format":"date"},"to":{"type":"string","format":"date"}}
    }'::jsonb
    FROM (VALUES
        ('EXECUTIVE_SUMMARY', 'Executive Summary Dashboard', 'PDF'),
        ('ASSET_UTILIZATION', 'Asset Utilization', 'PDF'),
        ('TICKET_SLA', 'Ticket SLA Compliance', 'PDF'),
        ('SECURITY_AUDIT', 'Security Audit Log', 'PDF'),
        ('DATA_EXPORT', 'Data Export Workbook', 'XLSX')
    ) AS template(code, name, format_type)
    ON CONFLICT (company_id, code) DO NOTHING;
$$;

CREATE FUNCTION public.reporting_seed_new_company() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM public.reporting_seed_templates(NEW.id);
    RETURN NEW;
END;
$$;

CREATE TRIGGER reporting_seed_new_company AFTER INSERT ON public.dat_company
FOR EACH ROW EXECUTE FUNCTION public.reporting_seed_new_company();
SELECT public.reporting_seed_templates(id) FROM public.dat_company;

CREATE PROCEDURE public.aggregate_daily_summary(target_date date)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog SET omnisight.company_id = '' AS $$
DECLARE
    day_start timestamptz := target_date::timestamp AT TIME ZONE 'UTC';
    day_end timestamptz := (target_date + 1)::timestamp AT TIME ZONE 'UTC';
    month_start date := date_trunc('month', target_date::timestamp)::date;
    target_year integer := extract(year FROM target_date);
    target_month integer := extract(month FROM target_date);
    tenant uuid;
BEGIN
    IF target_date IS NULL OR target_date >= (statement_timestamp() AT TIME ZONE 'UTC')::date
       OR target_date < DATE '0001-01-01' THEN
        RAISE EXCEPTION 'Invalid reporting date' USING ERRCODE = '22023';
    END IF;

    PERFORM pg_advisory_xact_lock(781209, 1);
    FOR tenant IN SELECT id FROM public.dat_company ORDER BY id LOOP
        INSERT INTO public.trx_report_summaries_daily
            (company_id, summary_date, total_assets, active_monitors, uptime_percentage,
             total_tickets_opened, total_tickets_resolved, total_security_events)
        SELECT tenant, target_date,
            (SELECT count(*) FROM public.dat_server WHERE company_id = tenant AND created_at < day_end),
            (SELECT count(*) FROM public.dat_monitors WHERE company_id = tenant AND is_active),
            (SELECT round(100 * sum(up_count) / NULLIF(sum(check_count), 0), 4)
             FROM public.trx_monitor_daily WHERE company_id = tenant AND day = target_date),
            (SELECT count(*) FROM public.trx_tickets WHERE company_id = tenant AND created_at >= day_start AND created_at < day_end),
            (SELECT count(*) FROM public.trx_tickets WHERE company_id = tenant AND resolved_at >= day_start AND resolved_at < day_end),
            (SELECT count(*) FROM public.log_security_events WHERE company_id = tenant AND detected_at >= day_start AND detected_at < day_end)
        ON CONFLICT (company_id, summary_date) DO UPDATE SET
            total_assets = EXCLUDED.total_assets, active_monitors = EXCLUDED.active_monitors,
            uptime_percentage = EXCLUDED.uptime_percentage, total_tickets_opened = EXCLUDED.total_tickets_opened,
            total_tickets_resolved = EXCLUDED.total_tickets_resolved, total_security_events = EXCLUDED.total_security_events;

        -- Pemanggilan ulang tanggal lama tidak mengganti snapshot bulanan yang lebih baru.
        IF EXISTS (SELECT FROM public.trx_report_summaries_daily WHERE company_id = tenant
             AND summary_date > target_date AND summary_date < month_start + interval '1 month') THEN
            CONTINUE;
        END IF;
        PERFORM set_config('omnisight.company_id', tenant::text, true);
        INSERT INTO public.trx_report_summaries_monthly
            (company_id, summary_year, summary_month, total_depreciated_cost, digisign_rental_cost, sla_compliance_rate)
        SELECT tenant, target_year, target_month,
            COALESCE((SELECT sum(purchase_cost - public.calculate_asset_depreciation(asset_id, target_date))
                      FROM public.dat_asset_costs WHERE company_id = tenant AND currency = 'IDR'
                        AND is_active AND purchase_date <= target_date), 0),
            COALESCE((SELECT round(sum(monthly_fee * (least(contract_end, target_date)
                           - greatest(contract_start, month_start) + 1)
                           / ((month_start + interval '1 month')::date - month_start)), 4)
                      FROM public.trx_digisign_rentals WHERE company_id = tenant AND currency = 'IDR'
                        AND contract_start <= target_date AND contract_end >= month_start), 0),
            (SELECT round(100.0 * count(*) FILTER (WHERE resolved_at <= resolution_due_at) / NULLIF(count(*), 0), 4)
             FROM public.trx_tickets WHERE company_id = tenant
               AND resolved_at >= month_start::timestamp AT TIME ZONE 'UTC' AND resolved_at < day_end)
        ON CONFLICT (company_id, summary_year, summary_month) DO UPDATE SET
            total_depreciated_cost = EXCLUDED.total_depreciated_cost,
            digisign_rental_cost = EXCLUDED.digisign_rental_cost,
            sla_compliance_rate = EXCLUDED.sla_compliance_rate;
    END LOOP;
END;
$$;

CREATE PROCEDURE public.reporting_refresh_due()
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    utc_now timestamp := statement_timestamp() AT TIME ZONE 'UTC';
    due date := utc_now::date - CASE WHEN utc_now::time >= TIME '00:05' THEN 1 ELSE 2 END;
    next_date date;
BEGIN
    IF NOT pg_try_advisory_xact_lock(781209, 1) THEN RETURN; END IF;
    SELECT summary_date + 1 INTO next_date FROM public.trx_report_aggregation_cursor WHERE singleton;
    next_date := COALESCE(next_date, due);
    IF next_date > due THEN RETURN; END IF;

    CALL public.aggregate_daily_summary(next_date);
    INSERT INTO public.trx_report_aggregation_cursor (summary_date) VALUES (next_date)
    ON CONFLICT (singleton) DO UPDATE SET summary_date = EXCLUDED.summary_date;
END;
$$;

CREATE FUNCTION public.reporting_enqueue_job(
    tenant uuid, template uuid, requester uuid, start_date date, end_date date
) RETURNS jsonb
LANGUAGE plpgsql SET search_path = pg_catalog SET omnisight.company_id = '' AS $$
DECLARE
    job jsonb;
BEGIN
    PERFORM set_config('omnisight.company_id', tenant::text, true);
    INSERT INTO public.trx_report_jobs AS j (company_id, template_id, requested_by_user_id, from_date, to_date)
    SELECT company_id, template_id, requester, start_date, end_date
    FROM public.dat_report_templates WHERE company_id = tenant AND template_id = template AND is_active
    RETURNING to_jsonb(j) INTO job;
    RETURN job;
END;
$$;

CREATE FUNCTION public.reporting_claim_job() RETURNS jsonb
LANGUAGE sql SECURITY DEFINER SET search_path = pg_catalog AS $$
    WITH expired AS (
        SELECT job_id FROM public.trx_report_jobs
        WHERE status = 'RUNNING' AND lease_until < statement_timestamp() AND attempts >= 3
        ORDER BY lease_until LIMIT 32 FOR UPDATE SKIP LOCKED
    ), failed AS (
        UPDATE public.trx_report_jobs j SET status = 'FAILED', completed_at = statement_timestamp(),
            error_message = 'attempts_exhausted', lease_id = NULL, lease_until = NULL
        FROM expired WHERE j.job_id = expired.job_id
    ), next_job AS (
        SELECT job_id FROM public.trx_report_jobs
        WHERE status = 'QUEUED' OR (status = 'RUNNING' AND attempts < 3 AND lease_until < statement_timestamp())
        ORDER BY created_at, job_id LIMIT 1 FOR UPDATE SKIP LOCKED
    ), claimed AS (
        UPDATE public.trx_report_jobs j SET status = 'RUNNING', lease_id = gen_random_uuid(),
            lease_until = statement_timestamp() + interval '5 minutes', attempts = attempts + 1
        FROM next_job WHERE j.job_id = next_job.job_id
        RETURNING j.*
    )
    SELECT to_jsonb(j) || jsonb_build_object('code', t.code, 'name', t.name, 'format_type', t.format_type)
    FROM claimed j JOIN public.dat_report_templates t USING (company_id, template_id);
$$;

INSERT INTO public.dat_module (code, name) VALUES ('RP', 'Reporting & Analytics') ON CONFLICT (code) DO NOTHING;
INSERT INTO public.dat_sub_module (module_id, sub_code, sub_name, route_path)
SELECT id, 'RP01', 'Reporting & Analytics', '/reports' FROM public.dat_module WHERE code = 'RP'
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_export)
SELECT r.id, s.sub_module_id, true, true, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE s.sub_code = 'RP01' AND ((r.company_id IS NULL AND r.code = 'SUPER_ADMIN')
    OR (r.company_id IS NOT NULL AND r.code = 'ROLE_SUPER_ADMIN'))
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

REVOKE ALL ON FUNCTION public.reporting_seed_templates(uuid), public.reporting_seed_new_company(),
    public.reporting_claim_job(), public.reporting_enqueue_job(uuid, uuid, uuid, date, date) FROM PUBLIC;
REVOKE ALL ON PROCEDURE public.aggregate_daily_summary(date), public.reporting_refresh_due() FROM PUBLIC;

CREATE FUNCTION public.reporting_grant_runtime() RETURNS void
LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT ON public.dat_report_templates, public.trx_report_jobs,
            public.trx_report_summaries_daily, public.trx_report_summaries_monthly TO omnisight_user;
        GRANT INSERT (company_id, template_id, requested_by_user_id, from_date, to_date) ON public.trx_report_jobs TO omnisight_user;
        GRANT UPDATE (status, file_path, file_size_bytes, error_message, completed_at, lease_id, lease_until)
            ON public.trx_report_jobs TO omnisight_user;
        GRANT EXECUTE ON FUNCTION public.reporting_claim_job(),
            public.reporting_enqueue_job(uuid, uuid, uuid, date, date) TO omnisight_user;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.reporting_grant_runtime() FROM PUBLIC;

-- 19. Role, hak akses, dan fungsi grant aplikasi

CREATE ROLE omnisight_user LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
CREATE ROLE omnisight_maintenance NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;

DO $$
BEGIN
    EXECUTE format('REVOKE CONNECT, TEMPORARY ON DATABASE %I FROM PUBLIC', current_database());
    EXECUTE format('GRANT CONNECT ON DATABASE %I TO omnisight_user, omnisight_maintenance', current_database());
END;
$$;

-- Penjadwal hanya dapat menjalankan pemeliharaan dengan parameter yang tetap.
CREATE PROCEDURE public.run_database_maintenance()
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    DELETE FROM public.trx_auth_session WHERE expires_at <= now();
    DELETE FROM public.trx_platform_auth_session WHERE expires_at <= now();
    PERFORM public.rotate_audit_partitions();
    PERFORM public.fn_refresh_pending_summaries(20);
    CALL public.reporting_refresh_due();
END;
$$;
REVOKE ALL ON PROCEDURE public.run_database_maintenance() FROM PUBLIC;
GRANT EXECUTE ON PROCEDURE public.run_database_maintenance() TO omnisight_maintenance;

GRANT SELECT (id, hris_url) ON public.dat_company TO omnisight_user;
GRANT SELECT (id, username, local_password_hash, mfa_secret_encrypted, mfa_last_step),
      UPDATE (mfa_last_step) ON public.dat_user TO omnisight_user;
GRANT SELECT ON public.trx_user_company_access TO omnisight_user;
GRANT SELECT (id, company_id, code) ON public.dat_role TO omnisight_user;
GRANT SELECT (user_id, company_id, role_id) ON public.trx_user_role TO omnisight_user;
GRANT SELECT (user_id, status, is_platform_root) ON public.dat_user TO omnisight_user;
GRANT SELECT, INSERT, UPDATE (password_hash, updated_at)
    ON public.trx_user_hris_recovery TO omnisight_user;
GRANT SELECT (role_id, role_code, role_name, description) ON public.dat_role TO omnisight_user;
GRANT SELECT ON public.dat_module, public.dat_sub_module, public.trx_role_permission,
    public.trx_user_area_access TO omnisight_user;
GRANT SELECT (user_id, company_id, role_id, granted_at, is_active)
    ON public.trx_user_company_role TO omnisight_user;
GRANT SELECT, INSERT, UPDATE, DELETE ON public.trx_auth_session TO omnisight_user;
GRANT INSERT ON public.log_activity, public.log_hris_auth TO omnisight_user;
GRANT SELECT, INSERT, DELETE ON public.trx_telemetry_nonce TO omnisight_user;
GRANT SELECT, INSERT, UPDATE ON public.trx_telemetry_latest TO omnisight_user;
GRANT SELECT (agent_id, company_id, status, last_seen_at), UPDATE (status, last_seen_at)
    ON public.dat_agent TO omnisight_user;
GRANT INSERT, SELECT (id, company_id, agent_id, received_at, payload)
    ON public.trx_agent_telemetry TO omnisight_user;
SELECT public.rbac_grant_runtime();
SELECT public.cmdb_grant_runtime();
SELECT public.settings_grant_runtime();
GRANT EXECUTE ON FUNCTION public.settings_list_companies(uuid, uuid, boolean) TO omnisight_user;
GRANT SELECT, INSERT ON public.dat_mcp_tools, public.log_mcp_invocations TO omnisight_user;
GRANT UPDATE (api_key_encrypted, is_active, rate_limit_per_min, lease_id, lease_until,
    circuit_open_until, consecutive_failures) ON public.dat_mcp_tools TO omnisight_user;
GRANT UPDATE (response_status, duration_ms) ON public.log_mcp_invocations TO omnisight_user;
SELECT public.nginx_grant_runtime();
SELECT public.monitoring_grant_runtime();
SELECT public.alert_grant_runtime();
SELECT public.siem_grant_runtime();
SELECT public.pam_grant_runtime();
SELECT public.pam_recording_grant_runtime();
SELECT public.audit_grant_runtime();
SELECT public.dms_grant_runtime();
SELECT public.financial_grant_runtime();
SELECT public.ticketing_grant_runtime();
SELECT public.reporting_grant_runtime();
