BEGIN;
ALTER TABLE public.log_activity ADD COLUMN IF NOT EXISTS payload jsonb;
COMMIT;
