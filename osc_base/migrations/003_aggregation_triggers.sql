BEGIN;

CREATE TABLE public.trx_summary_pending (
    company_id uuid NOT NULL REFERENCES public.dat_company (id) ON DELETE CASCADE,
    summary_date date NOT NULL,
    PRIMARY KEY (company_id, summary_date)
);

-- Fungsi ini hanya dipanggil trigger dengan kumpulan baris transisi.
CREATE FUNCTION public.fn_queue_summary_refresh() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        INSERT INTO public.trx_summary_pending (company_id, summary_date)
        SELECT DISTINCT c.id, (n.created_at AT TIME ZONE 'UTC')::date
        FROM new_rows n JOIN public.dat_company c ON c.id = n.company_id
        ORDER BY 1, 2 ON CONFLICT (company_id, summary_date) DO UPDATE
        SET summary_date = EXCLUDED.summary_date;
    ELSIF TG_OP = 'DELETE' THEN
        INSERT INTO public.trx_summary_pending (company_id, summary_date)
        SELECT DISTINCT c.id, (o.created_at AT TIME ZONE 'UTC')::date
        FROM old_rows o JOIN public.dat_company c ON c.id = o.company_id
        ORDER BY 1, 2 ON CONFLICT (company_id, summary_date) DO UPDATE
        SET summary_date = EXCLUDED.summary_date;
    ELSE
        INSERT INTO public.trx_summary_pending (company_id, summary_date)
        SELECT c.id, changed.summary_date
        FROM (
            SELECT company_id, (created_at AT TIME ZONE 'UTC')::date AS summary_date FROM old_rows
            UNION
            SELECT company_id, (created_at AT TIME ZONE 'UTC')::date FROM new_rows
        ) changed JOIN public.dat_company c ON c.id = changed.company_id
        ORDER BY 1, 2 ON CONFLICT (company_id, summary_date) DO UPDATE
        SET summary_date = EXCLUDED.summary_date;
    END IF;
    RETURN NULL;
END;
$$;
REVOKE ALL ON FUNCTION public.fn_queue_summary_refresh() FROM PUBLIC;

DO $$
DECLARE
    source_name text;
BEGIN
    FOREACH source_name IN ARRAY ARRAY['log_activity', 'log_system_event'] LOOP
        EXECUTE format('CREATE TRIGGER queue_summary_insert AFTER INSERT ON public.%I
            REFERENCING NEW TABLE AS new_rows FOR EACH STATEMENT
            EXECUTE FUNCTION public.fn_queue_summary_refresh()', source_name);
        EXECUTE format('CREATE TRIGGER queue_summary_update AFTER UPDATE ON public.%I
            REFERENCING OLD TABLE AS old_rows NEW TABLE AS new_rows FOR EACH STATEMENT
            EXECUTE FUNCTION public.fn_queue_summary_refresh()', source_name);
        EXECUTE format('CREATE TRIGGER queue_summary_delete AFTER DELETE ON public.%I
            REFERENCING OLD TABLE AS old_rows FOR EACH STATEMENT
            EXECUTE FUNCTION public.fn_queue_summary_refresh()', source_name);
    END LOOP;
END
$$;

CREATE FUNCTION public.fn_aggregate_daily_summary(p_company_id uuid, p_date date)
RETURNS void LANGUAGE plpgsql SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    day_start timestamptz;
    day_end timestamptz;
    month_start date;
    month_end date;
BEGIN
    IF p_company_id IS NULL OR p_date IS NULL OR NOT isfinite(p_date) THEN
        RAISE EXCEPTION 'company_id dan tanggal harus valid';
    END IF;

    day_start := p_date::timestamp AT TIME ZONE 'UTC';
    day_end := (p_date + 1)::timestamp AT TIME ZONE 'UTC';
    month_start := date_trunc('month', p_date::timestamp)::date;
    month_end := (month_start + interval '1 month')::date;
    PERFORM pg_advisory_xact_lock(hashtextextended(
        'omnisight.summary:' || p_company_id::text || ':' || month_start::text, 0));

    DELETE FROM public.trx_summary_daily
    WHERE company_id = p_company_id AND summary_date = p_date
      AND metric_code IN ('log.activity.count', 'log.system_event.count');

    INSERT INTO public.trx_summary_daily (company_id, area_id, summary_date, metric_code, metric_value)
    SELECT p_company_id, counts.area_id, p_date, counts.metric_code, counts.amount
    FROM (
        SELECT area_id, 'log.activity.count' AS metric_code, count(*) AS amount
        FROM public.log_activity
        WHERE company_id = p_company_id AND created_at >= day_start AND created_at < day_end
        GROUP BY GROUPING SETS ((area_id), ())
        HAVING count(*) > 0 AND (grouping(area_id) = 1 OR area_id IS NOT NULL)
        UNION ALL
        SELECT area_id, 'log.system_event.count', count(*)
        FROM public.log_system_event
        WHERE company_id = p_company_id AND created_at >= day_start AND created_at < day_end
        GROUP BY GROUPING SETS ((area_id), ())
        HAVING count(*) > 0 AND (grouping(area_id) = 1 OR area_id IS NOT NULL)
    ) counts;

    DELETE FROM public.trx_summary_monthly
    WHERE company_id = p_company_id AND summary_month = month_start
      AND metric_code IN ('log.activity.count', 'log.system_event.count');

    INSERT INTO public.trx_summary_monthly (company_id, area_id, summary_month, metric_code, metric_value)
    SELECT p_company_id, area_id, month_start, metric_code, sum(metric_value)
    FROM public.trx_summary_daily
    WHERE company_id = p_company_id AND summary_date >= month_start AND summary_date < month_end
      AND metric_code IN ('log.activity.count', 'log.system_event.count')
    GROUP BY area_id, metric_code;
END;
$$;
REVOKE ALL ON FUNCTION public.fn_aggregate_daily_summary(uuid, date) FROM PUBLIC;

CREATE FUNCTION public.fn_refresh_pending_summaries(p_limit integer DEFAULT 20)
RETURNS integer LANGUAGE plpgsql SET search_path = pg_catalog, pg_temp
AS $$
DECLARE
    pending record;
    refreshed integer := 0;
BEGIN
    IF p_limit IS NULL OR p_limit NOT BETWEEN 1 AND 100 THEN
        RAISE EXCEPTION 'Batas batch harus antara 1 dan 100';
    END IF;
    IF NOT pg_try_advisory_xact_lock(hashtextextended('omnisight.summary.worker', 0)) THEN
        RETURN 0;
    END IF;

    FOR pending IN
        SELECT company_id, summary_date FROM public.trx_summary_pending
        ORDER BY company_id, summary_date LIMIT p_limit FOR UPDATE SKIP LOCKED
    LOOP
        PERFORM public.fn_aggregate_daily_summary(pending.company_id, pending.summary_date);
        DELETE FROM public.trx_summary_pending
        WHERE company_id = pending.company_id AND summary_date = pending.summary_date;
        refreshed := refreshed + 1;
    END LOOP;
    RETURN refreshed;
END;
$$;
REVOKE ALL ON FUNCTION public.fn_refresh_pending_summaries(integer) FROM PUBLIC;

COMMIT;
