-- Kompatibilitas REST untuk volume V1 lama dan jalur administrator platform.
ALTER TABLE public.trx_auth_session ADD COLUMN IF NOT EXISTS pending_hris_hash text;

-- Role koneksi baru tetap NOLOGIN hingga diaktifkan operator.
DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_platform') THEN
        CREATE ROLE omnisight_platform NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT;
    END IF;
    EXECUTE format('GRANT CONNECT ON DATABASE %I TO omnisight_platform', current_database());
END
$$;

CREATE OR REPLACE FUNCTION public.platform_login_account()
RETURNS TABLE (user_id uuid, password_hash text, encrypted_mfa bytea)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
    SELECT u.id, u.local_password_hash, u.mfa_secret_encrypted
    FROM public.dat_user u WHERE u.is_platform_root AND u.status = 'ACTIVE'
$$;

CREATE OR REPLACE FUNCTION public.platform_login_finish(
    actor uuid, previous_hash text, encrypted_mfa bytea, totp_step bigint,
    session_id uuid, token_id uuid
) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    UPDATE public.dat_user
    SET mfa_last_step = totp_step
    WHERE id = actor AND is_platform_root AND status = 'ACTIVE'
      AND local_password_hash = previous_hash AND mfa_secret_encrypted = encrypted_mfa
      AND mfa_last_step < totp_step;
    IF NOT FOUND THEN RETURN false; END IF;
    DELETE FROM public.trx_platform_auth_session WHERE expires_at <= now();
    INSERT INTO public.trx_platform_auth_session
        (id, user_id, refresh_id, mfa_verified_at, expires_at)
    VALUES (session_id, actor, token_id, now(), now() + interval '10 minutes');
    INSERT INTO public.log_audit_trail (user_id, action_type, module_code, resource_id)
    VALUES (actor, 'platform.login', 'SM', session_id::text);
    RETURN true;
END
$$;

CREATE OR REPLACE FUNCTION public.platform_company_session(actor uuid, session_id uuid, token_id uuid)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM FROM public.dat_user
    WHERE id = actor AND is_platform_root AND status = 'ACTIVE' FOR SHARE;
    IF NOT FOUND THEN RAISE insufficient_privilege; END IF;
    PERFORM FROM public.trx_platform_auth_session
    WHERE id = session_id AND user_id = actor AND refresh_id = token_id
      AND expires_at > now() FOR SHARE;
    IF NOT FOUND THEN RAISE insufficient_privilege; END IF;
END
$$;

CREATE OR REPLACE FUNCTION public.platform_companies(actor uuid, session_id uuid, token_id uuid)
RETURNS TABLE (company_id uuid, code text, name text, is_active boolean)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM public.platform_company_session(actor, session_id, token_id);
    RETURN QUERY SELECT c.id, c.code, c.name, c.is_active FROM public.dat_company c ORDER BY c.code;
END
$$;

CREATE OR REPLACE FUNCTION public.platform_create_company(
    actor uuid, session_id uuid, token_id uuid,
    company_code text, company_name text, company_hris text,
    admin_username text, admin_name text, admin_hash text
) RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    new_company uuid;
    new_admin uuid;
BEGIN
    PERFORM public.platform_company_session(actor, session_id, token_id);
    INSERT INTO public.dat_company (code, name, hris_url) VALUES (company_code, company_name, company_hris)
    RETURNING id INTO new_company;
    INSERT INTO public.dat_user (username, display_name, local_password_hash)
    VALUES (admin_username, admin_name, admin_hash) RETURNING id INTO new_admin;
    INSERT INTO public.trx_user_company_access (user_id, company_id) VALUES (new_admin, new_company);
    INSERT INTO public.trx_user_company_role (user_id, company_id, role_id)
    VALUES (new_admin, new_company,
            (SELECT id FROM public.dat_role WHERE company_id IS NULL AND code = 'COMPANY_ADMIN'));
    INSERT INTO public.log_audit_trail (user_id, action_type, module_code, resource_id)
    VALUES (actor, 'platform.company.create', 'SM', new_company::text);
    RETURN new_company;
END
$$;

CREATE OR REPLACE FUNCTION public.platform_logout(actor uuid, session_id uuid, token_id uuid)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    DELETE FROM public.trx_platform_auth_session
    WHERE id = session_id AND user_id = actor AND refresh_id = token_id;
    IF FOUND THEN
        INSERT INTO public.log_audit_trail (user_id, action_type, module_code, resource_id)
        VALUES (actor, 'platform.logout', 'SM', session_id::text);
    END IF;
END
$$;

REVOKE ALL ON FUNCTION public.platform_company_session(uuid,uuid,uuid) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.platform_login_account(),
    public.platform_login_finish(uuid,text,bytea,bigint,uuid,uuid),
    public.platform_companies(uuid,uuid,uuid),
    public.platform_create_company(uuid,uuid,uuid,text,text,text,text,text,text),
    public.platform_logout(uuid,uuid,uuid) FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO omnisight_platform;
GRANT EXECUTE ON FUNCTION public.platform_login_account(),
    public.platform_login_finish(uuid,text,bytea,bigint,uuid,uuid),
    public.platform_companies(uuid,uuid,uuid),
    public.platform_create_company(uuid,uuid,uuid,text,text,text,text,text,text),
    public.platform_logout(uuid,uuid,uuid) TO omnisight_platform;
