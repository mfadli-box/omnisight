BEGIN;

CREATE TABLE public.mcp_tools (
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

CREATE TABLE public.mcp_invocation_logs (
    log_id uuid PRIMARY KEY,
    company_id uuid NOT NULL,
    tool_id uuid NOT NULL,
    user_id uuid NOT NULL REFERENCES public.dat_user (id),
    request_payload jsonb NOT NULL DEFAULT '{"name":"health_check"}',
    response_status integer CHECK (response_status BETWEEN 100 AND 599),
    duration_ms integer CHECK (duration_ms >= 0),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    FOREIGN KEY (company_id, tool_id) REFERENCES public.mcp_tools (company_id, tool_id),
    CHECK (request_payload = '{"name":"health_check"}'::jsonb),
    CHECK ((response_status IS NULL) = (duration_ms IS NULL))
);

CREATE INDEX mcp_invocation_logs_quota_idx
    ON public.mcp_invocation_logs (company_id, tool_id, created_at DESC);
CREATE INDEX mcp_invocation_logs_recent_idx
    ON public.mcp_invocation_logs (company_id, created_at DESC, log_id DESC);

ALTER TABLE public.mcp_tools ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.mcp_tools FORCE ROW LEVEL SECURITY;
ALTER TABLE public.mcp_invocation_logs ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.mcp_invocation_logs FORCE ROW LEVEL SECURITY;

CREATE POLICY mcp_tools_company ON public.mcp_tools
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);
CREATE POLICY mcp_logs_company ON public.mcp_invocation_logs
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

DO $$
BEGIN
    IF to_regrole('omnisight_user') IS NOT NULL THEN
        GRANT SELECT, INSERT ON public.mcp_tools, public.mcp_invocation_logs TO omnisight_user;
        GRANT UPDATE (api_key_encrypted, is_active, rate_limit_per_min, lease_id, lease_until,
            circuit_open_until, consecutive_failures) ON public.mcp_tools TO omnisight_user;
        GRANT UPDATE (response_status, duration_ms) ON public.mcp_invocation_logs TO omnisight_user;
    END IF;
END;
$$;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update)
SELECT r.id, s.sub_module_id, true, true, true
FROM public.dat_role r CROSS JOIN public.dat_sub_module s
WHERE r.code = CASE WHEN r.company_id IS NULL THEN 'SUPER_ADMIN' ELSE 'ROLE_SUPER_ADMIN' END
  AND s.sub_code = 'GW01'
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

COMMIT;
