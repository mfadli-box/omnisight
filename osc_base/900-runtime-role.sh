#!/bin/sh
set -eu

# This file is sourced by the non-root PostgreSQL entrypoint on an empty volume.
OMNISIGHT_RUNTIME_PASSWORD="$(cat /run/secrets/db_password)" \
  psql -X -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" <<'SQL'
\getenv password OMNISIGHT_RUNTIME_PASSWORD
CREATE ROLE omnisight_user LOGIN NOSUPERUSER NOBYPASSRLS PASSWORD :'password';
\unset password
GRANT SELECT (id, hris_url) ON public.dat_company TO omnisight_user;
GRANT SELECT (id, username, backup_password_hash, mfa_secret_encrypted, mfa_last_step),
      UPDATE (mfa_last_step) ON public.dat_user TO omnisight_user;
GRANT SELECT ON public.trx_user_company_access TO omnisight_user;
GRANT SELECT (id, company_id, code) ON public.dat_role TO omnisight_user;
GRANT SELECT (user_id, company_id, role_id) ON public.trx_user_role TO omnisight_user;
GRANT SELECT (user_id, status) ON public.dat_user TO omnisight_user;
GRANT SELECT (role_id, role_code, role_name, description) ON public.dat_role TO omnisight_user;
GRANT SELECT ON public.dat_module, public.dat_sub_module, public.trx_role_permission,
    public.trx_user_area_access TO omnisight_user;
GRANT SELECT (user_id, company_id, role_id, granted_at, is_active)
    ON public.trx_user_company_role TO omnisight_user;
GRANT SELECT, INSERT, UPDATE, DELETE ON public.trx_auth_session TO omnisight_user;
GRANT INSERT ON public.log_activity, public.log_hris_auth TO omnisight_user;
GRANT SELECT, INSERT, DELETE ON public.trx_telemetry_nonce TO omnisight_user;
GRANT SELECT, INSERT, UPDATE ON public.trx_telemetry_latest TO omnisight_user;
GRANT SELECT (agent_id, company_id, status, last_seen_at), UPDATE (status, last_seen_at)
    ON public.dat_agent TO omnisight_user;
GRANT INSERT, SELECT (id, company_id, agent_id, received_at, payload)
    ON public.trx_agent_telemetry TO omnisight_user;
SELECT public.rbac_grant_runtime();
SELECT public.cmdb_grant_runtime();
SELECT public.settings_grant_runtime();
GRANT EXECUTE ON FUNCTION public.settings_list_companies(uuid, uuid, boolean) TO omnisight_user;
GRANT SELECT, INSERT ON public.mcp_tools, public.mcp_invocation_logs TO omnisight_user;
GRANT UPDATE (api_key_encrypted, is_active, rate_limit_per_min, lease_id, lease_until,
    circuit_open_until, consecutive_failures) ON public.mcp_tools TO omnisight_user;
GRANT UPDATE (response_status, duration_ms) ON public.mcp_invocation_logs TO omnisight_user;
SELECT public.nginx_grant_runtime();
SELECT public.audit_grant_runtime();
SQL
