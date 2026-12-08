BEGIN;

-- Metadata dan kredensial akun global hanya boleh berubah dari perusahaan tunggalnya.
CREATE OR REPLACE FUNCTION public.rbac_update_user_profile(target uuid, patch jsonb)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    company uuid := NULLIF(current_setting('omnisight.company_id', true), '')::uuid;
BEGIN
    PERFORM u.id FROM public.dat_user u
    WHERE u.id = target AND (u.primary_company_id IS NULL OR u.primary_company_id = company)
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
        backup_password_hash = COALESCE(patch->>'password_hash', u.backup_password_hash),
        is_hris_user = COALESCE((patch->>'is_hris_user')::boolean, u.is_hris_user),
        primary_company_id = CASE WHEN patch ? 'primary_company_id' THEN (patch->>'primary_company_id')::uuid ELSE u.primary_company_id END,
        primary_area_id = CASE WHEN patch ? 'primary_area_id' THEN (patch->>'primary_area_id')::uuid ELSE u.primary_area_id END,
        status = COALESCE(patch->>'status', u.status)
    WHERE u.id = target;

    IF patch ?| ARRAY['username', 'password_hash', 'is_hris_user', 'status'] THEN
        DELETE FROM public.trx_auth_session WHERE user_id = target AND company_id = company;
    END IF;
END;
$$;
REVOKE ALL ON FUNCTION public.rbac_update_user_profile(uuid, jsonb) FROM PUBLIC;

CREATE OR REPLACE FUNCTION public.rbac_grant_runtime()
RETURNS void LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        RETURN;
    END IF;
    GRANT SELECT (display_name, email, is_hris_user, mfa_enabled, primary_company_id, primary_area_id, created_at),
        INSERT (username, display_name, email, backup_password_hash, is_hris_user, primary_company_id, primary_area_id, status)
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
SELECT public.rbac_grant_runtime();

COMMIT;
