# MP-CT02-FE — Image, terminal, dan log container

## Objektif

Menyediakan akses operator ke inventaris image, terminal interaktif, log ANSI langsung, serta prune pada host Docker yang dipilih.

## Scope/Keputusan

Halaman `/ct/images` menggunakan perusahaan aktif dari sesi dan nama host dari inventaris. Izin CT02 READ membuka halaman dan log. UI menampilkan terminal dan prune untuk pengguna dengan EXECUTE. Backend perlu memverifikasi izin dan kepemilikan host atau container pada setiap operasi.

Karena rute backend belum terdaftar, frontend memakai kontrak berikut untuk integrasi.

- `GET /api/v1/ct/images?company_id=…` mengembalikan objek `hosts`. Setiap entri berisi `host_id`, `host_name`, `containers` dan `images`. Container menyediakan `container_id` Docker penuh serta `name`. Image menyediakan `repository`, `tag`, `size_bytes` dan `is_dangling`.
- `POST /api/v1/ct/images/prune?company_id=…` menerima objek `{ host_id }` dan mengembalikan `{ reclaimed_bytes }` setelah selesai.
- `/ws/v1/containers/:id/exec` menerima input terminal berupa teks. Endpoint exec dan logs mengirimkan keluaran terminal sebagai teks atau byte UTF-8 melalui WebSocket. Keduanya memakai sesi yang diteruskan oleh proxy server.

## Hasil Eksekusi

Operator dapat memilih host, membuka terminal atau log per container, serta mengonfirmasi prune untuk host tersebut. Setelah permintaan prune, halaman memuat ulang inventaris. Menutup modal melepaskan koneksi dan terminal.

## Status Verifikasi

- `passed` — Build produksi Next.js mencantumkan halaman CT02 dan rute BFF. Pemeriksaan sintaks server Node.js lulus.
- `passed` — Lima pemeriksaan handler BFF dengan upstream simulasi mencakup pembacaan inventaris, hasil prune, penolakan origin asing, sesi kosong, dan payload tanpa host.
- `not run` — Pengujian browser dengan stream TTY/log dan prune pada Docker nyata menunggu implementasi rute backend CT02.
