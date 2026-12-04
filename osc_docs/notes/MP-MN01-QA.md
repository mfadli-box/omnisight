# MP-MN01-QA — Pengujian telemetri agen

## Objektif

Memverifikasi ingest batch metrik host, autentikasi HMAC, dan perlindungan replay.

## Scope/Keputusan

Pengujian integrasi menggunakan API lokal dan PostgreSQL Docker sementara dengan role aplikasi serta RLS. Rahasia dan data fixture dibuat acak untuk setiap sesi. Replay kedaluwarsa diuji pada usia enam menit; implementasi saat ini menerapkan batas dua menit. Pengiriman ulang sampel yang sudah diterima juga diuji.

## Hasil Eksekusi

Batch dua sampel diterima dan nilai CPU, RAM, disk, serta jaringan cocok dengan data yang tersimpan. Signature salah dan tidak valid ditolak dengan 401, sampel berusia enam menit ditolak dengan 400, dan pengiriman ulang ditolak dengan 409 tanpa penambahan baris. Runner Tahap 1 kini memasang `P1-FIX.sql` dan menyertakan suite keamanan MN01.

## Status Verifikasi

- `passed` — `PYTHONPATH=/tmp/omnisight-cm01-deps python3.10 osc_docs/test_flows/phase1_docker.py`: seluruh sembilan suite lulus, termasuk satu pengujian MN01-F dan satu MN01-G.
- `passed` — `git diff --check`.
- `not run` — uji sistem produksi, benchmark, dan pengujian kredensial agen terenkripsi dalam suite ini.
