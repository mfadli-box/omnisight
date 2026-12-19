# North Axis A3.7 · Uji Windows x64 untuk agen A3.6

Gunakan VM Windows sementara yang kosong. Jangan jalankan pada SVR-022103. Tidak ada upgrade produk. Ekstrak ZIP ke folder lokal baru yang hanya dapat diubah penguji. Periksa SHA-256 ZIP terhadap nilai yang diberikan terpisah. Ikuti kebijakan organisasi untuk biner dan skrip uji yang belum ditandatangani. Jangan menurunkan kebijakan eksekusi atau menonaktifkan antivirus. Tidak perlu memasang sertifikat atau memakai kunci CKU.

## Uji pengiriman tanpa instalasi

Jalankan dari PowerShell biasa, tanpa hak administrator. Program uji Go memakai data sintetis dengan dua penerima TLS pada loopback dan direktori sementara untuk antrean. Tidak ada koneksi ke server CKU.

~~~powershell
$qaArgs = @(
    '-test.v'
    '-test.timeout=2m'
    '-test.run=^(TestFailoverAndRecovery|TestBufferRestartAndReplay|TestReportUninstall|TestDiagnosticRoutes|TestSendTelemetryRetriesWithNewSignedNonce)$'
)
& ./NorthAxis-Transport-QA.exe @qaArgs
$LASTEXITCODE
~~~

Harapkan lima baris hasil uji PASS, penutup PASS dan kode keluar 0. Log TLS bad certificate dapat muncul saat pengujian penolakan sertifikat yang tidak dipercaya. Uji ini memeriksa komponen pengiriman, perpindahan jalur, pemulihan antrean dari disk, pengiriman ulang dengan nonce baru, diagnostik dan laporan uninstall sintetis. Tidak menguji perpindahan jalur layanan Windows terpasang secara menyeluruh.

## Uji instalasi, restart offline dan uninstall

Hanya di VM x64 sekali pakai tanpa instalasi NorthAxisAgent atau OmniSightAgent. Gunakan VM tanpa koneksi jaringan eksternal. Jalankan Windows PowerShell 64-bit sebagai Administrator di folder yang sama. Periksa skrip dan berkas terlebih dahulu. Test-OfflineService.ps1 menolak instalasi lama dan nama komputer SVR-022103. Uji memeriksa hash skrip dan biner A3.6 asli.

~~~powershell
.\Test-OfflineService.ps1 -DisposableVM -WhatIf
.\Test-OfflineService.ps1 -DisposableVM
~~~

Saat konfirmasi, periksa nama mesin uji. Skrip membuat ID acak dan kunci sintetis di osc_docs/secrets dalam folder uji, memasang layanan sementara dengan dua alamat loopback yang tidak melayani permintaan, memeriksa antrean sebelum dan sesudah restart, lalu menghapus instalasi uji dan salinan kunci. Port 1 dan 2 di loopback VM harus kosong. Jangan menutup PowerShell selama pengujian. Proses biasanya membutuhkan 1–2 menit.

Penanda HTTPS tidak tersedia dan laporan uninstall tidak dapat dikirim selama uji offline. Peringatan tersebut diharapkan. Cari dua hasil PASS tentang antrean setelah restart dan pembersihan. Bila gagal, simpan pesan kesalahan tanpa kunci dan buang VM uji. Jangan menjalankan uninstall secara manual pada mesin lain.

## Bukti lanjutan

Untuk membuktikan perpindahan layanan Windows secara langsung, gunakan dua listener HTTPS tepercaya di lab terpisah. Skenario rinci ada di A3.7.md. Paket ini tidak menguji dashboard CKU saat gangguan nyata. Berkas nax-agent.exe dan Setup-Agent.ps1 hanya untuk VM kosong pada skenario di atas.
