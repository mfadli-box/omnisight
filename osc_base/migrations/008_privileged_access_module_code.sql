BEGIN;

UPDATE public.dat_module
SET code = 'PM'
WHERE code = 'PAM';

COMMIT;
