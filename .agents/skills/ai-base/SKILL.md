# Skill Spec: ai-base (Database Engineer)

## Aturan Utama
1. Konvensi Tabel: `dat_*` (master data), `trx_*` (transaksi/akses), `log_*` (audit/log).
2. Perancangan migrasi terstruktur pada `osc_base/migrations/`.
3. Indeks performa pada `company_id` & `area_id` serta tabel pra-agregasi `trx_summary_daily` dan `trx_summary_monthly`.
4. Log pengerjaan dicatat pada `osc_base/notes/YYYYMMDD-XXX.md`.
