# Dashboard Tahap 2

## Objektif

Menampilkan CT01, CT02, MN01, MN02, dan NP01 melalui sesi pengguna dan BFF.

## Scope/Keputusan

Menggunakan pola dan komponen dashboard yang tersedia. Tombol tindakan mengikuti izin profil dan backend tetap memeriksa setiap operasi. Data grafik memakai stempel waktu sampel dan identitas server sebagai pemilih internal.

## Hasil Eksekusi

Halaman stack menampilkan CPU dan memori serta tindakan Start. Terminal menyinkronkan ukuran layar. Halaman metrik, uptime, dan proxy membaca kontrak backend Tahap 2.

## Status Verifikasi

`passed` — TypeScript, build Next.js, login demo, pembacaan REST melalui BFF, dan log demo melalui WebSocket.
