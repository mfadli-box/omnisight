# Uji manual North Axis Agent A3.1 pada Windows x64

Gunakan mesin uji Windows x64 tanpa layanan `NorthAxisAgent` atau `OmniSightAgent`. Ekstrak ZIP ke folder lokal yang hanya dapat diubah administrator. Gunakan PowerShell 64-bit versi 5.1 atau lebih baru sebagai Administrator. Ikuti kebijakan eksekusi organisasi. Biner dan skrip uji belum ditandatangani. Paket tidak memerlukan Python atau Go.

Ekstrak paket `NorthAxisAgent-A3.1-Windows-x64.zip` ke folder baru. Layanan dan nama tampilan memakai `NorthAxisAgent`. Paket ini tidak mengubah instalasi lama. Bila uji lama masih terpasang, selesaikan dengan skrip dari paket lama. Jika sudah muncul `PASS pembersihan`, langsung gunakan folder baru. Pertahankan AVG aktif.

## Uji offline

Periksa SHA256 ZIP terhadap nilai yang disampaikan bersama paket sebelum mengekstrak. Dari direktori hasil ekstraksi, cocokkan hash dengan SHA256SUMS.txt dan baca skrip sebelum menjalankannya.

```powershell
Get-FileHash .\nax-agent.exe, .\Test-Agent.ps1
Get-Content .\SHA256SUMS.txt
.\Test-Agent.ps1
```

Skrip memasang layanan otomatis dengan akun LocalService di `Program Files\NorthAxis-A3-Test`, memberi akses tulis hanya ke subfolder state bagi akun layanan, lalu memeriksa start, status, pergantian PID saat restart, stop dan uninstall. Kunci acak sementara dan tujuan loopback yang tidak melayani telemetri menguji kondisi offline. Hasil normal berakhir dengan `PASS pembersihan`. Bila skrip terhenti setelah instalasi, jalankan `.\Test-Agent.ps1 -Mode Cleanup` untuk membersihkan instalasi uji.

Pada paket A3.1, uji offline juga menunggu antrean di folder state, melakukan restart, dan mencocokkan rekaman sebelumnya dengan antrean yang bertambah. Cari pesan `PASS antrean offline bertahan setelah restart`. Uji ini tidak membuktikan penerimaan server. Untuk uji online terisolasi, putuskan kedua listener sementara, tunggu antrean terbentuk dan pulihkan salah satu listener sebelum lima menit. Periksa bahwa sampel lama bertanda `buffered` masuk satu kali per `sample_id` dan tampilan terakhir tetap memakai sampel langsung.

## Pemulihan setelah reboot

```powershell
.\Test-Agent.ps1 -KeepForBoot
```

Setelah hasil PASS, reboot mesin uji secara manual. Skrip tidak memulai reboot. Buka kembali PowerShell Administrator pada direktori ekstraksi, tunggu layanan berjalan, lalu jalankan perintah berikut.

```powershell
.\Test-Agent.ps1 -Mode AfterBoot
```

Skrip membandingkan waktu boot, memeriksa layanan otomatis dan membersihkan instalasi. Jika pemeriksaan gagal, catat status dari `Get-Service NorthAxisAgent` dan peristiwa Service Control Manager sebelum menjalankan Cleanup.

## Uji pengiriman HTTPS opsional

Saat offline, skrip membuat kunci sementara di direktori instalasi dan menghapusnya saat pembersihan. Saat online, skrip menyalin berkas dari `-KeyFile`. Kunci acak buatan lokal tidak cocok dengan kredensial yang diturunkan server.

Melalui halaman Telemetri Sistem, gunakan **Daftarkan Agen** untuk server baru. Pilih server dan isi ID agen, lalu klik **Daftarkan Dan Unduh Kunci**. Untuk agen aktif yang sudah terdaftar dan memerlukan kunci pengganti, pilih agen dan gunakan **Rotasi Kunci** hanya setelah siap mengganti kunci lama. Tindakan ini langsung menonaktifkan kunci lama. Simpan unduhan di folder terlindungi. Gunakan nama berkas unduhan terbaru pada `-KeyFile`. Jangan menaruhnya di ZIP.

Jika memakai API secara langsung, ikuti langkah berikut.

1. Pilih `server_id` mesin Windows uji di perusahaan yang sesuai. Ikuti [registrasi MS01](../../../osc_rest/README.md#identitas-agen-telemetri) melalui `POST /api/v1/telemetry/agents` dengan `agent_id` dan `server_id`. Simpan hanya nilai `hmac_key` dari respons secara langsung ke berkas terlindungi tanpa tanda kutip atau BOM. Hindari clipboard, log dan chat.
2. Pastikan URL mengarah ke listener ingest. Nginx CKU meneruskan POST pada jalur persis `/api/v1/telemetry/ingest` ke listener TLS. Domain dan IP CKU saat ini berbagi listener yang sama. Uji listener utama saja dahulu.
3. Jika muncul `telemetry success marker unavailable`, periksa registrasi, kecocokan kunci, rute HTTPS dan kepercayaan sertifikat. Status layanan 4 hanya menunjukkan layanan berjalan. Setelah `PASS pembersihan`, ulangi mode Test setelah konfigurasi diperbaiki.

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
