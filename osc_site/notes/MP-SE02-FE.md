# MP-SE02-FE — Feed insiden dan kontrol WAF

## Objektif

Menampilkan insiden terbaru, persebaran IP sumber, dan kontrol aturan WAF pada halaman `/se/threat-guard`.

## Scope/Keputusan

Feed menggunakan `GET /api/v1/se/threats` melalui BFF. Backend menyediakan 100 insiden global terbaru untuk superadmin dengan izin baca SE02. Halaman meminta data kembali lima detik setelah permintaan sebelumnya selesai.

Untuk geolokasi lokal, pasang berkas MMDB berformat City yang dapat dibaca oleh proses Next.js dan isi `GEOIP_CITY_DB` dengan path berkas di dalam container. BFF juga menerima koordinat opsional dari backend melalui `location` dengan field `latitude`, `longitude`, dan `name`. IP yang tidak memiliki koordinat tetap masuk hitungan total. Alamat peer yang dicatat backend dapat merupakan alamat proxy. Peta dasar memakai garis pantai Natural Earth skala 1:110 juta (domain publik).

## Hasil Eksekusi

Feed menampilkan waktu, jenis ancaman, tingkat, IP, rute, dan tindakan. Peta mengelompokkan insiden pada koordinat yang sama. Nama lokasi dan jumlah insiden tersedia sebagai daftar teks.

Kontrol WAF menggunakan kontrak integrasi berikut.

- `GET /api/v1/se/waf/rules` mengembalikan larik objek dengan field `id` dan `enabled`. ID yang didukung adalah `SQLI_ATTEMPT`, `XXE_ATTEMPT`, `XSS_ATTEMPT`, dan `PATH_TRAVERSAL`.
- `PUT /api/v1/se/waf/rules/{id}` menerima objek dengan field boolean `enabled`. UI membaca ulang status sebelum mengonfirmasi perubahan.
- BFF meneruskan sesi pengguna dan memeriksa origin untuk mutasi. Backend perlu menegakkan izin SE02 dan menerapkan perubahan pada middleware WAF. Versi backend saat pengerjaan hanya menyediakan aturan tetap. Halaman menampilkan status layanan saat endpoint aturan belum tersedia.

## Status Verifikasi

- `passed` — TypeScript dan build produksi Next.js.
- `passed` — Chromium dengan viewport seluler dan backend simulasi melalui BFF asli. Uji mencakup pembaruan otomatis, marker dengan koordinat fixture, pengubahan aturan dan pembacaan ulang, penyamaran UUID, sesi kosong, penolakan origin, izin baca ditolak, dan endpoint aturan yang belum tersedia.
- `not run` — Resolusi alamat menggunakan berkas MMDB deployment serta perubahan kebijakan pada mesin WAF produksi.
