BEGIN;

CREATE TABLE public.trx_telemetry_nonce (
    agent_id text NOT NULL,
    nonce text NOT NULL,
    expires_at timestamptz NOT NULL,
    PRIMARY KEY (agent_id, nonce)
);

CREATE INDEX trx_telemetry_nonce_expiry_idx
    ON public.trx_telemetry_nonce (agent_id, expires_at);

CREATE TABLE public.trx_telemetry_latest (
    agent_id text PRIMARY KEY,
    received_at timestamptz NOT NULL,
    payload jsonb NOT NULL
);

COMMIT;
