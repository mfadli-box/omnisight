BEGIN;

UPDATE public.dat_module
SET code = 'TL'
WHERE code = 'TEL';

COMMIT;
