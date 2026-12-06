# Peninjauan OmniSight Tahap 0–3

## Objektif

Menyediakan deployment Docker yang bisa ditinjau melalui dashboard desktop dan mobile. Tahap mengikuti pemetaan micro-prompt OmniSight, yaitu CM00 pada Tahap 0, CM01–CM03 dan AG02 pada Tahap 1, CT01–CT02, MN01–MN02 dan NP01 pada Tahap 2, serta SE01–SE02, AM01–AM03 dan NP02 pada Tahap 3.

## Akses peninjauan

Dari host Docker, buka [halaman masuk OmniSight](http://localhost:36665/login). Pilih **PT OmniSight Holding Corp**, masuk dengan akun peninjau, lalu pilih **Buka Dashboard**. Pilih **Head Office Jakarta** pada pemilih Area untuk memuat inventaris toko dan subnet demo. Akun peninjau memiliki izin baca dan layanan menerapkan batas tambahan pada operasi global.

## Scope/Keputusan

| Tahap | Hasil |
| --- | --- |
| 0 | Dashboard dengan kartu konteks, pencarian modul sesuai izin, sidebar desktop, dan menu modal mobile. |
| 1 | Login dan sesi BFF, matriks izin CM02, antrean audit dan rotasi log CM03, registrasi Agent berbasis token bootstrap, serta registrasi dan antrean laporan AG02. |
| 2 | Regresi layanan stack dan kontainer, metrik host, probe uptime, dan data virtual host Nginx. Compose mempertahankan override telemetri Docker serta probe penerapan sebelumnya. |
| 3 | Inventaris dan vault akun merchant, validasi benturan rak serta data sensor, CMDB toko dan tiket offline, serta alokasi jaringan dan observasi pasif IPAM. PAM dan SIEM tetap mengikuti mandat dan konfigurasi layanan masing-masing. |

Migrasi diterapkan setelah membuat cadangan PostgreSQL. Penggantian kontainer terbatas pada layanan aplikasi OmniSight. Valkey, PostgreSQL, MongoDB, RustFS, dan proyek Docker lain tetap berjalan selama deployment. Role rotasi menerima kepemilikan tabel log IPAM dan partisinya dengan izin terbatas untuk mencatat pekerjaannya.

## Status Verifikasi

- `passed` — Tujuh layanan Docker OmniSight berstatus `healthy` setelah deployment. Halaman login mengembalikan HTTP 200, heartbeat Agent baru, perangkat demo `ONLINE`, dan pekerjaan rotasi CM03 tercatat `SUCCESS`.
- `passed` — Build Docker Rust, Next.js, dan Go. Unit test Go di Linux dan kompilasi target Windows amd64.
- `passed` — Regresi suite tahap 0–2 dan pengujian audit serta partisi CM03. Beberapa kasus dengan fixture opsional pada suite tahap 2 dilewati, termasuk worker dan variasi kontrak yang memerlukan konfigurasi khusus.
- `passed` — Bootstrap PostgreSQL sementara, penerapan migrasi ulang, dan integrasi vault, benturan rak, pemetaan terminal kasir, serta klaim subnet serentak. QA juga memeriksa rotasi dengan role khusus, pendaftaran Agent dengan token berumur pendek, penolakan perubahan fingerprint, akses tenant menggunakan identitas hasil registrasi, serta pembatasan perubahan matriks CM02 kepada superadmin.
- `passed` — Laporan AM03, tiket offline dan deduplikasi, observasi NP02 dari alokasi aktual, sensor serta peringatan overheat AM02, dan antrean laporan AG02 yang idempoten. Retry serta pembaruan Markdown Directus diuji menggunakan API simulasi.
- `passed` — Chromium pada lebar 1440, 390, dan 320 piksel. Alur meliputi login, filter modul, pemilih area, drawer mobile, CM02, AM01–AM03, NP02, dan logout.
- `not run` — Penerbitan sertifikat ACME publik, sesi bastion ke host operasional, HRIS/Directus/Wazuh eksternal, polling perangkat fisik, dan eksekusi binari Agent pada mesin Windows. Integrasi tersebut memerlukan lingkungan dan target yang telah diprovisi.

Aturan pemasangan ulang dan pengaktifan integrasi opsional ada pada [README](../../README.md).
