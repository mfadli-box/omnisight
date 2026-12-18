-- Satu publikasi eksplisit per monitor. Pencabutan menghapus slug lama.
CREATE TABLE public.dat_monitor_publication (
    company_id uuid NOT NULL,
    monitor_id uuid NOT NULL,
    slug uuid NOT NULL DEFAULT gen_random_uuid() UNIQUE,
    label text NOT NULL CHECK (char_length(btrim(label)) BETWEEN 1 AND 80 AND label !~ '[[:cntrl:]]'),
    PRIMARY KEY (company_id, monitor_id),
    FOREIGN KEY (company_id, monitor_id) REFERENCES public.dat_monitors(company_id, monitor_id) ON DELETE CASCADE
);
ALTER TABLE public.dat_monitor_publication ENABLE ROW LEVEL SECURITY, FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.dat_monitor_publication
    USING (company_id = nullif(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = nullif(current_setting('omnisight.company_id', true), '')::uuid);
GRANT SELECT, INSERT (company_id, monitor_id, label), UPDATE (label), DELETE
    ON public.dat_monitor_publication TO omnisight_user;

-- Akses lintas tenant untuk status publik. Tidak mengekspos target maupun identitas internal.
CREATE FUNCTION public.monitor_public_status(requested_slug uuid)
RETURNS TABLE(label text, status text)
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
    SELECT p.label,
        CASE WHEN c.checked_at IS NULL OR c.checked_at < now() - make_interval(secs => greatest(60, 3 * m.interval_sec))
            THEN 'UNKNOWN' WHEN c.is_up THEN 'UP' ELSE 'DOWN' END
    FROM public.dat_monitor_publication p
    JOIN public.dat_monitors m USING (company_id, monitor_id)
    LEFT JOIN LATERAL (
        SELECT checked_at, is_up FROM public.log_monitor_checks
        WHERE company_id=p.company_id AND monitor_id=p.monitor_id
        ORDER BY checked_at DESC, check_id DESC LIMIT 1
    ) c ON true
    WHERE p.slug=requested_slug AND m.is_active
$$;
REVOKE ALL ON FUNCTION public.monitor_public_status(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.monitor_public_status(uuid) TO omnisight_user;
