BEGIN;

WITH codes(old_code, new_code) AS (
    VALUES ('CMDB01', 'AM04'), ('CMDB02', 'AM05'), ('CMDB03', 'AM06'), ('CMDB04', 'AM07')
), assets AS (
    SELECT s.sub_module_id, s.sub_code, c.old_code, c.new_code
    FROM codes c
    JOIN public.dat_sub_module s ON s.sub_code IN (c.old_code, c.new_code)
    JOIN public.dat_module m ON m.id = s.module_id AND m.code = 'AM'
), renamed AS (
    UPDATE public.dat_sub_module s
    SET sub_code = a.new_code
    FROM assets a
    WHERE s.sub_module_id = a.sub_module_id AND a.sub_code = a.old_code
)
UPDATE public.dat_permission p
SET code = a.new_code || substr(p.code, length(a.old_code) + 1)
FROM assets a
WHERE p.submodule_id = a.sub_module_id AND starts_with(p.code, a.old_code || '.');

COMMIT;
