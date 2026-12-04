# MP-MN01-BE — Ingest telemetri agen

## Objektif

Menerima metrik CPU, RAM, disk, dan jaringan dari agen melalui `POST /api/v1/telemetry/agent`, memverifikasi HMAC SHA-256, dan menyimpan sampel ke `log_agent_telemetry`.

## Scope/Keputusan

- Endpoint menerima objek lama dari agen Go atau array berisi 1–1.024 objek dengan struktur yang sama. Batas body 512 KiB. Header `X-Agent-Signature` berisi digest heksadesimal HMAC SHA-256 atas byte body persis seperti yang dikirim.
- Kolom kredensial pada skema saat ini bernama `dat_agent_config.hmac_secret_enc`. Provisioning menggunakan format `VaultKey::seal` dengan AES-256-GCM, `PAM_ENCRYPTION_KEY`, dan authenticated data `agent/{server_id}/hmac`. Rahasia HMAC minimal 32 byte. Endpoint konteks agen dan endpoint ingest menggunakan kredensial yang sama.
- Agen lama dengan kolom NULL atau tanpa baris konfigurasi memakai `AGENT_HEARTBEAT_SECRETS`. Bila amplop tersedia tetapi gagal dibuka, layanan menolak permintaan dengan HTTP 503.
- Semua sampel dalam satu batch harus cocok dengan penempatan agen dan memiliki waktu berbeda pada presisi mikrodetik, dalam rentang dua menit dari jam server. Seluruh waktu harus lebih baru dari heartbeat terakhir.

## Hasil Eksekusi

Backend memvalidasi seluruh batch sebelum menulis. Satu pernyataan SQL memperbarui heartbeat dan memasukkan semua sampel ke tabel induk berpartisi. Pengiriman ulang atau batch yang tumpang tindih dengan heartbeat terakhir menghasilkan HTTP 409. Sukses menghasilkan HTTP 204.

## Status Verifikasi

- `passed` — `cargo build --locked` dan `cargo check --locked` untuk manifest backend.
- `passed` — `osc_docs/test_flows/MN01-F.py` pada PostgreSQL 18 sementara dengan role aplikasi dan RLS aktif. Salinan runner QA sementara memasang `P1-FIX.sql` sesuai bootstrap saat ini.
- `passed` — uji HTTP tambahan dengan kredensial basis data terenkripsi. Dua pengiriman konkuren berisi 1.024 sampel yang sama menghasilkan satu HTTP 204 dan satu HTTP 409. PostgreSQL menyimpan tepat 1.024 baris pada partisi bulan sampel. Uji juga memeriksa penolakan kunci lama (401), area berbeda (403), metrik di luar rentang (400), dan amplop rusak (503).
- `not run` — benchmark throughput berkelanjutan.
