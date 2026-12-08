BEGIN;

-- Ubah kode pada UUID yang sudah digunakan oleh matriks RBAC.
UPDATE public.dat_sub_module s
SET sub_code = 'PM01'
FROM public.dat_module m
WHERE s.module_id = m.id AND m.code = 'PM' AND s.sub_code = 'PAM01';

-- Grant historis menunjuk UUID izin yang sama setelah perubahan prefiks.
UPDATE public.dat_permission p
SET code = 'PM01' || substr(p.code, length('PAM01') + 1)
FROM public.dat_sub_module s
JOIN public.dat_module m ON m.id = s.module_id
WHERE p.submodule_id = s.sub_module_id
  AND m.code = 'PM' AND s.sub_code = 'PM01'
  AND starts_with(p.code, 'PAM01.');

COMMIT;
