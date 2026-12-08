BEGIN;

-- Gunakan tabel tenant yang sudah dirujuk autentikasi, RBAC, dan CMDB.
ALTER TABLE public.dat_company
    ADD COLUMN company_id uuid GENERATED ALWAYS AS (id) STORED NOT NULL UNIQUE,
    ADD COLUMN company_code varchar GENERATED ALWAYS AS (code) STORED NOT NULL UNIQUE,
    ADD COLUMN company_name varchar GENERATED ALWAYS AS (name) STORED NOT NULL,
    ADD COLUMN hris_link varchar GENERATED ALWAYS AS (hris_url) STORED,
    ADD COLUMN is_active boolean NOT NULL DEFAULT true,
    ADD COLUMN updated_at timestamptz NOT NULL DEFAULT now();

ALTER TABLE public.dat_area
    ALTER COLUMN area_code TYPE varchar,
    ALTER COLUMN area_name TYPE varchar,
    ALTER COLUMN area_id SET NOT NULL,
    ALTER COLUMN area_code SET NOT NULL,
    ALTER COLUMN area_name SET NOT NULL,
    ADD COLUMN is_active boolean NOT NULL DEFAULT true,
    ADD COLUMN created_at timestamptz NOT NULL DEFAULT now(),
    DROP CONSTRAINT dat_area_company_id_fkey,
    ADD CONSTRAINT dat_area_company_id_fkey FOREIGN KEY (company_id)
        REFERENCES public.dat_company (company_id);

-- Kode area unik di perusahaan pemiliknya, termasuk pada proyeksi baca Settings.
CREATE UNIQUE INDEX dat_area_company_area_code_idx ON public.dat_area (company_id, area_code);

CREATE TRIGGER settings_touch_company_updated_at BEFORE UPDATE ON public.dat_company
    FOR EACH ROW EXECUTE FUNCTION public.cmdb_touch_updated_at();

CREATE FUNCTION public.settings_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        RETURN;
    END IF;

    GRANT SELECT (company_id, company_code, company_name, hris_link, is_active, created_at, updated_at)
        ON public.dat_company TO omnisight_user;
    GRANT SELECT (area_id, company_id, area_code, area_name, is_active, created_at, updated_at)
        ON public.dat_area TO omnisight_user;
END;
$$;

REVOKE ALL ON FUNCTION public.settings_grant_runtime() FROM PUBLIC;
SELECT public.settings_grant_runtime();

COMMIT;
