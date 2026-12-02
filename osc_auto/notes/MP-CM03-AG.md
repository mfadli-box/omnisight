# MP-CM03-AG — Rotasi log aplikasi host

## Objektif

Memutar log host `osc_auto` dan `osc_rest` setiap hari pukul 00:00 UTC atau saat ukuran file mencapai 100 MB, mengompresi arsip, dan menghapus arsip yang melewati masa simpan.

## Scope/Keputusan

- Pengelolaan log host Ubuntu memakai `logrotate` sesuai guardrail proyek. Biner agen menyediakan mode `--rotate-logs` yang memanggil `/usr/sbin/logrotate` dengan argumen tetap, tanpa shell atau perintah dari jaringan.
- Timer systemd memeriksa log setiap menit. `daily` dengan `TZ=UTC` memicu rotasi pada pergantian hari UTC; `maxsize 100M` memicu rotasi lebih awal saat pemeriksaan berikutnya.
- Retensi **14 hari** mengikuti guardrail yang diberikan pengguna. Micro-prompt meminta 90 hari; angka itu tidak diterapkan karena bertentangan dengan guardrail.
- `copytruncate` menjaga file log tetap tersedia bagi proses yang sedang menulis. Seperti mekanisme `copytruncate` pada umumnya, data yang ditulis tepat di antara penyalinan dan pemotongan file dapat hilang; aplikasi yang mendukung pembukaan ulang file log sebaiknya memakai mekanisme tersebut pada pengembangan berikutnya.
- Pembersihan tambahan pada worker menghapus hanya arsip `.gz` bernama `osc_auto.log-YYYYMMDDHHMMSS.gz` atau `osc_rest.log-YYYYMMDDHHMMSS.gz` yang lebih tua dari 14 hari, termasuk saat log aktif kosong. Symlink dan file lain diabaikan.
- Worker rotasi log host dijalankan hanya di Linux. Biner agen tetap dapat dikompilasi untuk Windows; mode rotasi host memerlukan `logrotate` Linux.

## Hasil Eksekusi

- Menambahkan `internal/logrotator/rotator.go`, mode CLI `--rotate-logs`, konfigurasi `deploy/logrotate.conf`, serta unit service dan timer systemd.
- Pemasangan host: salin biner ke `/usr/local/bin/omnisight-agent`; salin `logrotate.conf` ke `/etc/omnisight/logrotate.conf`; salin kedua unit ke `/etc/systemd/system/`; buat `/var/log/omnisight` dan atur izin tulis bagi aplikasi serta izin kerja bagi service rotasi; jalankan `systemctl daemon-reload` dan `systemctl enable --now omnisight-logrotate.timer`.
- Log aplikasi perlu diarahkan ke `/var/log/omnisight/osc_auto.log` dan `/var/log/omnisight/osc_rest.log` oleh konfigurasi deployment host. Perubahan ini tidak mengubah tujuan log aplikasi yang berjalan saat ini.

## Status Verifikasi

- `passed`: `GOCACHE=/tmp/omnisight-go-cache go test ./...` pada `osc_auto`.
- `passed`: kompilasi biner agen untuk Windows AMD64.
- `passed`: `logrotate -d osc_auto/deploy/logrotate.conf` dan validasi ekspresi timer dengan `systemd-analyze calendar`.
- `passed`: uji rotasi paksa memakai file sementara menghasilkan arsip gzip dan file log tetap dapat ditulis.
- `not run`: pemasangan dan aktivasi unit pada host produksi, serta pengujian ambang ukuran 100 MB di host produksi.
