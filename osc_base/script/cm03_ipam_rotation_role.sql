-- Jalankan sebagai pemilik basis data. Berikan ROTATION_PASSWORD melalui lingkungan psql.
BEGIN;
SET LOCAL lock_timeout='5s';
\getenv rotation_password ROTATION_PASSWORD
SELECT 'CREATE ROLE omnisight_rotation LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS'
WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname='omnisight_rotation')
\gexec
ALTER ROLE omnisight_rotation PASSWORD :'rotation_password';
GRANT USAGE, CREATE ON SCHEMA public TO omnisight_rotation;
GRANT SELECT ON dat_log_rotation_policy TO omnisight_rotation;
GRANT UPDATE (last_rotated_at) ON dat_log_rotation_policy TO omnisight_rotation;
GRANT INSERT (server_id, job_name, command_executed, status),
      SELECT (id, started_at),
      UPDATE (status, stdout_output, stderr_output, exit_code, completed_at, duration_ms)
ON trx_job_execution TO omnisight_rotation;

-- Role rotasi hanya memiliki tabel log IPAM dan partisinya.
ALTER TABLE public.log_ipam_audit OWNER TO omnisight_rotation;
SELECT format('ALTER TABLE %I.%I OWNER TO omnisight_rotation', n.nspname, child.relname)
FROM pg_partition_tree('public.log_ipam_audit') t
JOIN pg_class child ON child.oid=t.relid JOIN pg_namespace n ON n.oid=child.relnamespace
WHERE t.level > 0
\gexec
COMMIT;
