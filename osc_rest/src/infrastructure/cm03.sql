-- Jalankan sekali sebagai pemilik tabel pada saat pemeliharaan.
BEGIN;
SET LOCAL search_path = pg_catalog, public;
SET LOCAL TIME ZONE 'UTC';

CREATE TABLE IF NOT EXISTS public.trx_audit_queue (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    action text NOT NULL,
    resource_name text NOT NULL,
    resource_id text,
    old_values jsonb,
    new_values jsonb
);
CREATE INDEX IF NOT EXISTS idx_audit_queue_created ON public.trx_audit_queue(created_at,id);

-- Hanya tipe dan nama kolom yang diizinkan dapat menyimpan nilai asli.
CREATE OR REPLACE FUNCTION public.cm03_snapshot(doc jsonb) RETURNS jsonb
LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT coalesce(jsonb_object_agg(key, CASE
        WHEN value='null'::jsonb THEN value
        WHEN jsonb_typeof(value)='boolean' THEN value
        WHEN key ~ '_id$' AND value #>> '{}' ~* '^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$' THEN value
        ELSE '"[REDACTED]"'::jsonb END), '{}'::jsonb)
    FROM jsonb_each(doc)
$$;

CREATE OR REPLACE FUNCTION public.cm03_capture() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE
    before_row jsonb := CASE WHEN TG_OP <> 'INSERT' THEN public.cm03_snapshot(to_jsonb(OLD)) END;
    after_row jsonb := CASE WHEN TG_OP <> 'DELETE' THEN public.cm03_snapshot(to_jsonb(NEW)) END;
BEGIN
    INSERT INTO public.trx_audit_queue(action,resource_name,resource_id,old_values,new_values)
    VALUES (CASE TG_OP WHEN 'INSERT' THEN 'CREATE' ELSE TG_OP END, TG_TABLE_NAME,
        coalesce(after_row,before_row)->>TG_ARGV[0],before_row,after_row);
    RETURN NULL;
END $$;

DO $$
DECLARE t record;
BEGIN
    FOR t IN SELECT c.relname, a.attname FROM pg_class c
        JOIN pg_index i ON i.indrelid=c.oid AND i.indisprimary
        JOIN pg_attribute a ON a.attrelid=c.oid AND a.attnum=i.indkey[0]
        WHERE c.relnamespace='public'::regnamespace AND NOT c.relispartition
          AND c.relname ~ '^(dat_|trx_)' AND c.relname NOT IN
          ('trx_audit_queue','trx_audit_trail','trx_store_equipment_health','trx_dcim_sensor')
    LOOP
        EXECUTE format('CREATE OR REPLACE TRIGGER cm03_audit AFTER INSERT OR UPDATE OR DELETE ON public.%I
            FOR EACH ROW EXECUTE FUNCTION public.cm03_capture(%L)', t.relname,t.attname);
    END LOOP;
END $$;

-- Bentuk ulang tabel audit lama dalam satu transaksi. DROP RESTRICT membatalkan
-- migrasi jika instalasi memiliki dependensi tambahan pada tabel lama.
DO $$
DECLARE m timestamptz;
BEGIN
    IF NOT EXISTS (SELECT FROM pg_partitioned_table WHERE partrelid='public.trx_audit_trail'::regclass) THEN
        LOCK TABLE public.trx_audit_trail IN ACCESS EXCLUSIVE MODE;
        ALTER TABLE public.trx_audit_trail RENAME TO cm03_audit_legacy;
        CREATE TABLE public.trx_audit_trail (
            LIKE public.cm03_audit_legacy INCLUDING DEFAULTS,
            PRIMARY KEY(id,created_at),
            FOREIGN KEY(user_id) REFERENCES public.dat_user ON DELETE SET NULL,
            FOREIGN KEY(company_id) REFERENCES public.dat_company ON DELETE SET NULL,
            FOREIGN KEY(menu_code) REFERENCES public.dat_menu(sub_module_code) ON DELETE SET NULL
        ) PARTITION BY RANGE(created_at);
        FOR m IN SELECT DISTINCT date_trunc('month',created_at) FROM public.cm03_audit_legacy
            UNION SELECT date_trunc('month',current_timestamp)
            UNION SELECT date_trunc('month',current_timestamp) + interval '1 month'
        LOOP
            EXECUTE format('CREATE TABLE public.%I PARTITION OF public.trx_audit_trail FOR VALUES FROM (%L) TO (%L)',
                'trx_audit_trail_y'||to_char(m,'YYYY"m"MM'),m,m+interval '1 month');
        END LOOP;
        CREATE TABLE public.trx_audit_trail_default PARTITION OF public.trx_audit_trail DEFAULT;
        INSERT INTO public.trx_audit_trail SELECT * FROM public.cm03_audit_legacy;
        DROP TABLE public.cm03_audit_legacy;
        CREATE INDEX idx_trx_audit_user ON public.trx_audit_trail(user_id);
        CREATE INDEX idx_trx_audit_created ON public.trx_audit_trail(created_at DESC);
    END IF;
END $$;
GRANT SELECT,INSERT ON public.trx_audit_trail TO omnisight_app;
GRANT SELECT,UPDATE,DELETE ON public.trx_audit_queue TO omnisight_app;
-- Pekerjaan backend dapat berjalan tanpa agen atau host terdaftar.
ALTER TABLE public.trx_job_execution ALTER COLUMN server_id DROP NOT NULL;
ALTER TABLE public.trx_job_execution DROP CONSTRAINT IF EXISTS cm03_job_origin;
ALTER TABLE public.trx_job_execution ADD CONSTRAINT cm03_job_origin CHECK (server_id IS NOT NULL OR job_name='cm03_log_rotation');
COMMIT;
