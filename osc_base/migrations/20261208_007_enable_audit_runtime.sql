BEGIN;

ALTER TABLE public.log_audit_trail
    ADD COLUMN http_status smallint CHECK (http_status BETWEEN 100 AND 599);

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
SELECT public.audit_grant_runtime();

COMMIT;
