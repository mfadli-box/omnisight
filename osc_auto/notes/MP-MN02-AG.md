# MP-MN02-AG — Probe sintetik jaringan lokal

## Objektif

Menyediakan pemeriksaan ICMP, TCP, HTTP, dan HTTPS pada agent Go, termasuk latensi, status, dan sisa masa berlaku sertifikat TLS.

## Scope/Keputusan

- Target berasal dari berkas JSON lokal pada `OMNISIGHT_PROBE_TARGETS_FILE`; seluruh host target wajib berupa alamat IP literal.
- TCP hanya menerima port `80`, `443`, `22`, dan `5432`. HTTP tidak mengikuti redirect. HTTPS mencatat tanggal kedaluwarsa sertifikat lalu memverifikasi rantai dan nama sertifikat sebelum status dapat menjadi `UP` atau `SSL_WARN`.
- Maksimal 100 probe berjalan bersamaan dengan batas waktu dua detik per target. Worker membaca ulang daftar target setiap 30 detik.
- Jika `OMNISIGHT_PROBE_TARGETS_FILE` diatur, agent mengirim laporan JSON ke `OMNISIGHT_PROBE_REPORT_URL` dengan `X-Agent-ID` dan `X-Agent-Signature` (HMAC-SHA256). URL harus memakai HTTPS atau loopback Docker yang disetujui.

## Hasil Eksekusi

- Menambahkan `internal/probe/pinger.go`, `internal/probe/worker.go`, dan integrasi opsional pada `cmd/agent/main.go`.
- Format berkas target adalah array objek dengan `target_id`, `target_type`, `endpoint_url`, `expected_code`, dan `ssl_warn_days`.
- Format laporan memuat `agent_id`, `timestamp`, dan `results`; tiap hasil memuat `status`, `latency_ms`, `http_status_code` bila ada, serta `ssl_days_remaining` bila sertifikat terbaca.
- Backend MN02 saat ini memeriksa target melalui poller Rust dan belum memiliki endpoint penerima laporan probe Go. Pengiriman nyata ke backend menunggu kontrak endpoint tersebut.

## Status Verifikasi

- `passed`: `go test ./internal/probe` pada Linux; 100 target HTTP lokal selesai dalam kurang dari tiga detik, pemeriksaan tanggal kedaluwarsa, validasi target, dan laporan HMAC ke penerima lokal lolos.
- `passed`: `GOOS=windows CGO_ENABLED=0 go build ./internal/probe`.
- `not run`: pengiriman ke backend MN02 dan rangkaian tes agent penuh karena endpoint laporan belum tersedia serta dependensi Go paket lain belum tersedia pada cache lingkungan ini.
