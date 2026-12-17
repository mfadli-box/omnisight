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

-- Ganti tipe hasil lama agar formulir edit dapat memuat URL HRIS saat ini.
DROP FUNCTION IF EXISTS public.platform_companies(uuid,uuid,uuid);
CREATE FUNCTION public.platform_companies(actor uuid, session_id uuid, token_id uuid)
RETURNS TABLE (company_id uuid, code text, name text, is_active boolean, hris_url text)
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM public.platform_company_session(actor, session_id, token_id);
    RETURN QUERY SELECT c.id, c.code, c.name, c.is_active, c.hris_url FROM public.dat_company c ORDER BY c.code;
END
$$;

CREATE OR REPLACE FUNCTION public.platform_new_tenant_account(
    target_company uuid, admin_username text, admin_name text, admin_hash text, tenant_role_code text
) RETURNS uuid LANGUAGE plpgsql SET search_path = pg_catalog AS $$
DECLARE
    new_admin uuid;
BEGIN
    INSERT INTO public.dat_user (username, display_name, local_password_hash)
    VALUES (admin_username, admin_name, admin_hash) RETURNING id INTO new_admin;
    INSERT INTO public.trx_user_company_access (user_id, company_id) VALUES (new_admin, target_company);
    INSERT INTO public.trx_user_company_role (user_id, company_id, role_id)
    VALUES (new_admin, target_company,
            (SELECT id FROM public.dat_role WHERE company_id IS NULL AND code = tenant_role_code));
    RETURN new_admin;
END
$$;

CREATE OR REPLACE FUNCTION public.platform_create_company(
    actor uuid, session_id uuid, token_id uuid,
    company_code text, company_name text, company_hris text,
    admin_username text, admin_name text, admin_hash text
) RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    new_company uuid;
BEGIN
    PERFORM public.platform_company_session(actor, session_id, token_id);
    INSERT INTO public.dat_company (code, name, hris_url) VALUES (company_code, company_name, company_hris)
    RETURNING id INTO new_company;
    PERFORM public.platform_new_tenant_account(new_company, admin_username, admin_name, admin_hash, 'CA');
    INSERT INTO public.log_audit_trail (user_id, action_type, module_code, resource_id)
    VALUES (actor, 'platform.company.create', 'SM', new_company::text);
    RETURN new_company;
END
$$;

CREATE OR REPLACE FUNCTION public.platform_create_tenant_super_admin(
    actor uuid, session_id uuid, token_id uuid, target_company uuid,
    admin_username text, admin_name text, admin_hash text
) RETURNS uuid LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    new_admin uuid;
BEGIN
    PERFORM public.platform_company_session(actor, session_id, token_id);
    PERFORM FROM public.dat_company WHERE id = target_company FOR KEY SHARE;
    IF NOT FOUND THEN RETURN NULL; END IF;

    new_admin := public.platform_new_tenant_account(target_company, admin_username, admin_name, admin_hash, 'SA');
    INSERT INTO public.log_audit_trail (user_id, action_type, module_code, resource_id, new_state)
    VALUES (actor, 'platform.tenant_super_admin.create', 'SM', new_admin::text,
            jsonb_build_object('company_id', target_company, 'role_code', 'SA'));
    RETURN new_admin;
END
$$;

CREATE OR REPLACE FUNCTION public.platform_update_company(
    actor uuid, session_id uuid, token_id uuid, target_company uuid,
    new_code text, new_name text, new_hris text, set_hris boolean, new_active boolean
) RETURNS boolean LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM public.platform_company_session(actor, session_id, token_id);
    UPDATE public.dat_company c
    SET code = COALESCE(new_code, c.code),
        name = COALESCE(new_name, c.name),
        hris_url = CASE WHEN set_hris THEN new_hris ELSE c.hris_url END,
        is_active = COALESCE(new_active, c.is_active)
    WHERE c.id = target_company;
    IF NOT FOUND THEN RETURN false; END IF;

    INSERT INTO public.log_audit_trail (user_id, action_type, module_code, resource_id)
    VALUES (actor, 'platform.company.update', 'SM', target_company::text);
    RETURN true;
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
REVOKE ALL ON FUNCTION public.platform_new_tenant_account(uuid,text,text,text,text) FROM PUBLIC;
REVOKE ALL ON FUNCTION public.platform_login_account(),
    public.platform_login_finish(uuid,text,bytea,bigint,uuid,uuid),
    public.platform_companies(uuid,uuid,uuid),
    public.platform_create_company(uuid,uuid,uuid,text,text,text,text,text,text),
    public.platform_create_tenant_super_admin(uuid,uuid,uuid,uuid,text,text,text),
    public.platform_update_company(uuid,uuid,uuid,uuid,text,text,text,boolean,boolean),
    public.platform_logout(uuid,uuid,uuid) FROM PUBLIC;
GRANT USAGE ON SCHEMA public TO omnisight_platform;
GRANT EXECUTE ON FUNCTION public.platform_login_account(),
    public.platform_login_finish(uuid,text,bytea,bigint,uuid,uuid),
    public.platform_companies(uuid,uuid,uuid),
    public.platform_create_company(uuid,uuid,uuid,text,text,text,text,text,text),
    public.platform_create_tenant_super_admin(uuid,uuid,uuid,uuid,text,text,text),
    public.platform_update_company(uuid,uuid,uuid,uuid,text,text,text,boolean,boolean),
    public.platform_logout(uuid,uuid,uuid) TO omnisight_platform;
