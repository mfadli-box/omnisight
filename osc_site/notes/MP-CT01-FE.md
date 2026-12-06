# MP-CT01-FE — Editor Docker Compose dan status container

## Objektif

Mengoperasikan Docker Stack dari halaman `/ct/stacks` pada perusahaan aktif.

## Scope/Keputusan

Operator memilih stack melalui nama karena API CT01 mengakses stack berdasarkan nama. Editor dimulai dengan dokumen kosong karena endpoint status hanya menyediakan data container. Draft berada dalam memori halaman. Deploy, Restart, dan Stop berlaku untuk seluruh stack dan memerlukan konfirmasi nama target.

## Hasil Eksekusi

Monaco Editor dan parser YAML dimuat dari aplikasi. Kesalahan sintaks ditandai pada editor dan memblokir Deploy. Grid menerjemahkan state dan health Docker menjadi RUNNING, STOPPED, DEGRADED, atau HEALTHY. Setelah aksi, halaman meminta status terbaru melalui BFF. Backend memutuskan akses READ dan EXECUTE berdasarkan sesi.

## Status Verifikasi

- `passed` — `npm run build` untuk build produksi dan pemeriksaan tipe.
- `passed` — Chromium pada viewport 390 × 844 dengan API simulasi di belakang BFF. Uji mencakup stack kosong, kunci YAML duplikat, Deploy yang diblokir, koreksi YAML, payload deploy, empat status, Restart, Stop, dan pembacaan ulang dalam cakupan perusahaan.
- `not run` — Operasi terhadap Docker Engine nyata.

## Revisi pemilih Target Host

- Operator dengan izin EXECUTE memilih host aktif dari perusahaan sebelum menjalankan **Deploy Stack**. Daftar menunjukkan nama, IP yang terdaftar, dan status. Host offline menampilkan peringatan dan memblokir deploy.
- BFF mengirim `host_id`, `stack_name`, dan `compose_content`. Backend mencocokkan host dengan Docker Engine lokal dan memverifikasi status saat menerima permintaan.
- `passed` — Build Next.js, pemeriksaan tipe, dan Chromium pada lebar 320, 390, dan 1440 piksel dengan backend simulasi. Pemeriksaan mencakup YAML invalid, host belum dipilih, host offline, payload yang diteruskan, empat status container, Restart, serta Stop.
- `passed` — Kontrak payload baru dan penolakan host offline pada Docker Engine nyata menggunakan stack pengujian sementara.
