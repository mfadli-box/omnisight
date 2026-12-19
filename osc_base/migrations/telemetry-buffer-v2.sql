-- Jalankan di luar transaksi untuk basis data yang sudah aktif.
CREATE INDEX CONCURRENTLY IF NOT EXISTS trx_agent_telemetry_sample_idx
    ON public.trx_agent_telemetry (company_id, agent_id, (payload->>'sample_id'))
    WHERE payload->>'sample_id' IS NOT NULL;
