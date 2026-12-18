-- Salinan transaksi sebelum log sumber dirotasi atau melewati masa retensi.
CREATE TABLE public.trx_blacklist_pending (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company(id),
    occurred_at timestamptz NOT NULL DEFAULT now(),
    ip inet NOT NULL,
    action text NOT NULL CHECK (action IN ('BAN','UNBAN','EVENT')),
    reason text NOT NULL,
    evidence text NOT NULL,
    source_id uuid NOT NULL,
    expires_at timestamptz
);
CREATE INDEX blacklist_pending_time ON public.trx_blacklist_pending(company_id, occurred_at, id);
CREATE TABLE public.log_blacklist_archive (
    archive_id uuid PRIMARY KEY,
    company_id uuid NOT NULL REFERENCES public.dat_company(id),
    first_at timestamptz NOT NULL,
    last_at timestamptz NOT NULL,
    row_count integer NOT NULL CHECK (row_count BETWEEN 1 AND 5000),
    sha256 text NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    deleted_at timestamptz,
    deleted_by uuid
);
CREATE INDEX blacklist_files_time ON public.log_blacklist_archive(company_id, created_at DESC, archive_id) WHERE deleted_at IS NULL;
ALTER TABLE public.trx_blacklist_pending ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
ALTER TABLE public.log_blacklist_archive ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY blacklist_pending_tenant ON public.trx_blacklist_pending
    USING (company_id = NULLIF(current_setting('omnisight.company_id',true),'')::uuid);
CREATE POLICY blacklist_archive_tenant ON public.log_blacklist_archive
    USING (company_id = NULLIF(current_setting('omnisight.company_id',true),'')::uuid);
GRANT SELECT, INSERT, DELETE ON public.trx_blacklist_pending TO omnisight_user;
GRANT SELECT, INSERT, UPDATE (deleted_at, deleted_by) ON public.log_blacklist_archive TO omnisight_user;

CREATE FUNCTION public.capture_blacklist() RETURNS trigger LANGUAGE plpgsql SET search_path = pg_catalog AS $$
BEGIN
    IF TG_TABLE_NAME = 'dat_banned_ips' THEN
        INSERT INTO public.trx_blacklist_pending(company_id,ip,action,reason,evidence,source_id,expires_at)
        VALUES (NEW.company_id, NEW.ip_address, CASE WHEN NEW.is_active THEN 'BAN' ELSE 'UNBAN' END,
                NEW.reason, '', NEW.ban_id, NEW.jail_expires_at);
    ELSE
        INSERT INTO public.trx_blacklist_pending(company_id,occurred_at,ip,action,reason,evidence,source_id,expires_at)
        SELECT NEW.company_id, NEW.detected_at, NEW.source_ip, 'EVENT', NEW.attack_pattern,
               NEW.severity || ' ' || NEW.raw_log, NEW.event_id, b.jail_expires_at
        FROM public.dat_banned_ips b
        WHERE b.company_id = NEW.company_id AND b.ip_address = NEW.source_ip
          AND b.is_active AND NEW.detected_at >= b.banned_at AND NEW.detected_at < b.jail_expires_at;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER capture_ban AFTER INSERT OR UPDATE OF banned_at, is_active ON public.dat_banned_ips
    FOR EACH ROW EXECUTE FUNCTION public.capture_blacklist();
CREATE TRIGGER capture_blacklisted_event AFTER INSERT ON public.log_security_events
    FOR EACH ROW EXECUTE FUNCTION public.capture_blacklist();
