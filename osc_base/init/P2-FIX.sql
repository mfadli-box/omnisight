ALTER TABLE log_agent_telemetry
    ADD COLUMN IF NOT EXISTS disk_read_bytes bigint,
    ADD COLUMN IF NOT EXISTS disk_write_bytes bigint;
ALTER TABLE dat_uptime_target
    ADD COLUMN IF NOT EXISTS probe_server_id uuid REFERENCES dat_server(server_id) ON DELETE SET NULL;
ALTER TABLE dat_nginx_vhost
    ADD COLUMN IF NOT EXISTS renew_requested_at timestamptz,
    ADD COLUMN IF NOT EXISTS certificate_valid_to timestamptz;
ALTER TABLE log_container_stack_event
    ADD COLUMN IF NOT EXISTS source_event_key text,
    ADD COLUMN IF NOT EXISTS source_server_id uuid;
CREATE UNIQUE INDEX IF NOT EXISTS uq_container_agent_event
    ON log_container_stack_event(created_at,source_event_key);

CREATE TABLE IF NOT EXISTS trx_agent_docker_metrics (
    server_id uuid PRIMARY KEY REFERENCES dat_server(server_id) ON DELETE CASCADE,
    sampled_at timestamptz NOT NULL,
    containers jsonb NOT NULL
);
GRANT SELECT, INSERT, UPDATE, DELETE ON trx_agent_docker_metrics TO omnisight_app;

-- Alamat yang ditampilkan di pemilih host CT01. Engine memakai socket yang sudah dikonfigurasi.
ALTER TABLE dat_docker_host ADD COLUMN IF NOT EXISTS host_ip inet;
