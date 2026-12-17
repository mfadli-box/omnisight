# Agen dan penjadwal OmniSight

Agen Go mengumpulkan metrik sistem dan mengirimkannya ke listener HTTPS REST dengan HMAC-SHA256. Probe monitoring menggunakan allowlist lokal. Biner dapat dibangun untuk Linux dan Windows. Mode layanan memakai systemd di Linux dan Service Control Manager di Windows.

## Telemetri Docker

Siapkan sertifikat TLS listener dan sertifikat CA yang dipercaya agen. Sertifikat server harus memiliki SAN yang sesuai hostname pada URL agen. Berkas yang dipasang sebagai secret perlu dapat dibaca UID 10001 di container.

Aktifkan listener REST dengan master telemetri dan daftarkan agen melalui API tenant dengan `server_id` dari inventaris perusahaan. Simpan nilai `hmac_key` dari respons ke berkas secret khusus agen. Untuk pemasangan native, gunakan berkas itu pada `AGENT_HMAC_KEY_FILE` dan isi `AGENT_ID` dengan ID yang diterbitkan. Setelah rotasi, ganti berkas secret dan restart layanan. [Penerbitan kredensial agen](../osc_rest/README.md#identitas-agen-telemetri)

```bash
export OMNISIGHT_AGENT_ID=agent-example
export OMNISIGHT_AGENT_ENDPOINT=https://nama-host-sertifikat:8443/api/v1/telemetry/ingest
export OMNISIGHT_AGENT_HMAC_FILE="$PWD/osc_docs/secrets/agent-example-hmac"
docker compose -f osc_rest/compose.yml -f osc_rest/compose.telemetry.yml up -d --build --wait
docker compose -f osc_auto/compose.yml up -d --build --wait
```

Hostname harus dapat diresolusikan oleh container agen ke listener REST. PostgreSQL, REST, dan agen menggunakan alamat `172.99.6.1`, `172.99.6.2`, dan `172.99.6.4` pada jaringan `blackbox`.

## Pemeliharaan PostgreSQL

Penjadwal opsional berjalan dalam proses agen dan memanggil `public.run_database_maintenance()` setiap menit. Prosedur mengatur partisi audit dan ringkasan. Secret tersendiri disimpan dalam `osc_docs/secrets/db_maintenance_password`. Setelah container database dibuat ulang agar memuat aturan HBA terbaru, administrator mengaktifkan role melalui soket lokal.

```sql
\password omnisight_maintenance
ALTER ROLE omnisight_maintenance LOGIN;
```

Masukkan isi secret tersebut ke prompt `\password`, lalu aktifkan overlay.

```bash
docker compose -f osc_base/compose.yml up -d --build --wait
docker compose -f osc_auto/compose.yml -f osc_auto/compose.maintenance.yml up -d --build --wait
```

Role hanya memperoleh akses menjalankan prosedur pemeliharaan dan koneksi dari IP agen. Tetapkan jadwal retensi audit sesuai kebijakan data sebelum mengaktifkan penghapusan partisi.

## Verifikasi

Jalankan `go test ./...`, `go vet ./...`, serta build Linux dan Windows dari direktori ini.

Untuk mengulang Test Flight dari root repositori, gunakan proyek PostgreSQL sementara yang namanya berakhiran `-check`. Siapkan perusahaan fixture `QA-AUTO` dan `QA-OTHER`, aktifkan REST dengan sertifikat yang memuat SAN IP `172.99.6.2` dan master khusus lingkungan uji, lalu terbitkan kredensial `flight-agent` untuk server di `QA-AUTO`. Masukkan satu peristiwa `log_activity` untuk perusahaan itu sebelum menyalakan scheduler. Atur `OMNISIGHT_DB_TEST_PROJECT`, `OMNISIGHT_TELEMETRY_CA_FILE`, dan `OMNISIGHT_AGENT_HMAC_FILE` sebelum menjalankan `python3 -m unittest -v osc_docs.test_flows.test_agent_telemetry`. [Uji integrasi](../osc_docs/test_flows/test_agent_telemetry.py)
