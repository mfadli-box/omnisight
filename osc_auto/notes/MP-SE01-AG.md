# MP-SE01-AG — Tunnel PAM pada agen host

## Objektif

Menyediakan koneksi keluar terenkripsi dari agen ke gateway PAM untuk meneruskan sesi SSH atau RDP ke layanan lokal yang disetujui.

## Scope/Keputusan

- Worker aktif hanya bila `OMNISIGHT_PAM_TUNNEL_URL` diisi. URL wajib `wss://` tanpa kredensial, query, atau fragmen. TLS minimum 1.3.
- Target dipilih dari konfigurasi lokal `OMNISIGHT_PAM_SSH_TARGET` dan `OMNISIGHT_PAM_RDP_TARGET`, masing-masing berupa alamat IP loopback dan port. Pesan gateway tidak boleh menentukan alamat target.
- Gateway mengirim pesan pertama `start` dengan `session`, `protocol`, `nonce` heksadesimal 16 byte, `challenge` base64 32 byte, `issued_at` Unix detik, dan `signature` base64 HMAC-SHA256. Pesan HMAC adalah `agent_id + "\n" + session + "\n" + protocol + "\n" + nonce + "\n" + challenge + "\n" + issued_at`. Kunci HMAC adalah token agen. Agen menolak waktu di luar 30 detik, protokol tanpa target lokal, tanda tangan salah, dan nonce yang dipakai ulang.
- Setelah `start` valid, agen membuat pasangan kunci SSH Ed25519 di memori dan mengirim `ready` dengan `public_key` format SSH, `expires_at`, dan `signature` Ed25519 atas gabungan byte `challenge` dan teks `agent_id + "\n" + session + "\n" + expires_at + "\n" + challenge`. Gateway harus memverifikasi bukti tersebut dan menghentikan sesi pada `expires_at`.
- Frame `data` memakai base64 dengan `session` yang sama, maksimum 32 KiB per frame masuk dan 64 MiB total pada tiap arah. Frame `close` mengakhiri sesi. Agen menghentikan sesi setelah 30 menit. Kunci privat hanya ada di memori proses dan dihapus setelah bukti dibuat; tidak ada penulisan kunci ke disk.
- Endpoint gateway untuk koneksi balik agen belum ada di `osc_rest`. Integrasi memerlukan endpoint yang mengautentikasi agen, memverifikasi bukti Ed25519, memetakan sesi JumpServer aktif, dan meneruskan frame. Jalur SSH browser yang ada saat ini menghubungi host langsung dari backend.

## Hasil Eksekusi

- Menambahkan `internal/pam/tunnel.go`, menghubungkan worker opsional pada `cmd/agent/main.go`, dan menambahkan pengujian otorisasi, replay, konfigurasi target, serta kunci Ed25519.

## Status Verifikasi

- `passed` — `go test ./...` pada `osc_auto`.
- `passed` — `GOOS=windows GOARCH=amd64 go build ./cmd/agent` dengan keluaran di `/tmp`.
- `not run` — uji end-to-end dengan gateway PAM karena endpoint penerima agent belum tersedia.
