BEGIN;

INSERT INTO public.dat_company (code, name)
VALUES ('CKI', 'Circle K Indonesia')
ON CONFLICT (code) DO NOTHING;

INSERT INTO public.dat_area (company_id, code, name)
SELECT id, 'CKU-BAL', 'Circle K Utama Bali'
FROM public.dat_company
WHERE code = 'CKI'
ON CONFLICT (company_id, code) DO NOTHING;

COMMIT;
