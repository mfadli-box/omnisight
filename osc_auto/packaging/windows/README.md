# NorthAxisAgent A3.6 untuk Windows x64

Paket instalasi permanen memakai biner A3.6. Skrip dan biner belum ditandatangani. Cocokkan SHA-256 ZIP dengan nilai yang diterima secara terpisah sebelum ekstraksi. Gunakan direktori yang hanya bisa diubah administrator. Ikuti kebijakan eksekusi organisasi dan pertahankan antivirus aktif.

## Pembaruan instalasi permanen A3.5

Pastikan REST sudah mendukung buffer 24 jam. Gunakan PowerShell Administrator 64-bit dari folder baru. Pastikan instalasi A3.5 sehat dan simpan paket asal. Pembaruan memulai ulang layanan sebentar, mempertahankan direktori state, pengaturan dan kunci, serta mencoba mengembalikan biner lama jika startup gagal.

~~~powershell
.\Setup-Agent.ps1 -Mode Upgrade -WhatIf
.\Setup-Agent.ps1 -Mode Upgrade
.\Setup-Agent.ps1 -Mode Status
~~~

Periksa Antrean Terakhir Dilaporkan di Telemetri setelah sampel berikutnya diterima. Agen dapat menyimpan hingga 24 jam dengan batas 32 MiB dan 86.400 sampel. Sediakan ruang tambahan untuk berkas sementara. Ketika penuh, sampel paling lama dikeluarkan. Hindari rotasi kunci selama pemulihan antrean.

## Pemasangan Baru CKU

Gunakan PowerShell 64-bit 5.1 atau lebih baru sebagai Administrator. Pastikan instalasi uji sudah dibersihkan. Jangan memakai satu ID untuk dua mesin. Simpan kunci dari halaman Telemetri di folder terlindungi. Gunakan unduhan terbaru untuk ID yang sama. Kunci lokal buatan sendiri tidak berlaku.

Jalur cadangan IP memerlukan kepercayaan mesin Windows terhadap CA situs internal. Minta administrator memverifikasi dan mendistribusikan CA melalui kebijakan perusahaan jika diperlukan. Jangan menonaktifkan verifikasi TLS. Kedua URL memakai listener CKU yang sama.

~~~powershell
$params = @{
    AgentId = 'CONTOH-01'
    Endpoint = 'https://nax-tower.pronasindo.com/api/v1/telemetry/ingest'
    BackupEndpoint = 'https://172.27.22.66:36663/api/v1/telemetry/ingest'
    KeyFile = 'D:\RahasiaUji\hmac_key'
}
.\Setup-Agent.ps1 @params -WhatIf
.\Setup-Agent.ps1 @params
~~~

Ganti parameter sesuai mesin. BackupEndpoint opsional. Skrip memeriksa checksum biner, memasang layanan otomatis NorthAxisAgent di Program Files dengan akun LocalService dan menunggu hingga 60 detik untuk penanda pengiriman. Jika startup gagal, skrip mencoba membatalkan instalasi. Jika hanya pengiriman gagal, layanan tetap berjalan. Periksa kredensial, waktu sistem, jaringan dan TLS. Jangan menjalankan Test-Agent.ps1 pada instalasi permanen.

## Pemeriksaan dan pemulihan

~~~powershell
.\Setup-Agent.ps1 -Mode Status
~~~

Ulangi setelah reboot. Status memeriksa layanan serta penanda pengiriman berumur maksimal 150 detik. Cocokkan waktu sampel setelah boot di Telemetri. Periksa label Utama atau Cadangan. Satu pengiriman sukses hanya membuktikan satu jalur.

Untuk menguji jalur IP pada mesin uji, sebelum instalasi permanen gunakan paket uji yang telah disetujui dengan URL IP sebagai satu-satunya Endpoint. Tunggu PASS pembersihan. Pengujian perpindahan otomatis memerlukan gangguan terkontrol jalur utama dan pemeriksaan kembalinya label Utama setelah pulih.

## Pengelolaan Endpoint

Buka Telemetri Sistem dan pilih Manajemen Agen. Klik ID agen, periksa konfigurasi terakhir dan catat rencana melalui Atur Endpoint menggunakan origin HTTPS tanpa path. Admin mesin memeriksa tujuan dan menambahkan path ingest saat menerapkan rencana. Gunakan hanya server yang disetujui perusahaan. Perubahan menghentikan layanan sebentar. Tanpa BackupEndpoint, konfigurasi cadangan dihapus. Bila startup atau pemeriksaan pengiriman gagal, skrip mencoba memulihkan konfigurasi asal. Cocokkan konfigurasi yang dilaporkan dengan rencana sesudah sinkronisasi.

~~~powershell
.\Setup-Agent.ps1 -SetEndpoints -Endpoint 'https://nax-tower.pronasindo.com/api/v1/telemetry/ingest' -BackupEndpoint 'https://172.27.22.66:36663/api/v1/telemetry/ingest' -Confirm
~~~

Riwayat pemasangan dan upgrade tersedia sejak versi A3.3 melalui laporan pertama yang diterima server setelah tindakan lokal. Layanan melaporkan origin tanpa path atau kredensial.

## Pelepasan

~~~powershell
.\Setup-Agent.ps1 -Mode Uninstall -Confirm
~~~

Pelepasan menghentikan layanan dan menghapus biner, salinan kunci serta antrean lokal. Tunggu pengiriman antrean selesai sebelum pelepasan. Berkas sumber dan kredensial server tetap ada. Cabut kredensial bila agen dipensiunkan. Gunakan paket sesuai versi terpasang untuk pelepasan.

Bila instalasi sebelumnya sudah dihapus, gunakan Pemasangan Baru dengan ID dan kunci yang masih aktif. Setelah layanan dihapus, installer A3.6 mengirim laporan bertanda tangan sebelum membersihkan berkas. Riwayat uninstall memerlukan koneksi dan laporan instalasi sebelumnya yang cocok. Peringatan pengiriman tidak membatalkan penghapusan lokal. Pencabutan kredensial dilakukan terpisah di Manajemen Agen.

Mode Status menampilkan versi dan waktu UTC pengiriman terakhir. Saat upgrade atau perubahan endpoint, penanda lama dihapus setelah layanan berhenti. Tunggu penanda baru sebelum menyimpulkan pengiriman berhasil. Jika PowerShell mewajibkan tanda tangan, gunakan paket yang ditandatangani sesuai kebijakan organisasi.

## Diagnostik Lokal

Jalankan `.\Setup-Agent.ps1 -Mode Diagnose` setelah pemasangan atau upgrade A3.6. Periksa status layanan, penanda pengiriman, sumber atau status waktu, validasi TLS, masa berlaku sertifikat dan respons HEAD untuk setiap jalur terkonfigurasi. Pemeriksaan tidak memuat kunci HMAC maupun mengubah waktu, layanan atau konfigurasi. Hasil hanya berlaku dari konteks pengguna yang menjalankan pemeriksaan.

HTTP 405 berarti metode HEAD ditolak. Pastikan POST diterima melalui status dan waktu sinkronisasi di server. Selisih dari header Date adalah perkiraan terhadap server atau proxy yang menjawab. Selisih absolut mulai 10 detik dan sisa masa berlaku sertifikat kurang dari 30 hari memicu peringatan. Pemeriksaan kedua alamat tidak membuktikan perpindahan otomatis saat gangguan.
