# MP-CT01-AG — Telemetri dan event Docker

## Objektif

Membaca metrik CPU/memori container dan event `die`, `oom`, `restart` dari Docker Engine lokal, lalu mengirimkannya ke backend melalui HTTPS.

## Scope/Keputusan

- Agen memakai Docker Engine HTTP API melalui `/var/run/docker.sock` di Linux dan `\\.\pipe\docker_engine` di Windows. Koneksi hanya menuju socket lokal yang tetap; agen tidak menerima perintah Docker dari jaringan.
- Monitor aktif bila `OMNISIGHT_DOCKER_INCIDENT_URL` diisi. `OMNISIGHT_DOCKER_METRICS_URL` juga wajib diisi. Keduanya harus URL HTTPS tanpa userinfo, query, atau fragment. Identitas agen dari mekanisme agen yang sudah ada dipakai untuk HMAC `X-Agent-Signature` atas body JSON.
- Event `oom` ditandai `oom_killed=true`. Semua event `die` dikirim bersama `exit_code` agar backend dapat membedakan crash dari penghentian normal; `restart` juga dikirim. Stream memakai buffer 64 event, batas 64 KiB per baris, dan reconnect dengan jeda bertahap. Pengiriman insiden dimulai segera dengan timeout 900 ms. Metrik container aktif dipoll setiap 15 detik melalui `stats?stream=false`.
- Data insiden memuat `agent_id`, `container_id`, `name`, `action`, `oom_killed`, `exit_code`, dan `timestamp`. Data metrik memuat `agent_id`, `timestamp`, serta array `containers` dengan `cpu_percent`, `memory_used_bytes`, dan `memory_limit_bytes`.
- Akses socket Docker memberi kendali luas atas host. Deployment harus memberi akses hanya kepada akun agen yang dipercaya dan melindungi kedua endpoint HTTPS. Backend perlu memverifikasi HMAC dan menolak replay berdasarkan timestamp/event ID sesuai kontrak penerimaan yang ditetapkan.

## Hasil Eksekusi

- Menambahkan `internal/docker/monitor.go` beserta transport socket Linux dan Named Pipe Windows, lalu menghubungkannya ke proses agen.
- Pengujian lokal memakai Docker API dan backend palsu di memori: event `oom` diterima dengan HMAC valid kurang dari satu detik sejak injeksi. Pengujian metrik memeriksa CPU, memori, dan kenaikan heap di bawah 15 MiB pada satu container sintetis.
- `osc_rest` saat ini belum memiliki route penerima insiden atau metrik Docker. Oleh sebab itu, pengiriman ke backend nyata dan target latensi/RAM pada daemon produksi belum dapat dinyatakan tercapai. URL endpoint perlu ditetapkan setelah kontrak backend tersedia.

## Status Verifikasi

- `passed`: `go test ./...` pada `osc_auto` (dijalankan dengan akses port lokal untuk tes lama).
- `passed`: `GOOS=windows GOARCH=amd64 go build ./cmd/agent`.
- `passed`: uji sintetis event, HMAC, metrik, dan heap di `internal/docker`.
- `not run`: pengujian dengan Docker Engine nyata, penerimaan oleh `osc_rest` nyata, dan pengukuran RAM proses pada beban produksi.
