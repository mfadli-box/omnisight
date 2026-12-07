BEGIN;

ALTER TABLE public.dat_user
    ADD COLUMN mfa_secret_encrypted bytea,
    ADD COLUMN mfa_last_step bigint NOT NULL DEFAULT -1;

CREATE TABLE public.trx_auth_session (
    id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    user_id uuid NOT NULL,
    refresh_id uuid,
    mfa_attempts smallint NOT NULL DEFAULT 0 CHECK (mfa_attempts BETWEEN 0 AND 5),
    expires_at timestamptz NOT NULL,
    FOREIGN KEY (user_id, company_id)
        REFERENCES public.trx_user_company_access (user_id, company_id) ON DELETE CASCADE
);
CREATE INDEX trx_auth_session_company_user_idx ON public.trx_auth_session (company_id, user_id);
CREATE INDEX trx_auth_session_expiry_idx ON public.trx_auth_session (expires_at);
ALTER TABLE public.trx_auth_session ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.trx_auth_session FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.trx_auth_session
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

COMMIT;
