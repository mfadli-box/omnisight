# MP-MN02-BE · Pemeriksaan uptime dan sertifikat TLS

## Objektif

Memantau target HTTP, HTTPS, TCP, dan ICMP serta mencatat ketersediaan harian dan peringatan kedaluwarsa sertifikat.

## Scope/Keputusan

Scheduler memeriksa target aktif yang jatuh tempo setiap lima detik, dengan empat pemeriksaan paralel dan batas waktu lima detik per probe. HTTP dan HTTPS menggunakan URL lengkap serta membandingkan respons dengan `expected_code` tanpa mengikuti redirect. TCP menerima alamat host dengan port, sedangkan ICMP menerima nama host atau IP.

Untuk mengaktifkan worker, isi `UPTIME_ALLOWED_HOSTS` dengan nama host atau IP yang diizinkan, dipisahkan koma. Sertakan override `-f osc_rest/compose.mn02.yml` setelah `-f docker-compose.yml` ketika menjalankan Compose. Worker berhenti ketika daftar kosong. Image runtime menyertakan utilitas ping.

## Hasil Eksekusi

Setiap pemeriksaan memperbarui `trx_uptime_status`, menambah `trx_uptime_history` dan `log_uptime_check`, serta memperbarui `trx_uptime_summary_daily` dalam satu transaksi. Lock pada target dan pemeriksaan ulang jadwal mencegah duplikasi antar-replika. Persentase ketersediaan adalah proporsi probe sukses per target per hari UTC. Estimasi downtime bertambah satu interval terjadwal untuk setiap kegagalan, hingga 86.400 detik per hari.

Worker memeriksa sisa hari pada sertifikat peer setelah validasi TLS berhasil. TLS yang gagal diverifikasi menghasilkan status turun dan sisa hari kosong. Batas peringatan dan kritis bersifat inklusif. Saat tingkat peringatan berubah menjadi `CERT_WARNING` atau `CERT_CRITICAL`, PostgreSQL mengirim sinyal pada kanal `mn02_ssl_expiry` setelah commit. Payload memuat `target_id`, `severity`, dan `ssl_days_remaining`.

## Status Verifikasi

- `passed` — lima uji Rust MN02, termasuk HTTP, TCP, ICMP loopback, pembacaan DER, dan ambang sertifikat. Uji PostgreSQL 18 terisolasi memeriksa deduplikasi antar-poller, status turun, ketersediaan 50% untuk dua probe, estimasi downtime 60 detik, dan notifikasi peringatan serta kritis dari observasi TLS sintetis.
- `passed` — `cargo check --manifest-path osc_rest/Cargo.toml --locked --offline` dan validasi Compose dengan override MN02.
- `not run` — suite penerimaan `osc_docs/test_flows/MN02-F.py` belum tersedia. Handshake ke target HTTPS nyata dan ICMP di dalam image runtime belum diuji.
