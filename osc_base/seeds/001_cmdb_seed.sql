BEGIN;

-- Data sintetis untuk fixture CMDB. Jalankan sesudah skema CMDB tersedia.
DO $$
DECLARE
    retail_company_id uuid;
    bali_area_id uuid;
BEGIN
    SELECT id INTO STRICT retail_company_id
    FROM public.dat_company WHERE code = 'RETAIL-WEST';

    INSERT INTO public.dat_area (company_id, code, name)
    VALUES (retail_company_id, 'CKU-BAL', 'Bali')
    ON CONFLICT (company_id, code) DO NOTHING;

    SELECT id INTO STRICT bali_area_id
    FROM public.dat_area WHERE company_id = retail_company_id AND code = 'CKU-BAL';

    INSERT INTO public.dat_store (
        store_code, company_id, area_id, store_name, ip_address, phone_type, phone_number, phone_imei, status
    ) VALUES (
        'BAL0001', retail_company_id, bali_area_id, 'CK MELASTI', '172.18.21.8',
        'Samsung Galaxy A13', '+62818000000', '000000000000000', 'ONLINE'
    ) ON CONFLICT (store_code) DO NOTHING;

    PERFORM FROM public.dat_store
    WHERE store_code = 'BAL0001' AND company_id = retail_company_id AND area_id = bali_area_id
    FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'BAL0001 sudah digunakan di luar area fixture CKU-BAL.';
    END IF;
END;
$$;

INSERT INTO public.dat_store_pos (store_code, pos_type, hardware_model, ram_capacity, printer_model, release_year) VALUES
    ('BAL0001', 'SS', 'Lenovo TC M70q', '8 GB', 'HP Laser 107', 2025),
    ('BAL0001', 'C1', 'Lenovo TC M70q', '8 GB', 'HP Laser 107', 2025),
    ('BAL0001', 'C2', 'Lenovo TC M70q', '8 GB', 'HP Laser 107', 2025)
ON CONFLICT (store_code, pos_type) DO NOTHING;

INSERT INTO public.dat_store_account (store_code, account_type, username, phone_number, sid, mid, merchant_uuid) VALUES
    ('BAL0001', 'SHOPEE_FOOD', 'bal0001-shopee@example.test', '+62818000000', 'DEMO-SID-01', 'DEMO-MID-01', NULL),
    ('BAL0001', 'GMAIL', 'bal0001-mail@example.test', '+62818000000', NULL, NULL, NULL),
    ('BAL0001', 'GRAB_MERCHANT', 'bal0001-grab@example.test', '+62818000000', NULL, 'DEMO-MID-03',
     '00000000-0000-4000-8000-000000000003'),
    ('BAL0001', 'GOBIZ', 'bal0001-gobiz@example.test', '+62818000000', 'DEMO-SID-04', 'DEMO-MID-04', NULL)
ON CONFLICT (store_code, account_type, username) DO NOTHING;

INSERT INTO public.dat_store_edc (store_code, bank_name, edc_model, connection_type, connected_to, mid, tid) VALUES
    ('BAL0001', 'BCA', 'Ingenico Desk 3500', 'LAN', 'SS', 'DEMO-BCA-MID', 'DEMO-BCA-TID'),
    ('BAL0001', 'MDR', 'Verifone V200c', 'H2H', 'C1', 'DEMO-MDR-MID', 'DEMO-MDR-TID'),
    ('BAL0001', 'BRI', 'PAX A920', 'LAN', 'C2', 'DEMO-BRI-MID', 'DEMO-BRI-TID')
ON CONFLICT (store_code, bank_name, tid) DO NOTHING;

INSERT INTO public.dat_store_digisign (
    store_code, pc_model, pc_serial_number, is_rented, tv_count, tv_units
) VALUES (
    'BAL0001', 'BMax', '00000000000000', true, 2,
    '[{"brand":"Aqua","serial_number":"DEMO-AQUA-01"},{"brand":"Samsung","serial_number":"DEMO-SAMSUNG-01"}]'
) ON CONFLICT (store_code) DO NOTHING;

COMMIT;
