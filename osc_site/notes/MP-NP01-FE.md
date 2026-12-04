# MP-NP01-FE — Pengelola virtual host Nginx

## Objektif

Membuat dan mengedit konfigurasi virtual host serta memantau dan memicu perpanjangan sertifikat Let's Encrypt dari halaman `/np/proxy-manager`.

## Scope/Keputusan

Form mengikuti perusahaan aktif dan mengirim domain, host/IP dan port upstream, pengalihan HTTPS, serta HSTS. Perubahan menggunakan PATCH agar properti lain seperti `forward_scheme` tetap dikelola backend. BFF memeriksa cookie sesi, ID perusahaan, origin mutasi, dan format masukan. Backend harus memeriksa izin pengguna untuk operasi, perusahaan, dan host tujuan.

## Hasil Eksekusi

Kartu menampilkan domain, upstream, status sertifikat dan masa berlaku jika tersedia. Pengguna dapat memuat ulang daftar setelah permintaan perpanjangan diterima.

Kontrak integrasi yang disiapkan memakai `company_id` pada query setiap permintaan. Backend Rust pada checkout ini memiliki worker Nginx/Certbot dan masih memerlukan handler HTTP berikut.

| Metode | Rute internal | Hasil yang diharapkan |
| --- | --- | --- |
| GET | `/api/v1/np/vhosts` | Array host dengan lima properti form, `vhost_id` dan `certificate` bernilai null atau objek berisi `status` dan `valid_to`. |
| POST | `/api/v1/np/vhosts` | Simpan host baru. |
| PATCH | `/api/v1/np/vhosts/{id}` | Perbarui properti form host terpilih. |
| POST | `/api/v1/np/vhosts/{id}/renew` | Terima permintaan perpanjangan sertifikat. |

## Status Verifikasi

- `passed` — build produksi Next.js mencantumkan halaman NP01 dan rute BFF.

- `passed` — pemeriksaan TypeScript. Uji kontrak BFF dengan upstream simulasi memeriksa keempat operasi, penerusan scope perusahaan, penyaringan properti sertifikat, penolakan port nol, dan penolakan origin asing.
- `not run` — pengujian ujung ke ujung dengan backend nyata menunggu handler HTTP NP01.
