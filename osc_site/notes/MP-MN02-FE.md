# MP-MN02-FE · Pemantauan uptime dan SSL

## Objektif

Menampilkan hasil probe perusahaan aktif dan menandai sertifikat HTTPS dengan sisa masa berlaku kurang dari 30 hari.

## Scope/Keputusan

Halaman meminta data lewat BFF dengan header `X-Company-ID` setiap 60 detik. Kontrak baca yang disiapkan untuk backend adalah `GET /api/v1/mn/uptime?company_id=…` dengan autentikasi sesi dan pemeriksaan akses perusahaan serta izin baca MN02 oleh backend. Endpoint baca ini belum tersedia pada router Rust saat implementasi frontend.

Respons berupa daftar target sesuai `src/validations/uptime.schema.ts`. Setiap target memuat `last_24h` (24 interval satu jam) dan `last_30d` (30 interval satu hari), dari terlama ke terbaru. Setiap interval memuat jumlah probe, jumlah probe sukses, dan latensi rata-rata dalam milidetik. Interval kosong memuat dua jumlah nol dan latensi null.

## Hasil Eksekusi

Kartu menampilkan status probe terakhir, ketersediaan berbobot jumlah probe untuk tiap periode, dan grafik latensi dengan skala per periode. Interval dengan kegagalan berwarna merah. Banner menampilkan sertifikat terdekat dengan kedaluwarsa terlebih dahulu. Pergantian perusahaan membatalkan permintaan lama.

## Status Verifikasi

- `passed` — uji render komponen dengan data sintetis untuk status 200 dan 503, ketersediaan 75%, latensi, periode kosong, penyamaran UUID, serta sisa sertifikat 29, 30, 0, negatif, dan null. Skema menerima fixture valid dan menolak jumlah interval yang keliru.
- `passed` — pemeriksaan TypeScript dan build produksi Next.js. Daftar rute build memuat `/mn/uptime`.
- `not run` — uji ujung ke ujung dengan sesi pengguna dan data probe nyata menunggu endpoint baca Rust.
