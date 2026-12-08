BEGIN;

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

DO $$
BEGIN
    IF EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        GRANT EXECUTE ON FUNCTION public.settings_list_companies(uuid, uuid, boolean) TO omnisight_user;
    END IF;
END;
$$;

COMMIT;
