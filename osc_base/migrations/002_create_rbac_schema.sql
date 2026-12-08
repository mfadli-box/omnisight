BEGIN;

-- Pertahankan kolom penulisan yang dipakai autentikasi dan provisioning lama.
ALTER TABLE public.dat_user
    ADD COLUMN user_id uuid GENERATED ALWAYS AS (id) STORED UNIQUE,
    ADD COLUMN email text,
    ADD COLUMN password_hash text GENERATED ALWAYS AS (backup_password_hash) STORED,
    ADD COLUMN is_hris_user boolean NOT NULL DEFAULT false,
    ADD COLUMN mfa_enabled boolean GENERATED ALWAYS AS (mfa_secret_encrypted IS NOT NULL) STORED,
    ADD COLUMN mfa_secret bytea GENERATED ALWAYS AS (mfa_secret_encrypted) STORED,
    ADD COLUMN primary_company_id uuid REFERENCES public.dat_company (id),
    ADD COLUMN primary_area_id uuid,
    ADD COLUMN status text NOT NULL DEFAULT 'ACTIVE',
    ADD CONSTRAINT dat_user_id_v4_check CHECK (
        substr(id::text, 15, 1) = '4' AND substr(id::text, 20, 1) IN ('8', '9', 'a', 'b')
    ),
    ADD CONSTRAINT dat_user_status_check CHECK (status IN ('ACTIVE', 'INACTIVE', 'SUSPENDED')),
    ADD CONSTRAINT dat_user_hris_placement_check CHECK (NOT is_hris_user OR primary_company_id IS NOT NULL),
    ADD CONSTRAINT dat_user_primary_area_fkey FOREIGN KEY (primary_company_id, primary_area_id)
        REFERENCES public.dat_area (company_id, id) MATCH FULL;

CREATE INDEX dat_user_primary_placement_idx ON public.dat_user (primary_company_id, primary_area_id)
    WHERE primary_company_id IS NOT NULL;

ALTER TABLE public.dat_module
    ADD COLUMN module_id uuid GENERATED ALWAYS AS (id) STORED UNIQUE,
    ADD COLUMN module_code text GENERATED ALWAYS AS (code) STORED,
    ADD COLUMN module_name text GENERATED ALWAYS AS (name) STORED,
    ADD COLUMN icon text,
    ADD COLUMN sort_order integer NOT NULL DEFAULT 0;

ALTER TABLE public.dat_submodule RENAME TO dat_sub_module;
ALTER TABLE public.dat_sub_module RENAME COLUMN id TO sub_module_id;
ALTER TABLE public.dat_sub_module RENAME COLUMN code TO sub_code;
ALTER TABLE public.dat_sub_module RENAME COLUMN name TO sub_name;
ALTER TABLE public.dat_sub_module
    ADD COLUMN route_path text CHECK (route_path ~ '^(/[A-Za-z0-9_-]+)*/?$' AND route_path <> ''),
    ADD CONSTRAINT dat_sub_module_sub_code_key UNIQUE (sub_code);

CREATE VIEW public.dat_submodule WITH (security_invoker = true) AS
    SELECT sub_module_id AS id, module_id, sub_code AS code, sub_name AS name
    FROM public.dat_sub_module;

ALTER TABLE public.dat_role
    ALTER COLUMN company_id DROP NOT NULL,
    ADD COLUMN role_id uuid GENERATED ALWAYS AS (id) STORED UNIQUE,
    ADD COLUMN role_code varchar GENERATED ALWAYS AS (code) STORED,
    ADD COLUMN role_name text GENERATED ALWAYS AS (name) STORED,
    ADD COLUMN description text;

CREATE UNIQUE INDEX dat_role_global_code_key ON public.dat_role (code) WHERE company_id IS NULL;

CREATE POLICY global_role_read ON public.dat_role FOR SELECT USING (
    company_id IS NULL AND NULLIF(current_setting('omnisight.company_id', true), '') IS NOT NULL
);

ALTER TABLE public.trx_user_role RENAME TO trx_user_company_role;
ALTER TABLE public.trx_user_company_role
    DROP CONSTRAINT trx_user_role_company_id_role_id_fkey,
    ADD COLUMN is_active boolean NOT NULL DEFAULT true,
    ADD CONSTRAINT trx_user_company_role_role_fkey FOREIGN KEY (role_id) REFERENCES public.dat_role (id);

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

CREATE INDEX trx_user_company_role_active_idx
    ON public.trx_user_company_role (user_id, company_id) INCLUDE (role_id) WHERE is_active;
CREATE INDEX trx_user_company_role_role_idx ON public.trx_user_company_role (role_id);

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
ALTER TABLE public.trx_user_area_access ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.trx_user_area_access FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_user_area_access USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND (NULLIF(current_setting('omnisight.area_id', true), '')::uuid IS NULL
         OR area_id = NULLIF(current_setting('omnisight.area_id', true), '')::uuid)
);

-- Simpan grant lama, termasuk aksi di luar lima aksi matriks, sebagai riwayat.
ALTER TABLE public.trx_role_permission RENAME TO trx_role_permission_legacy;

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

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
SELECT legacy.role_id, p.submodule_id,
       bool_or(p.code = s.sub_code || '.READ'),
       bool_or(p.code = s.sub_code || '.CREATE'),
       bool_or(p.code = s.sub_code || '.UPDATE'),
       bool_or(p.code = s.sub_code || '.DELETE'),
       bool_or(p.code = s.sub_code || '.EXPORT')
FROM public.trx_role_permission_legacy legacy
JOIN public.dat_permission p ON p.id = legacy.permission_id
JOIN public.dat_sub_module s ON s.sub_module_id = p.submodule_id
GROUP BY legacy.role_id, p.submodule_id;

ALTER TABLE public.trx_role_permission ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.trx_role_permission FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_role_permission USING (
    EXISTS (SELECT FROM public.dat_role r WHERE r.id = trx_role_permission.role_id
            AND r.company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
);
CREATE POLICY global_role_read ON public.trx_role_permission FOR SELECT USING (
    NULLIF(current_setting('omnisight.company_id', true), '') IS NOT NULL
    AND EXISTS (SELECT FROM public.dat_role r WHERE r.id = trx_role_permission.role_id AND r.company_id IS NULL)
);

DO $$
BEGIN
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        GRANT SELECT (user_id, status) ON public.dat_user TO omnisight_user;
        GRANT SELECT (role_id, role_code, role_name, description) ON public.dat_role TO omnisight_user;
        GRANT SELECT ON public.dat_module, public.dat_sub_module, public.trx_role_permission,
            public.trx_user_area_access TO omnisight_user;
        GRANT SELECT (user_id, company_id, role_id, granted_at, is_active)
            ON public.trx_user_company_role TO omnisight_user;
        GRANT SELECT (user_id, company_id, role_id) ON public.trx_user_role TO omnisight_user;
    END IF;
END;
$$;

COMMIT;
