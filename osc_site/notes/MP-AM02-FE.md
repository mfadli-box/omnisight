# MP-AM02-FE — Peta rak DCIM

## Objektif

Menampilkan penempatan perangkat hingga 42U, memindahkan perangkat, serta memantau daya dan estimasi beban panas dari halaman `/am/dcim-racks`.

## Scope/Keputusan

Daftar rak mengikuti perusahaan aktif. Izin baca dan ubah memakai AM02. BFF meneruskan permintaan ke API Rust dengan sesi dari cookie HttpOnly. API mengharuskan daya dan berat saat menyimpan, sehingga perangkat lama yang salah satu nilainya kosong hanya dapat dilihat.

## Hasil Eksekusi

Diagram menampilkan tinggi aktual perangkat, termasuk 1U, 2U, dan 4U. Posisi tujuan adalah unit terbawah perangkat. Operator dapat menyeret perangkat atau memilih unit awal dengan papan ketik. Setelah upaya penyimpanan, halaman memuat ulang peta dari API.

Pengukur daya memakai total watt yang diketahui dan kapasitas PDU. Estimasi panas mengasumsikan seluruh daya tersebut dilepas sebagai panas di dalam rak, sebesar 3,41214 BTU/jam per watt. UI menandai data daya yang belum lengkap dan ketiadaan pembacaan sensor suhu.

## Status Verifikasi

- `passed` — build produksi Next.js dan pemeriksaan TypeScript.
- `passed` — Chromium melalui BFF dengan API simulasi, untuk 42 slot, peringatan kelebihan 100 W, estimasi panas, penolakan tabrakan, perpindahan 2U dengan drag-and-drop dan pemilih unit hingga U41–U42, serta pembacaan ulang posisi.
- `not run` — pengujian menyeluruh terhadap layanan Rust dan basis data aktif.
