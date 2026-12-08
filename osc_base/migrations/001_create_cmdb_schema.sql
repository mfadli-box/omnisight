BEGIN;

-- Dipasang setelah skema inti dan RBAC. Kolom penulisan Area yang lama tetap dipakai.
ALTER TABLE public.dat_area
    ADD COLUMN area_id uuid GENERATED ALWAYS AS (id) STORED UNIQUE,
    ADD COLUMN area_code text GENERATED ALWAYS AS (code) STORED,
    ADD COLUMN area_name text GENERATED ALWAYS AS (name) STORED,
    ADD COLUMN updated_at timestamptz NOT NULL DEFAULT now();

CREATE TABLE public.dat_store (
    store_code text PRIMARY KEY CHECK (store_code ~ '^[A-Z0-9][A-Z0-9_-]{0,31}$'),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid NOT NULL,
    store_name text NOT NULL,
    ip_address inet CHECK (masklen(ip_address) = CASE family(ip_address) WHEN 4 THEN 32 ELSE 128 END),
    phone_type text,
    phone_number text,
    phone_imei text CHECK (phone_imei ~ '^[0-9]{15}$'),
    status text NOT NULL DEFAULT 'OFFLINE' CHECK (status IN ('ONLINE', 'OFFLINE', 'MAINTENANCE')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT dat_store_area_fkey FOREIGN KEY (company_id, area_id)
        REFERENCES public.dat_area (company_id, id),
    UNIQUE (company_id, area_id, store_code)
);

CREATE INDEX dat_store_company_ip_idx ON public.dat_store (company_id, ip_address)
    WHERE ip_address IS NOT NULL;

CREATE TABLE public.dat_store_pos (
    pos_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    store_code text NOT NULL REFERENCES public.dat_store (store_code) ON UPDATE CASCADE ON DELETE CASCADE,
    pos_type text NOT NULL CHECK (pos_type IN ('SS', 'C1', 'C2')),
    hardware_model text NOT NULL,
    ram_capacity text,
    printer_model text,
    release_year smallint CHECK (release_year BETWEEN 1970 AND 9999),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (store_code, pos_type)
);

CREATE TABLE public.dat_store_account (
    account_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    store_code text NOT NULL REFERENCES public.dat_store (store_code) ON UPDATE CASCADE ON DELETE CASCADE,
    account_type text NOT NULL CHECK (account_type IN ('SHOPEE_FOOD', 'GMAIL', 'GRAB_MERCHANT', 'GOBIZ')),
    username text NOT NULL,
    -- Enkripsi dan kunci berada di lapisan aplikasi. Simpan hanya envelope AEAD.
    password_encrypted bytea CHECK (octet_length(password_encrypted) >= 29),
    phone_number text,
    sid text,
    mid text,
    merchant_uuid uuid,
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (store_code, account_type, username)
);

CREATE TABLE public.dat_store_edc (
    edc_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    store_code text NOT NULL REFERENCES public.dat_store (store_code) ON UPDATE CASCADE ON DELETE CASCADE,
    bank_name text NOT NULL CHECK (bank_name IN ('BCA', 'MDR', 'BRI')),
    edc_model text NOT NULL,
    connection_type text NOT NULL CHECK (connection_type IN ('LAN', 'H2H')),
    connected_to text,
    mid text,
    tid text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (store_code, connected_to) REFERENCES public.dat_store_pos (store_code, pos_type)
        ON UPDATE CASCADE ON DELETE SET NULL (connected_to),
    UNIQUE (store_code, bank_name, tid)
);

CREATE INDEX dat_store_edc_pos_idx ON public.dat_store_edc (store_code, connected_to)
    WHERE connected_to IS NOT NULL;

CREATE TABLE public.dat_store_digisign (
    ds_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    store_code text NOT NULL UNIQUE REFERENCES public.dat_store (store_code) ON UPDATE CASCADE ON DELETE CASCADE,
    pc_model text NOT NULL,
    pc_serial_number text,
    is_rented boolean NOT NULL DEFAULT false,
    tv_count smallint NOT NULL DEFAULT 0,
    tv_units jsonb NOT NULL DEFAULT '[]',
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT dat_store_digisign_tv_units_check CHECK (
        CASE WHEN jsonb_typeof(tv_units) = 'array' THEN
            jsonb_array_length(tv_units) = tv_count AND
            jsonb_path_query_array(tv_units,
                '$[*] ? (@.type() == "object" && @.brand.type() == "string" && @.brand != "" && @.serial_number.type() == "string" && @.serial_number != "")'
            ) = tv_units
        ELSE false END
    )
);

CREATE TABLE public.dat_server (
    server_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    hostname text NOT NULL,
    ip_address inet NOT NULL CHECK (masklen(ip_address) = CASE family(ip_address) WHEN 4 THEN 32 ELSE 128 END),
    os_name text,
    location text,
    status text NOT NULL DEFAULT 'OFFLINE' CHECK (status IN ('ONLINE', 'OFFLINE', 'MAINTENANCE')),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (company_id, hostname)
);

CREATE INDEX dat_server_company_ip_idx ON public.dat_server (company_id, ip_address);

CREATE TABLE public.dat_ip_subnet (
    subnet_id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    company_id uuid NOT NULL REFERENCES public.dat_company (id),
    area_id uuid NOT NULL,
    store_code text,
    subnet cidr NOT NULL,
    gateway inet CHECK (
        gateway <<= subnet AND masklen(gateway) = CASE family(gateway) WHEN 4 THEN 32 ELSE 128 END
    ),
    vlan_id integer CHECK (vlan_id BETWEEN 1 AND 4094),
    description text,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (company_id, area_id) REFERENCES public.dat_area (company_id, id),
    FOREIGN KEY (company_id, area_id, store_code)
        REFERENCES public.dat_store (company_id, area_id, store_code) ON UPDATE CASCADE ON DELETE SET NULL (store_code),
    UNIQUE (company_id, area_id, subnet)
);

CREATE INDEX dat_ip_subnet_store_idx ON public.dat_ip_subnet (company_id, area_id, store_code)
    WHERE store_code IS NOT NULL;

CREATE FUNCTION public.cmdb_touch_updated_at() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.updated_at := statement_timestamp();
    RETURN NEW;
END;
$$;

DO $$
DECLARE
    relation_name text;
BEGIN
    FOREACH relation_name IN ARRAY ARRAY['dat_area', 'dat_store', 'dat_store_pos', 'dat_store_account',
        'dat_store_edc', 'dat_store_digisign', 'dat_server', 'dat_ip_subnet'] LOOP
        EXECUTE format('CREATE TRIGGER cmdb_touch_updated_at BEFORE UPDATE ON public.%I
            FOR EACH ROW EXECUTE FUNCTION public.cmdb_touch_updated_at()', relation_name);
        IF relation_name <> 'dat_area' THEN
            EXECUTE format('ALTER TABLE public.%I ENABLE ROW LEVEL SECURITY', relation_name);
            EXECUTE format('ALTER TABLE public.%I FORCE ROW LEVEL SECURITY', relation_name);
        END IF;
    END LOOP;
END;
$$;

-- Transaksi backend mengikat company_id dan user_id dari sesi sah. area_id dapat mempersempit pilihan UI.
CREATE FUNCTION public.cmdb_area_allowed(target_company uuid, target_area uuid)
RETURNS boolean LANGUAGE sql STABLE AS $$
    SELECT (NULLIF(current_setting('omnisight.area_id', true), '')::uuid IS NULL
            OR target_area = NULLIF(current_setting('omnisight.area_id', true), '')::uuid)
       AND EXISTS (
           SELECT FROM public.trx_user_area_access access
           WHERE access.user_id = NULLIF(current_setting('omnisight.user_id', true), '')::uuid
             AND access.company_id = target_company AND access.area_id = target_area
       );
$$;

CREATE POLICY tenant_scope ON public.dat_store USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND public.cmdb_area_allowed(company_id, area_id)
);
CREATE POLICY tenant_scope ON public.dat_ip_subnet USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND public.cmdb_area_allowed(company_id, area_id)
);
CREATE POLICY tenant_scope ON public.dat_server USING (
    company_id = NULLIF(current_setting('omnisight.company_id', true), '')::uuid
    AND EXISTS (
        SELECT FROM public.trx_user_company_access access
        WHERE access.user_id = NULLIF(current_setting('omnisight.user_id', true), '')::uuid
          AND access.company_id = dat_server.company_id
    )
);

DO $$
DECLARE
    child_table text;
BEGIN
    FOREACH child_table IN ARRAY ARRAY['dat_store_pos', 'dat_store_account', 'dat_store_edc', 'dat_store_digisign'] LOOP
        EXECUTE format('CREATE POLICY tenant_scope ON public.%I USING (
            EXISTS (SELECT FROM public.dat_store store WHERE store.store_code = %I.store_code)
        )', child_table, child_table);
    END LOOP;
END;
$$;

INSERT INTO public.dat_sub_module (module_id, sub_code, sub_name, route_path)
SELECT module.id, feature.code, feature.name, feature.path
FROM public.dat_module module
CROSS JOIN (VALUES
    ('CMDB01', 'Server', '/cmdb/servers'),
    ('CMDB02', 'Aset Toko', '/cmdb/stores'),
    ('CMDB03', 'IPAM', '/cmdb/ipam'),
    ('CMDB04', 'Digisign', '/cmdb/digisign')
) AS feature(code, name, path)
WHERE module.code = 'AM'
ON CONFLICT (module_id, sub_code) DO NOTHING;

INSERT INTO public.trx_role_permission (role_id, sub_module_id, can_view, can_create, can_update, can_delete, can_export)
SELECT role.id, submodule.sub_module_id, true, true, true, true, true
FROM public.dat_role role CROSS JOIN public.dat_sub_module submodule
WHERE ((role.company_id IS NULL AND role.code = 'SUPER_ADMIN')
       OR (role.company_id IS NOT NULL AND role.code = 'ROLE_SUPER_ADMIN'))
  AND submodule.sub_code IN ('CMDB01', 'CMDB02', 'CMDB03', 'CMDB04')
ON CONFLICT (role_id, sub_module_id) DO NOTHING;

CREATE FUNCTION public.cmdb_grant_runtime() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'omnisight_user') THEN
        RETURN;
    END IF;

    GRANT SELECT (area_id, area_code, area_name) ON public.dat_area TO omnisight_user;
    GRANT SELECT, INSERT, UPDATE, DELETE ON public.dat_store, public.dat_store_pos, public.dat_store_edc,
        public.dat_store_digisign, public.dat_server, public.dat_ip_subnet TO omnisight_user;
    GRANT SELECT (account_id, store_code, account_type, username, phone_number, sid, mid, merchant_uuid, updated_at),
        INSERT, UPDATE, DELETE ON public.dat_store_account TO omnisight_user;
END;
$$;

REVOKE ALL ON FUNCTION public.cmdb_grant_runtime() FROM PUBLIC;
SELECT public.cmdb_grant_runtime();

COMMIT;
