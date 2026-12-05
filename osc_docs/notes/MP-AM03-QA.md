# Catatan kerja MP-AM03-QA

## Objektif

Menguji relasi inventaris toko, pemetaan EDC ke kasir, dan pemicu tiket saat perangkat offline.

## Scope/Keputusan

Suite `osc_docs/test_flows/AM03-F.py` menguji relasi lima tabel dan perubahan target POS dalam transaksi yang dibatalkan. Pengujian database hanya berjalan dengan `AM03_DISPOSABLE_DATABASE=yes`, `AM03_TEST_DATABASE_URL`, `psql`, seed toko, dan migrasi `osc_rest/src/infrastructure/am03.sql` pada database uji. URL database diberikan melalui lingkungan, bukan disimpan dalam repositori. Uji agent menggunakan pengujian Go yang memeriksa laporan OFFLINE dan tanda tangan HMAC.

## Hasil Eksekusi

API inventaris AM03 saat ini hanya mengembalikan EDC dan signage; telephony, POS, dan account belum tersedia sebagai daftar pada respons. Agent dapat melaporkan status ke endpoint yang dikonfigurasi, tetapi endpoint ingest AM03 dan pemicu auto-ticket belum tersedia. Karena itu alur auto-ticket belum dapat diverifikasi dan penerimaan kriteria integrasi belum terpenuhi.

## Status Verifikasi

- `passed`: `python3 -m unittest -v osc_docs/test_flows/AM03-F.py` di luar sandbox: satu uji laporan agent lulus, dua uji dilewati.
- `not run`: uji relasi lima tabel dan perubahan pemetaan POS, karena database uji disposable yang dikonfigurasi belum tersedia.
- `not run`: uji auto-ticket end-to-end, karena endpoint ingest dan pemicunya belum tersedia.
- `passed`: `git diff --check` sebelum penambahan catatan.
