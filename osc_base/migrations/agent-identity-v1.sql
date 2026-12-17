-- Terapkan dalam satu transaksi pada volume yang sudah ada.
ALTER TABLE public.dat_server
    ADD CONSTRAINT dat_server_company_server_key UNIQUE (company_id, server_id);

ALTER TABLE public.dat_agent
    ADD COLUMN server_id uuid,
    ADD COLUMN credential_version uuid,
    ADD CONSTRAINT dat_agent_company_server_fkey FOREIGN KEY (company_id, server_id)
        REFERENCES public.dat_server (company_id, server_id),
    ADD CONSTRAINT dat_agent_credential_requires_server
        CHECK (credential_version IS NULL OR server_id IS NOT NULL);

CREATE INDEX dat_agent_company_server_idx ON public.dat_agent (company_id, server_id)
    WHERE server_id IS NOT NULL;

GRANT SELECT (server_id, credential_version) ON public.dat_agent TO omnisight_user;

CREATE FUNCTION public.change_agent_identity(
    actor uuid, tenant uuid, identity text, server uuid, version uuid, operation text
) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    IF actor IS NULL OR tenant IS NULL OR identity IS NULL OR identity !~ '^[A-Za-z0-9_-]{1,128}$'
        OR operation IS NULL OR operation NOT IN ('register', 'rotate', 'revoke')
        OR ((server IS NULL OR version IS NULL) AND operation <> 'revoke') THEN
        RAISE EXCEPTION 'Invalid agent identity operation' USING ERRCODE = '22023';
    END IF;

    IF NOT EXISTS (
        SELECT FROM public.trx_user_company_access access
        JOIN public.dat_user account ON account.id = access.user_id
        JOIN public.trx_user_company_role assignment
            ON (assignment.user_id, assignment.company_id) = (access.user_id, access.company_id)
        JOIN public.trx_role_permission permission ON permission.role_id = assignment.role_id
        JOIN public.dat_sub_module section ON section.sub_module_id = permission.sub_module_id
        WHERE access.user_id = actor AND access.company_id = tenant
          AND account.status = 'ACTIVE' AND assignment.is_active AND section.sub_code = 'MS01'
          AND CASE operation WHEN 'register' THEN permission.can_create
                             WHEN 'rotate' THEN permission.can_update
                             WHEN 'revoke' THEN permission.can_delete END
    ) THEN
        RAISE EXCEPTION 'Agent management permission required' USING ERRCODE = '42501';
    END IF;

    IF operation IN ('register', 'rotate') AND NOT EXISTS (
        SELECT FROM public.dat_server WHERE company_id = tenant AND server_id = server
    ) THEN
        RETURN false;
    END IF;

    IF operation = 'register' THEN
        INSERT INTO public.dat_agent (agent_id, company_id, server_id, credential_version)
        VALUES (identity, tenant, server, version);
    ELSIF operation = 'rotate' THEN
        UPDATE public.dat_agent
        SET server_id = server, credential_version = version
        WHERE company_id = tenant AND agent_id = identity
          AND (server_id IS NULL OR server_id = server);
    ELSE
        UPDATE public.dat_agent SET credential_version = NULL, status = 'OFFLINE'
        WHERE company_id = tenant AND agent_id = identity;
    END IF;

    IF NOT FOUND THEN
        RETURN false;
    END IF;

    INSERT INTO public.log_audit_trail (company_id, user_id, action_type, module_code, resource_id, new_state, http_status)
    VALUES (tenant, actor, 'AGENT_' || upper(operation), 'MS01', identity,
            CASE WHEN operation <> 'revoke' THEN jsonb_build_object('server_id', server) END,
            CASE operation WHEN 'register' THEN 201 WHEN 'rotate' THEN 200 ELSE 204 END);
    RETURN true;
END;
$$;

REVOKE ALL ON FUNCTION public.change_agent_identity(uuid, uuid, text, uuid, uuid, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.change_agent_identity(uuid, uuid, text, uuid, uuid, text) TO omnisight_user;
