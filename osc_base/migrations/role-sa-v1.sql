-- Terapkan dengan psql --single-transaction -v ON_ERROR_STOP=1 pada volume lama.
ALTER TABLE public.trx_user_company_role ADD COLUMN IF NOT EXISTS platform_scope boolean NOT NULL DEFAULT false;
GRANT SELECT (platform_scope) ON public.trx_user_company_role TO omnisight_user;

LOCK TABLE public.dat_role, public.trx_user_company_role IN SHARE ROW EXCLUSIVE MODE;

DO $$
DECLARE
    sa_role uuid;
    ca_role uuid;
BEGIN
    SELECT id INTO sa_role FROM public.dat_role WHERE company_id IS NULL AND code = 'SUPER_ADMIN';
    SELECT id INTO ca_role FROM public.dat_role WHERE company_id IS NULL AND code = 'COMPANY_ADMIN';
    IF sa_role IS NULL AND ca_role IS NULL
       AND (SELECT count(*) FROM public.dat_role WHERE company_id IS NULL AND code IN ('SA', 'CA')) = 2 THEN
        RETURN;
    END IF;
    IF sa_role IS NULL OR ca_role IS NULL THEN
        RAISE EXCEPTION 'Migrasi memerlukan role global SUPER_ADMIN dan COMPANY_ADMIN';
    END IF;

    UPDATE public.trx_user_company_role SET platform_scope = true WHERE role_id = sa_role;
    DELETE FROM public.trx_user_company_role WHERE role_id NOT IN (sa_role, ca_role);
    DELETE FROM public.dat_role WHERE id NOT IN (sa_role, ca_role);
    UPDATE public.dat_role SET code = 'SA' WHERE id = sa_role;
    UPDATE public.dat_role SET code = 'CA' WHERE id = ca_role;
END;
$$;

CREATE OR REPLACE FUNCTION public.settings_company_access(actor uuid, session_id uuid, action_code text)
RETURNS boolean LANGUAGE plpgsql STABLE SET search_path = pg_catalog AS $$
DECLARE
    scope_id uuid := NULLIF(current_setting('omnisight.company_id', true), '')::uuid;
    platform boolean;
BEGIN
    SELECT bool_or(a.platform_scope AND r.company_id IS NULL AND r.code = 'SA') INTO platform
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

CREATE OR REPLACE FUNCTION public.settings_write_company(actor uuid, session_id uuid, target uuid, patch jsonb)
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
        INSERT INTO public.trx_user_company_role (user_id, company_id, role_id, platform_scope)
        VALUES (actor, target_id, (SELECT id FROM public.dat_role WHERE company_id IS NULL AND code = 'SA'), true);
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
