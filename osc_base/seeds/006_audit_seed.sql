BEGIN;

-- Sampel bootstrap memakai waktu tetap agar seed dapat dijalankan ulang.
SELECT public.create_monthly_audit_partition(DATE '2026-12-01');

DO $$
DECLARE
    hq_id uuid;
    cki_id uuid;
    admin_id uuid;
BEGIN
    SELECT id INTO STRICT hq_id FROM public.dat_company WHERE code = 'CORP-HQ';
    SELECT id INTO STRICT cki_id FROM public.dat_company WHERE code = 'CKI';
    SELECT admin.id INTO STRICT admin_id
    FROM public.dat_user AS admin
    JOIN public.trx_user_company_access AS membership ON membership.user_id = admin.id
    WHERE admin.username = 'superadmin' AND membership.company_id = hq_id;

    -- Bootstrap berjalan sebagai sistem sehingga user_id dibiarkan NULL.
    INSERT INTO public.log_audit_trail (
        company_id, log_id, action_type, module_code, resource_id, new_state, created_at
    ) VALUES
        (hq_id, 'a0060000-0000-4000-8000-000000000001', 'EXECUTE', 'SM03', 'system:bootstrap',
         '{"event": "SYSTEM_INITIALIZED", "sample": true}', TIMESTAMPTZ '2026-12-08 00:00:00+00'),
        (cki_id, 'a0060000-0000-4000-8000-000000000002', 'CREATE', 'SM00', cki_id::text,
         '{"event": "COMPANY_REGISTERED", "company_code": "CKI", "sample": true}',
         TIMESTAMPTZ '2026-12-08 00:01:00+00'),
        (hq_id, 'a0060000-0000-4000-8000-000000000003', 'CREATE', 'SM01', admin_id::text,
         '{"event": "ADMIN_CREATED", "username": "superadmin", "sample": true}',
         TIMESTAMPTZ '2026-12-08 00:02:00+00')
    ON CONFLICT (log_id, created_at) DO NOTHING;
END;
$$;

COMMIT;
