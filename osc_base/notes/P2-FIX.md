# Skema dan data demo Tahap 2

## Objektif

Menyiapkan penyimpanan counter I/O disk, penempatan probe, telemetri Docker, dan metadata sertifikat.

## Scope/Keputusan

Migrasi `P2-FIX.sql` bersifat aditif dan dipakai oleh bootstrap serta volume lama. Data demo menambah izin baca ke peran demo dan menambahkan target khusus OmniSight.

## Hasil Eksekusi

Migrasi diterapkan dalam satu transaksi ke PostgreSQL yang aktif. Data dari volume lama tetap tersedia. Agen melaporkan probe dan metrik Docker dengan identitas servernya.

## Status Verifikasi

`passed` — Bootstrap PostgreSQL sementara, migrasi pada volume aktif, persistensi telemetri, dan pembacaan melalui BFF demo.
