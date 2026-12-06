BEGIN;
ALTER TABLE log_ipam_audit ALTER COLUMN user_id DROP NOT NULL;
ALTER TABLE log_ipam_audit ADD COLUMN IF NOT EXISTS source_server_id uuid;
CREATE UNIQUE INDEX IF NOT EXISTS uq_ipam_agent_observation
    ON log_ipam_audit(created_at, source_server_id, subnet_id, ip_address, requested_mac)
    WHERE source_server_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_ipam_subnet_audit ON log_ipam_audit(subnet_id, created_at DESC);
GRANT SELECT ON log_ipam_audit TO omnisight_app;

CREATE TABLE IF NOT EXISTS dat_store_health_target (
    target_id text PRIMARY KEY CHECK (length(target_id) BETWEEN 1 AND 100),
    server_id uuid NOT NULL REFERENCES dat_server(server_id) ON DELETE CASCADE,
    store_id uuid NOT NULL REFERENCES dat_store(store_id) ON DELETE CASCADE,
    equipment_id uuid NOT NULL,
    kind text NOT NULL CHECK (kind IN ('POS_PC', 'PRINTER', 'SCANNER', 'EDC')),
    reporter_id uuid REFERENCES dat_user(user_id) ON DELETE SET NULL,
    UNIQUE (store_id, equipment_id, kind)
);

CREATE TABLE IF NOT EXISTS trx_store_equipment_health (
    target_id text PRIMARY KEY REFERENCES dat_store_health_target(target_id) ON DELETE CASCADE,
    checked_at timestamptz NOT NULL,
    status text NOT NULL CHECK (status IN ('ONLINE', 'OFFLINE')),
    latency_ms integer NOT NULL CHECK (latency_ms >= 0),
    ticket_id uuid REFERENCES trx_ticket_issue(id) ON DELETE SET NULL
);

GRANT SELECT, UPDATE ON dat_store_health_target TO omnisight_app;
GRANT SELECT, INSERT, UPDATE ON trx_store_equipment_health TO omnisight_app;
CREATE TABLE IF NOT EXISTS dat_worklog_agent (
    server_id uuid PRIMARY KEY REFERENCES dat_server(server_id) ON DELETE CASCADE,
    agent_id uuid NOT NULL REFERENCES dat_ai_agent_profile(agent_id) ON DELETE CASCADE
);

ALTER TABLE trx_ai_work_log ADD COLUMN IF NOT EXISTS source_server_id uuid REFERENCES dat_server(server_id) ON DELETE SET NULL;
ALTER TABLE trx_ai_work_log ADD COLUMN IF NOT EXISTS checksum_sha256 text;
CREATE UNIQUE INDEX IF NOT EXISTS uq_agent_work_log_path
    ON trx_ai_work_log(company_id,doc_path) WHERE checksum_sha256 IS NOT NULL;
GRANT SELECT ON dat_worklog_agent TO omnisight_app;

CREATE TABLE IF NOT EXISTS trx_dcim_sensor (
    server_id uuid PRIMARY KEY REFERENCES dat_server(server_id) ON DELETE CASCADE,
    measured_at timestamptz,
    cpu_temperature_c double precision,
    fan_rpm double precision,
    power_watts double precision,
    overheated_at timestamptz,
    overheat_temperature_c double precision
);
GRANT SELECT, INSERT, UPDATE ON trx_dcim_sensor TO omnisight_app;
CREATE TABLE IF NOT EXISTS dat_agent_enrollment (
    token_hash text PRIMARY KEY CHECK (length(token_hash)=64),
    server_id uuid NOT NULL UNIQUE REFERENCES dat_server(server_id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL,
    fingerprint text,
    issued_agent_id varchar(64)
);
GRANT SELECT ON dat_agent_enrollment TO omnisight_app;
GRANT UPDATE (fingerprint, issued_agent_id) ON dat_agent_enrollment TO omnisight_app;
COMMIT;
