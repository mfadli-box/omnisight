BEGIN;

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

ALTER TABLE public.dat_nginx_hosts ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.dat_nginx_hosts FORCE ROW LEVEL SECURITY;
ALTER TABLE public.dat_nginx_upstreams ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.dat_nginx_upstreams FORCE ROW LEVEL SECURITY;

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
SELECT public.nginx_grant_runtime();

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete)
SELECT r.id, s.sub_module_id, true, true, true, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE r.code = CASE WHEN r.company_id IS NULL THEN 'SUPER_ADMIN' ELSE 'ROLE_SUPER_ADMIN' END
  AND s.sub_code = 'NM01'
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

COMMIT;
