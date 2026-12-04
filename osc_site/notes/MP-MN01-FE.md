# MP-MN01-FE · Dashboard telemetri agen

## Objektif

Menyajikan metrik server dan status agen pada halaman `/mn/agent-metrics`.

## Scope/Keputusan

Dashboard membaca data melalui BFF dengan cakupan perusahaan aktif. Setelah setiap respons, halaman menjadwalkan permintaan berikutnya dalam 10 detik. Grafik menggunakan waktu pengamatan browser dan menyimpan paling banyak 60 pengamatan selama halaman terbuka.

## Hasil Eksekusi

Pemilih server mengendalikan indikator CPU dan RAM serta grafik beban, I/O disk, dan throughput jaringan. Tabel menampilkan semua agen dalam respons, status heartbeat, serta persentase CPU, RAM, dan disk terpakai.

Endpoint baca saat ini menyediakan hostname, heartbeat, CPU, RAM, dan kapasitas disk terpakai. Grafik laju menunggu nilai baca/tulis dan terima/kirim dalam byte per detik. Status eksplisit `DEGRADED` dapat ditampilkan apabila backend mengirimkannya. Heartbeat kosong ditampilkan sebagai “Belum melapor”.

## Status Verifikasi

- `passed` — pemeriksaan TypeScript, build produksi Next.js, dan uji handler GET BFF dengan upstream sintetis.
- `not run` — uji browser dengan sesi pengguna dan telemetri agen langsung.
