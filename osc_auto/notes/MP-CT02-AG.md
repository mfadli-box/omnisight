# MP-CT02-AG — Relay terminal host terkendali

## Objektif

Menyediakan worker terminal interaktif untuk agen host dengan koneksi WebSocket keluar ke backend, pembatasan proses lokal, dan pengiriman keluaran secara bertahap.

## Scope/Keputusan

- Relay hanya aktif bila `OMNISIGHT_TERMINAL_RELAY_URL` diisi dengan URL `wss://` tanpa kredensial, query, atau fragmen. Agen mengirim `Authorization: Bearer` dan `X-Agent-ID`. Backend wajib mengotorisasi operator, node, dan sesi sebelum mengirim pesan `start`.
- Pesan pertama harus `{"type":"start","profile":"date","nonce":"<32 karakter heksadesimal>","issued_at":<Unix detik>,"signature":"<base64 HMAC-SHA256>"}`. HMAC dihitung atas `agent_id + "\n" + profile + "\n" + nonce + "\n" + issued_at` dengan token agen. Agen menolak waktu di luar 30 detik, HMAC salah, dan nonce yang digunakan ulang.
- Profil Linux yang diizinkan: `date`, `uptime`, `memory`, `disk`, dan `echo`. Profil Windows: `host` dan `network`. Argumen dan path executable tidak diambil dari jaringan. `rm -rf /`, `mkfs`, shell umum, dan perintah lain ditolak sebelum eksekusi.
- Setelah `start`, backend dapat mengirim `{"type":"input","data":"<base64>"}`, `{"type":"resize","cols":80,"rows":24}`, dan `{"type":"eof"}`. Agen mengirim `output` berisi `stream` dan chunk base64 maksimum 4096 byte, lalu `exit` berisi `code`. Linux menggunakan pseudo terminal sehingga stdout/stderr menyatu sebagai `stream: "tty"`; Windows menggunakan pipe `stdout` dan `stderr` terpisah. Setiap sesi dibatasi lima menit dan keluaran total 8 MiB.
- Linux wajib memiliki cgroup v2 terdelegasi di `/sys/fs/cgroup/omnisight-agent`, termasuk `cgroup.kill`. Tiap proses dibatasi memori 128 MiB, 16 PID, CPU 20%, dan namespace user, mount, PID, network, IPC, serta UTS. Kegagalan menyiapkan isolasi menghentikan sesi. Windows membuat Job Object dengan batas memori, jumlah proses, dan penghentian turunan saat Job ditutup; proses dimulai dalam keadaan suspended, dimasukkan ke Job, lalu dilanjutkan.
- Proses agen yang berjalan dalam image Docker saat ini belum mendapat delegasi cgroup. Operator perlu menyiapkan delegasi cgroup v2 dan akses `/dev/ptmx` pada deployment sebelum mengaktifkan relay. Windows memakai pipe sehingga perubahan ukuran terminal hanya berlaku efektif pada Linux.

## Hasil Eksekusi

- Menambahkan `internal/terminal/relay.go`, adapter isolasi Linux/Windows, pengujian penolakan perintah, HMAC/replay, serta PTY Linux. Menghubungkan relay opsional ke `cmd/agent/main.go`.
- Menambahkan dependensi `github.com/gorilla/websocket` untuk koneksi WSS. Rute backend penerima relay agen belum tersedia pada checkout ini, sehingga alur dari UI ke host belum dapat diuji.

## Status Verifikasi

- `passed` — `go test ./...` pada `osc_auto`.
- `passed` — `GOOS=windows GOARCH=amd64 go build ./cmd/agent`.
- `passed` — uji PTY Linux, resize, penolakan profil berbahaya, HMAC, dan replay.
- `not run` — uji end-to-end dengan backend CT02 dan node nyata yang mempunyai cgroup v2 terdelegasi; target latensi produksi juga belum diukur.
