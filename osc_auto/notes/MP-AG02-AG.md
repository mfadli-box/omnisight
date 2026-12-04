# MP-AG02-AG — Pengumpul laporan kerja lokal

## Objektif

Mendeteksi laporan Markdown baru pada `osc_note/` dan mengirim metadata beserta checksum ke backend dalam kurang dari 10 detik setelah berkas dibuat.

## Scope/Keputusan

- Agen memindai direktori setiap satu detik ketika `OMNISIGHT_WORKLOG_URL` diatur. Direktori dapat diatur dengan `OMNISIGHT_WORKLOG_DIR`, dengan nilai bawaan `osc_note`.
- Endpoint yang diharapkan adalah HTTPS `POST /api/v1/agent/work-log`. Payload berisi `agent_id`, `doc_path`, `filename`, `checksum_sha256`, dan `size_bytes`. Autentikasi memakai token agen yang sudah digunakan untuk konteks tenant.
- Hanya berkas biasa bernama `YYYYMMDD-XXX.md` sampai 512 KiB yang diproses. Symlink diabaikan. Respons HTTP sukses menjadi tanda terima; kegagalan dicoba kembali pada pemindaian berikutnya. Perubahan checksum dikirim ulang.
- Backend perlu menyediakan endpoint tersebut serta akses ke isi berkas `osc_note/` agar dapat membuat antrean dan mengunggah dokumen ke Directus. Implementasi backend berada di luar scope peran `ai-auto`.

## Hasil Eksekusi

- Menambahkan `internal/worklog/collector.go` dan mengaktifkannya dari agen apabila `OMNISIGHT_WORKLOG_URL` tersedia.
- Menambahkan pengujian pengiriman, pengulangan setelah gagal, perubahan berkas, batas ukuran, symlink, HTTPS, serta deteksi otomatis saat agen berjalan.

## Status Verifikasi

- `passed`: `go test ./...` pada `osc_auto`.
- `passed`: `GOOS=windows GOARCH=amd64 GOCACHE=/tmp/omnisight-go-cache go build -o /tmp/omnisight-agent-ag02.exe ./cmd/agent`.
- `not run`: sinkronisasi end-to-end ke backend dan Directus, karena endpoint penerimaan agen belum tersedia.
