# MP-CM03-QA — Audit trail dan rotasi log

## Objektif

Memeriksa partisi log bulanan, penulisan audit trail, dan rotasi log host.

## Scope/Keputusan

Suite `osc_docs/test_flows/CM03-F.py` memeriksa routing `log_system_event` ke partisi bulan saat ini dan berikutnya, serta penulisan dan pembacaan `trx_audit_trail` dalam transaksi yang di-rollback. Ini belum menguji trigger, antrean, worker audit, atau pembuatan partisi otomatis. Rotasi host menjalankan `logrotate` dengan konfigurasi proyek yang diarahkan ke direktori sementara, termasuk kompresi dan penghapusan arsip lama.

Micro-prompt menyebut 90 hari, tetapi guardrail proyek menetapkan retensi 14 hari; konfigurasi menggunakan `maxage 14`. `maxage` diperiksa ketika log dirotasi, sehingga penghapusan tidak dijamin tepat pada hari ke-14 jika tidak ada rotasi.

## Hasil Eksekusi

Rotasi sementara menghasilkan arsip `.gz` yang dapat dibaca, mengosongkan log aktif, dan menghapus arsip lama. Pengujian database dilewati karena database uji terisolasi belum dikonfigurasi; `psycopg` juga tidak tersedia pada Python sistem. Skema awal menyediakan partisi tertentu hingga Januari 2027, tetapi pengujian ini belum membuktikan pembuatan partisi otomatis untuk bulan berikutnya. Kriteria rotasi partisi dan audit trail end-to-end belum terpenuhi.

## Status Verifikasi

- `passed`: `python3 -m unittest -v osc_docs/test_flows/CM03-F.py` untuk satu pengujian rotasi host.
- `not run`: dua pengujian database dan alur audit end-to-end; tidak ada database uji terisolasi yang dikonfigurasi.

## Menjalankan ulang

Siapkan database PostgreSQL khusus uji dengan skema dan migrasi CM03, instal `psycopg` versi 3, lalu atur `CM03_TEST_DATABASE_URL` secara aman dan `CM03_DISPOSABLE_DATABASE=yes`. Jalankan `python3 -m unittest -v osc_docs/test_flows/CM03-F.py`. Jangan gunakan database produksi. Hasil `OK` dengan `skipped` bukan bukti bahwa seluruh kriteria telah terpenuhi.
