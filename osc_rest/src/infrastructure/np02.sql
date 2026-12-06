BEGIN;
-- Seragamkan alamat lama ke mask host agar constraint unik melindungi IP fisik yang sama.
UPDATE trx_ip_allocation SET ip_address = host(ip_address)::inet
WHERE ip_address <> host(ip_address)::inet;
DO $$ BEGIN
IF NOT EXISTS (SELECT FROM pg_constraint WHERE conrelid='trx_ip_allocation'::regclass AND conname='np02_host_address') THEN
ALTER TABLE trx_ip_allocation ADD CONSTRAINT np02_host_address
    CHECK (ip_address = host(ip_address)::inet);
END IF;
END $$;

CREATE TABLE IF NOT EXISTS log_ipam_audit (
    created_at timestamptz NOT NULL DEFAULT now(),
    company_id uuid NOT NULL,
    subnet_id uuid NOT NULL,
    user_id uuid NOT NULL,
    ip_address inet NOT NULL,
    existing_mac macaddr,
    requested_mac macaddr,
    event_type text NOT NULL DEFAULT 'ALLOCATION_CONFLICT'
) PARTITION BY RANGE (created_at);

DO $$
DECLARE
    m timestamptz;
BEGIN
    FOR m IN SELECT generate_series(date_trunc('month',now()),
        date_trunc('month',now()) + interval '1 month', interval '1 month') LOOP
        EXECUTE format('CREATE TABLE IF NOT EXISTS %I PARTITION OF log_ipam_audit FOR VALUES FROM (%L) TO (%L)',
            'log_ipam_audit_y' || to_char(m,'YYYY"m"MM'), m, m + interval '1 month');
    END LOOP;
END $$;
CREATE TABLE IF NOT EXISTS log_ipam_audit_default PARTITION OF log_ipam_audit DEFAULT;
INSERT INTO dat_log_rotation_policy (target_table_name) VALUES ('log_ipam_audit')
ON CONFLICT (target_table_name) DO NOTHING;
GRANT INSERT ON log_ipam_audit TO omnisight_app;
COMMIT;
