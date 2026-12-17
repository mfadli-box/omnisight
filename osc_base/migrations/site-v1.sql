-- Pencarian perusahaan menurut kode dan konteks frontend terautentikasi.
CREATE OR REPLACE FUNCTION public.site_company_by_code(company_code text)
RETURNS TABLE (id uuid)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
    SELECT c.id FROM public.dat_company c WHERE c.code = $1 AND c.is_active
$$;

CREATE OR REPLACE FUNCTION public.site_company_suggestions(search text)
RETURNS TABLE (code text, name text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
    SELECT c.code, c.name
    FROM public.dat_company c
    WHERE c.is_active AND char_length(btrim($1)) BETWEEN 1 AND 160 AND (
        lower(c.code) = lower(btrim($1))
        OR (char_length(btrim($1)) >= 2 AND (
            strpos(lower(c.code), lower(btrim($1))) > 0
            OR strpos(lower(c.name), lower(btrim($1))) > 0
        ))
    )
    ORDER BY (lower(c.code) = lower(btrim($1))) DESC, c.code
    LIMIT 12
$$;

CREATE OR REPLACE FUNCTION public.site_workspace(actor uuid, tenant uuid, session_id uuid)
RETURNS jsonb LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
    SELECT jsonb_build_object(
        'companies', COALESCE((
            SELECT jsonb_agg(jsonb_build_object('id', c.id, 'code', c.code, 'name', c.name) ORDER BY c.name, c.id)
            FROM public.trx_user_company_access m
            JOIN public.dat_company c ON c.id = m.company_id AND c.is_active
            WHERE m.user_id = actor
        ), '[]'::jsonb),
        'sections', COALESCE((
            SELECT jsonb_agg(DISTINCT sub.sub_code)
            FROM public.trx_user_company_role a
            JOIN public.trx_role_permission p ON p.role_id = a.role_id AND p.can_view
            JOIN public.dat_sub_module sub ON sub.sub_module_id = p.sub_module_id
            WHERE a.user_id = actor AND a.company_id = tenant AND a.is_active
        ), '[]'::jsonb)
    )
    FROM public.trx_auth_session s
    JOIN public.dat_user u ON u.id = s.user_id AND u.status = 'ACTIVE' AND NOT u.is_platform_root
    JOIN public.dat_company c ON c.id = s.company_id AND c.is_active
    WHERE s.id = session_id AND s.company_id = tenant AND s.user_id = actor
      AND s.refresh_id IS NOT NULL AND s.expires_at > now()
$$;

REVOKE ALL ON FUNCTION public.site_company_by_code(text), public.site_company_suggestions(text), public.site_workspace(uuid, uuid, uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.site_company_by_code(text), public.site_company_suggestions(text), public.site_workspace(uuid, uuid, uuid) TO omnisight_user;
