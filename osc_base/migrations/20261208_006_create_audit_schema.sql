BEGIN;

CREATE TABLE public.log_audit_trail (
    log_id uuid NOT NULL DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    user_id uuid REFERENCES public.dat_user (id),
    action_type varchar NOT NULL,
    module_code varchar NOT NULL,
    resource_id varchar NOT NULL,
    old_state jsonb,
    new_state jsonb,
    ip_address inet,
    user_agent text,
    duration_ms integer CHECK (duration_ms >= 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (log_id, created_at)
) PARTITION BY RANGE (created_at);

CREATE INDEX log_audit_trail_company_time_idx
    ON public.log_audit_trail (company_id, created_at DESC);
CREATE INDEX log_audit_trail_user_time_idx
    ON public.log_audit_trail (user_id, created_at DESC);
CREATE INDEX log_audit_trail_module_time_idx
    ON public.log_audit_trail (module_code, created_at DESC);

REVOKE ALL ON public.log_audit_trail FROM PUBLIC;
ALTER TABLE public.log_audit_trail ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.log_audit_trail FORCE ROW LEVEL SECURITY;
CREATE POLICY tenant_scope ON public.log_audit_trail
    USING (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid)
    WITH CHECK (company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid);

CREATE FUNCTION public.reject_audit_trail_mutation()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'Audit trail records are immutable and cannot be updated or deleted'
        USING ERRCODE = 'P0001';
END;
$$;
REVOKE ALL ON FUNCTION public.reject_audit_trail_mutation() FROM PUBLIC;

CREATE TRIGGER trg_audit_log_immutability
    BEFORE UPDATE OR DELETE ON public.log_audit_trail
    FOR EACH ROW EXECUTE FUNCTION public.reject_audit_trail_mutation();
ALTER TABLE public.log_audit_trail ENABLE ALWAYS TRIGGER trg_audit_log_immutability;

-- Trigger tingkat pernyataan juga menolak operasi yang tidak cocok dengan baris mana pun.
CREATE TRIGGER trg_audit_log_immutability_statement
    BEFORE UPDATE OR DELETE OR TRUNCATE ON public.log_audit_trail
    FOR EACH STATEMENT EXECUTE FUNCTION public.reject_audit_trail_mutation();
ALTER TABLE public.log_audit_trail ENABLE ALWAYS TRIGGER trg_audit_log_immutability_statement;

CREATE FUNCTION public.create_monthly_audit_partition(target_date date)
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
SET TimeZone = 'UTC'
AS $$
DECLARE
    month_start timestamp;
    next_month_start timestamp;
    partition_name text;
BEGIN
    IF target_date IS NULL OR NOT isfinite(target_date)
        OR extract(year FROM target_date) NOT BETWEEN 1 AND 9999
    THEN
        RAISE EXCEPTION 'Audit partition date must be in years 0001 through 9999'
            USING ERRCODE = '22023';
    END IF;

    month_start := date_trunc('month', target_date::timestamp);
    next_month_start := month_start + interval '1 month';
    partition_name := 'log_audit_trail_' || to_char(month_start, '"y"YYYY"m"MM');

    -- Satu lock untuk seluruh pemeliharaan partisi tabel audit dalam transaksi.
    PERFORM pg_advisory_xact_lock('public.log_audit_trail'::regclass::oid::bigint);
    IF EXISTS (
        SELECT FROM pg_inherits
        WHERE inhparent = 'public.log_audit_trail'::regclass
          AND inhrelid = to_regclass(format('public.%I', partition_name))
          AND NOT inhdetachpending
    ) THEN
        RETURN;
    END IF;

    EXECUTE format(
        'CREATE TABLE public.%I PARTITION OF public.log_audit_trail FOR VALUES FROM (%L) TO (%L)',
        partition_name, month_start AT TIME ZONE 'UTC', next_month_start AT TIME ZONE 'UTC'
    );

    -- Akses aplikasi diarahkan melalui tabel induk dan kebijakan tenant-nya.
    EXECUTE format('REVOKE ALL ON public.%I FROM PUBLIC', partition_name);
    EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY', partition_name);
    EXECUTE format('ALTER TABLE public.%I FORCE ROW LEVEL SECURITY', partition_name);
    EXECUTE format(
        'CREATE TRIGGER trg_audit_log_immutability_statement
         BEFORE UPDATE OR DELETE OR TRUNCATE ON public.%I
         FOR EACH STATEMENT EXECUTE FUNCTION public.reject_audit_trail_mutation()',
        partition_name
    );
    EXECUTE format(
        'ALTER TABLE public.%I ENABLE ALWAYS TRIGGER trg_audit_log_immutability_statement',
        partition_name
    );
END;
$$;
REVOKE ALL ON FUNCTION public.create_monthly_audit_partition(date) FROM PUBLIC;

-- Rotasi menyiapkan tujuan tulis untuk pergantian bulan dan menyimpan partisi historis.
CREATE FUNCTION public.rotate_audit_partitions(
    reference_date date DEFAULT (now() AT TIME ZONE 'UTC')::date
)
RETURNS void
LANGUAGE plpgsql
SET search_path = pg_catalog
AS $$
BEGIN
    PERFORM public.create_monthly_audit_partition(reference_date);
    PERFORM public.create_monthly_audit_partition(
        (date_trunc('month', reference_date::timestamp) + interval '1 month')::date
    );
END;
$$;
REVOKE ALL ON FUNCTION public.rotate_audit_partitions(date) FROM PUBLIC;

SELECT public.create_monthly_audit_partition(DATE '2026-12-01');
SELECT public.rotate_audit_partitions();

COMMIT;
