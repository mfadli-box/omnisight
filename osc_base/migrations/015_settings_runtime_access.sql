BEGIN;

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

-- Migrasi akun bootstrap yang sudah memegang peran administrator lokal.
INSERT INTO public.trx_user_company_role (user_id, company_id, role_id)
SELECT a.user_id, a.company_id, platform.id
FROM public.trx_user_company_role a
JOIN public.dat_role legacy ON legacy.id = a.role_id AND legacy.company_id = a.company_id
JOIN public.dat_role platform ON platform.company_id IS NULL AND platform.code = 'SUPER_ADMIN'
WHERE a.user_id = '90000000-0000-4000-8000-000000000001'
  AND a.is_active AND legacy.code = 'ROLE_SUPER_ADMIN'
ON CONFLICT (user_id, company_id, role_id) DO NOTHING;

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

CREATE OR REPLACE FUNCTION public.settings_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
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

SELECT public.settings_grant_runtime();

COMMIT;
