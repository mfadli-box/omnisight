# MP-MN01-AG — Telemetri agent

## Objektif

Mengumpulkan metrik host dan proses setiap 10 detik serta mengirim payload JSON bertanda tangan HMAC SHA-256 ke backend.

## Scope/Keputusan

- Mengganti dependensi `gopsutil/v4` menjadi `gopsutil/v3` sesuai micro prompt. Stack utama Go tetap sama.
- Mempertahankan field telemetri lama untuk kontrak backend, lalu menambah total Disk I/O, throughput jaringan per detik, serta lima proses teratas berdasarkan CPU dan memori. Pengambilan proses memakai dua sampel agar pemakaian CPU proses dapat dihitung tanpa jeda tambahan.
- Menggunakan `agent_token` dari identitas agent sebagai rahasia HMAC sesuai kontrak registrasi dan endpoint tenant yang sudah ada. Tanda tangan dihitung dari byte JSON yang dikirim.

## Hasil Eksekusi

- Mengubah `src/collector/metrics.go` dan `cmd/agent/main.go` untuk koleksi berkelanjutan dan interval 10 detik.
- Memperluas pengujian koleksi dua sampel, batas jumlah proses, urutan proses, dan throughput jaringan.
- Build target Windows berhasil. Penerimaan pada backend nyata dan penggunaan CPU di Ubuntu 24.04/Windows 11 belum diukur.

## Status Verifikasi

- `passed` — `go test ./...` pada Linux dengan cache dan modul di `/tmp`. Percobaan pertama setelah migrasi v3 menemui uji PTY yang gagal karena output terpotong; pengulangan seluruh suite lulus.
- `passed` — build `GOOS=windows GOARCH=amd64 CGO_ENABLED=0 go build ./cmd/agent`.
- `passed` — `git diff --check`.
- `not run` — uji integrasi backend nyata dan pengukuran penggunaan CPU di Ubuntu 24.04/Windows 11.
