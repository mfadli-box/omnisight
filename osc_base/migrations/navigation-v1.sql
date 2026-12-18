-- Terapkan dalam satu transaksi. Baris izin MS02 yang sudah ada dipertahankan.
INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
SELECT p.role_id, target.sub_module_id, p.can_view, p.can_create, p.can_update, p.can_delete, p.can_export
FROM public.trx_role_permission p
JOIN public.dat_sub_module source ON source.sub_module_id = p.sub_module_id AND source.sub_code = 'MS01'
CROSS JOIN public.dat_sub_module target
WHERE target.sub_code = 'MS02' AND target.route_path IS NULL
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

UPDATE public.dat_sub_module AS submodule
SET route_path = route.path
FROM (VALUES
    ('SM01', '/settings/users'),
    ('SM02', '/settings/roles'),
    ('SM03', '/settings/audit-trail'),
    ('GW01', '/gateway/mcp'),
    ('NM01', '/gateway/nginx'),
    ('MS01', '/telemetry'),
    ('MS02', '/monitoring/uptime'),
    ('MS03', '/monitoring/alerts'),
    ('PM01', '/pam/sessions'),
    ('DM01', '/dms/repository'),
    ('FB01', '/financial/budget')
) AS route(code, path)
WHERE submodule.sub_code = route.code AND submodule.route_path IS DISTINCT FROM route.path;
