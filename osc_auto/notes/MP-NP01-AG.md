# MP-NP01-AG — Sinkronisasi konfigurasi Nginx

## Objektif

Menerima konfigurasi Nginx dari backend, memvalidasi dengan `nginx -t`, memasang berkas pada direktori `sites-available`, dan menjalankan reload hanya jika validasi berhasil.

## Scope/Keputusan

- Worker opsional aktif melalui `OMNISIGHT_NGINX_JOBS_URL` dan melaporkan hasil melalui `OMNISIGHT_NGINX_REPORT_URL`. Keduanya harus memakai HTTPS atau alamat loopback `127.0.0.1`, dengan jalur `/api/v1/agent/nginx/`.
- Kontrak pekerjaan: respons `GET` berupa JSON `id`, `name`, `content`; status `204` berarti tidak ada pekerjaan. Respons hasil `POST` memuat `job_id`, `agent_id`, `status`, dan `stderr` saat gagal. Permintaan memakai bearer token identitas agent.
- Nama berkas dibatasi ke nama `.conf` tanpa pemisah direktori; ukuran isi maksimal 1 MiB. Berkas target harus berupa berkas biasa, bukan symlink. Pemasangan memakai berkas sementara dan pergantian atomik.
- Pada Linux, worker mengelola tautan di `/etc/nginx/sites-enabled/` agar berkas kandidat ikut diperiksa oleh konfigurasi Nginx standar. Direktori tautan dapat diatur melalui `OMNISIGHT_NGINX_ENABLED_DIR`; konfigurasi induk Nginx harus menyertakan direktori ini. Pada Windows, konfigurasi induk harus menyertakan direktori `.conf` secara langsung atau `OMNISIGHT_NGINX_ENABLED_DIR` diatur jika tautan didukung.
- Jika `nginx -t` atau reload gagal, berkas sebelumnya dipulihkan. Perintah memakai argumen tetap dan batas waktu sepuluh detik. Keluaran error dibatasi 16 KiB dan dikirim ke backend.
- Pada Windows, lokasi Nginx dan direktori konfigurasi harus diberikan melalui `OMNISIGHT_NGINX_BINARY` dan `OMNISIGHT_NGINX_CONFIG_DIR`; binari harus memiliki path absolut dan bernama `nginx.exe`.

## Hasil Eksekusi

- Menambahkan `internal/nginx/sync.go`, `internal/nginx/worker.go`, pengujian terkait, dan integrasi opsional di `cmd/agent/main.go`.
- Backend NP01 saat ini menjalankan worker Rust lokal dan belum menyediakan endpoint `GET /api/v1/agent/nginx/jobs` atau `POST /api/v1/agent/nginx/results`. Pengiriman pekerjaan Go ke backend belum dapat diuji secara menyeluruh sampai kontrak endpoint tersedia.

## Status Verifikasi

- `passed`: `go test ./internal/nginx`; jalur validasi gagal memulihkan berkas dan tidak memanggil reload, serta worker mengirim error ke penerima uji.
- `passed`: `go test ./cmd/agent` pada Linux.
- `passed`: `GOOS=windows CGO_ENABLED=0 go build ./cmd/agent`.
- `not run`: uji integrasi dengan backend NP01 karena endpoint pekerjaan dan laporan belum tersedia.
