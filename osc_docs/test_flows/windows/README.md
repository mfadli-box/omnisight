# Uji manual OmniSight Agent A3 pada Windows x64

Gunakan mesin uji Windows x64 tanpa layanan `OmniSightAgent`. Ekstrak ZIP ke folder lokal yang hanya dapat diubah administrator. Gunakan PowerShell 64-bit versi 5.1 atau lebih baru sebagai Administrator. Ikuti kebijakan eksekusi organisasi. Biner dan skrip uji belum ditandatangani. Paket tidak memerlukan Python atau Go.

## Uji offline

Periksa SHA256 ZIP terhadap nilai yang disampaikan bersama paket sebelum mengekstrak. Dari direktori hasil ekstraksi, cocokkan hash dengan SHA256SUMS.txt dan baca skrip sebelum menjalankannya.

```powershell
Get-FileHash .\osc-agent.exe, .\Test-Agent.ps1
Get-Content .\SHA256SUMS.txt
.\Test-Agent.ps1
```

Skrip memasang layanan otomatis dengan akun LocalService di `Program Files\OmniSight-A2-Test`, memberi akses tulis hanya ke subfolder state bagi akun layanan, lalu memeriksa start, status, pergantian PID saat restart, stop dan uninstall. Kunci acak sementara dan tujuan loopback yang tidak melayani telemetri menguji kondisi offline. Hasil normal berakhir dengan `PASS pembersihan`. Bila skrip terhenti setelah instalasi, jalankan `.\Test-Agent.ps1 -Mode Cleanup` untuk membersihkan instalasi uji.

Pada paket A3, uji offline juga menunggu antrean di folder state, melakukan restart, dan mencocokkan rekaman sebelumnya dengan antrean yang bertambah. Cari pesan `PASS antrean offline bertahan setelah restart`. Uji ini tidak membuktikan penerimaan server. Untuk uji online terisolasi, putuskan kedua listener sementara, tunggu antrean terbentuk dan pulihkan salah satu listener sebelum lima menit. Periksa bahwa sampel lama bertanda `buffered` masuk satu kali per `sample_id` dan tampilan terakhir tetap memakai sampel langsung.

## Pemulihan setelah reboot

```powershell
.\Test-Agent.ps1 -KeepForBoot
```

Setelah hasil PASS, reboot mesin uji secara manual. Skrip tidak memulai reboot. Buka kembali PowerShell Administrator pada direktori ekstraksi, tunggu layanan berjalan, lalu jalankan perintah berikut.

```powershell
.\Test-Agent.ps1 -Mode AfterBoot
```

Skrip membandingkan waktu boot, memeriksa layanan otomatis dan membersihkan instalasi. Jika pemeriksaan gagal, catat status dari `Get-Service OmniSightAgent` dan peristiwa Service Control Manager sebelum menjalankan Cleanup.

## Uji pengiriman HTTPS opsional

Gunakan server dan identitas agen Windows khusus yang diterbitkan melalui API tenant. Jangan pakai identitas atau kunci agen CKU aktif. Siapkan URL listener yang bisa dijangkau Windows dengan sertifikat sesuai hostname dan CA tepercaya oleh komputer. IP internal Docker belum tentu dapat dijangkau. Simpan kunci pada berkas lokal terlindungi tanpa BOM. Ganti seluruh nilai contoh.

```powershell
.\Test-Agent.ps1 -Endpoint 'https://telemetri.example.org:8443/api/v1/telemetry/ingest' -AgentId 'windows-a2-test' -KeyFile 'C:\RahasiaUji\hmac_key'
```

Skrip menunggu penanda pengiriman sukses hingga 60 detik tiap start. Periksa juga perubahan last_seen_at dan sampel pada halaman Telemetri tenant. Tambahkan -KeepForBoot untuk menguji pengiriman setelah reboot. Cleanup menghapus salinan kunci uji, sedangkan berkas asal dan identitas di server tetap ada. Cabut kredensial uji setelah pengujian selesai.

Catat versi Windows, mode, waktu, baris PASS dan pesan kegagalan tanpa menyertakan kunci. Hasil offline tidak membuktikan keberhasilan pengiriman HTTPS.

## A2.1 — perpindahan endpoint

Gunakan dua listener uji yang berbagi database dan master telemetri, masing-masing dengan sertifikat tepercaya. Catat rencana melalui API MS01. Gunakan mesin uji dengan antivirus aktif. Jangan masukkan kunci ke argumen atau arsip. Contoh berikut menggunakan alamat ilustrasi.

```powershell
.\Test-Agent.ps1 -Endpoint 'https://utama.example.org:8443/api/v1/telemetry/ingest' -BackupEndpoint 'https://cadangan.example.org:8443/api/v1/telemetry/ingest' -AgentId 'windows-a2-test' -KeyFile 'C:\RahasiaUji\hmac_key' -KeepForBoot
```

1. Periksa Telemetri tenant. Label awal harus Utama. Aktifkan pembaruan otomatis.
2. Pada lingkungan uji terisolasi, buat listener utama mengembalikan HTTP 503. Pastikan label menjadi Cadangan dan waktu sampel bertambah.
3. Pulihkan listener utama. Pastikan label kembali ke Utama tanpa memulai ulang layanan.
4. Cocokkan riwayat AGENT_ENDPOINT_CHANGED dengan urutan tersebut. PASS pengiriman saja belum membuktikan perpindahan.
5. Jalankan `.\Test-Agent.ps1 -Mode Cleanup` setelah selesai. Reboot tidak diperlukan untuk skenario ini.
