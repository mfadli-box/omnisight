# Catatan Kerja MP-SE02-AG

## Objektif

Mendeteksi perubahan berkas sensitif host dan mengirim audit SIEM berisi checksum SHA-256 dalam waktu kurang dari 500 ms.

## Scope/Keputusan

- Menambahkan pemantau `fsnotify` pada direktori induk `/etc/passwd` dan `/etc/shadow` di Linux, serta `C:\Windows\System32\drivers\etc\hosts` di Windows. Pemantauan direktori memungkinkan deteksi penggantian berkas secara atomik.
- Mengirim event dengan format Wazuh yang diterima endpoint `POST /api/v1/se/siem/ingest`. Isi `full_log` hanya memuat path, jenis aksi, checksum, dan waktu; isi berkas dan token tidak dicatat.
- Mengaktifkan pemantau jika `OMNISIGHT_SIEM_INGEST_URL` diisi. `OMNISIGHT_SIEM_TOKEN` wajib berisi kredensial bearer yang diterima endpoint. URL wajib HTTPS atau loopback lokal.
- `OMNISIGHT_FIM_PATHS` dapat mengatur daftar path absolut sesuai pemisah path OS (`:` di Linux, `;` di Windows). Pada deployment container, direktori `/etc` host perlu dipasang read-only, misalnya ke `/host/etc`, lalu path FIM diarahkan ke `/host/etc/passwd:/host/etc/shadow`. Mount direktori diperlukan agar penggantian berkas atomik tetap teramati.
- Pengiriman memakai antrean berbatas 64 event, timeout 10 detik, dan tanpa mengikuti redirect. Kegagalan baca atau pengiriman dilaporkan melalui log tanpa rahasia.

## Hasil Eksekusi

- Menambahkan `internal/fim/watcher.go` dan menghubungkannya ke `cmd/agent/main.go`.
- Menambahkan dependensi `github.com/fsnotify/fsnotify` versi 1.9.0.
- Menambahkan tes untuk perubahan langsung, penggantian atomik, checksum, batas 500 ms, dan penolakan URL tidak aman.
- Integrasi langsung ke backend belum diuji. Endpoint saat ini mewajibkan JWT dengan hak `SE02 CREATE` dan superadmin; token agen biasa tidak memenuhi syarat itu. Penyediaan kredensial layanan dengan hak minimum memerlukan perubahan kontrak autentikasi backend.
- Pembacaan `/etc/shadow` memerlukan izin OS yang sesuai; tanpa izin, pemantau melaporkan kegagalan dan tidak mengirim checksum untuk berkas itu.

## Status Verifikasi

- `passed`: `go test ./...` pada `osc_auto/`.
- `passed`: build `GOOS=windows GOARCH=amd64 CGO_ENABLED=0` untuk `./cmd/agent`.
- `not run`: uji end-to-end terhadap backend SIEM aktif dan berkas host produksi.
