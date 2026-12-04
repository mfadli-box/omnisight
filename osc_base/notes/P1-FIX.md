# Isolasi area Tahap 1

## Objektif

Membatasi pembacaan baris `dat_area` oleh role API.
Mengaktifkan akses seluruh modul untuk akun `admin_omni`.

## Scope/Keputusan

Konteks transaksi membawa perusahaan dan pengguna aktif atau identitas Agent. Kebijakan memeriksa grant `trx_user_area` atau penempatan `dat_server`. Role operator PostgreSQL tetap dapat menyiapkan data master.
Cakupan perusahaan mengikuti grant `CP-HOLDING` yang sudah ada. Role `SUPERADMIN` diperiksa sebelum perubahan dan hanya dipakai oleh akun tersebut.

## Hasil Eksekusi

Initial versi `P1-FIX.sql` dirujuk bootstrap untuk instalasi baru. Volume aktif menjalankan berkas migrasi yang sama secara transaksional.
PostgreSQL aktif menyimpan `CREATE`, `READ`, `UPDATE`, `DELETE`, dan `EXECUTE` untuk seluruh 20 modul aktif. Token sesi memuat izin saat login sehingga akun perlu masuk kembali untuk mendapatkan izin terbaru.

## Status Verifikasi

`passed` pada PostgreSQL sementara. Query tanpa konteks mengembalikan nol area. Query dengan konteks perusahaan dan pengguna hanya mengembalikan area yang diberikan.
`passed` pada volume aktif. Migrasi diterapkan secara transaksional. Agent Docker dan akun peninjau didaftarkan pada `CP-HOLDING` / `AR-HQ` sebagai bagian dari data demo.
`passed` Query setelah commit mengonfirmasi akun aktif dan izin lengkap pada 20 modul.
`not run` Login interaktif menggunakan kredensial akun tersebut.
