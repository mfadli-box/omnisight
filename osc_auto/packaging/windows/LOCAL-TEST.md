# Uji Code Signing North Axis A3.6 di Windows

Untuk satu akun uji pada komputer pengembangan Windows. Jangan gunakan pada SVR-022103 atau untuk distribusi. Skrip tidak memasang agen, tidak mengubah Execution Policy, tidak menambahkan sertifikat ke daftar tepercaya dan tidak memerlukan pengiriman kunci privat. Tidak ada timestamp pada mode uji.

1. Ekstrak kit di folder baru yang hanya dapat diubah akun uji. Biarkan ZIP agen di dalamnya tetap utuh. Tinjau Sign-Release.ps1. Gunakan Windows PowerShell 5.1 di folder tersebut. Jika kebijakan melarang skrip yang belum ditandatangani, gunakan prosedur persetujuan TI. Jangan menurunkan kebijakan.
2. Jalankan pratinjau dan pembuatan sertifikat. Ikuti permintaan perlindungan kunci dari Windows. Catat Thumbprint. Sertifikat uji berlaku 90 hari dan memakai kunci privat non-exportable di CurrentUser/My. Berkas NorthAxis-LocalTest.cer hanya berisi sertifikat publik.

~~~powershell
.\Sign-Release.ps1 -NewTestCertificate -WhatIf
.\Sign-Release.ps1 -NewTestCertificate
~~~

3. Jika kebijakan CKU mengizinkan, cocokkan Thumbprint berkas .cer dengan hasil pembuatan di atas. Pada akun Windows uji yang sama buka certmgr.msc. Di Trusted Root Certification Authorities > Certificates pilih All Tasks > Import, lalu pilih hanya NorthAxis-LocalTest.cer yang baru dibuat sendiri. Persetujuan ini membuat akun uji mempercayai tanda tangan dari kunci tersebut. Jangan gunakan Local Machine, Group Policy atau perangkat pengguna lain. Tidak perlu menambahkan Trusted Publishers untuk memeriksa tanda tangan.
4. Gunakan Thumbprint 40 karakter yang dicatat tadi. Skrip hanya memproses ZIP A3.6 yang hash sumbernya cocok. Windows mungkin meminta konfirmasi penggunaan kunci dua kali.

~~~powershell
$thumb = Read-Host 'Thumbprint sertifikat uji'
.\Sign-Release.ps1 -LocalTest -Thumbprint $thumb
Expand-Archive .\NorthAxisAgent-A3.6-LOCAL-TEST-Windows-x64.zip -DestinationPath .\Verifikasi
Get-AuthenticodeSignature -LiteralPath .\Verifikasi\nax-agent.exe, .\Verifikasi\Setup-Agent.ps1 |
    Select-Object Path, Status, @{Name='Thumbprint';Expression={$_.SignerCertificate.Thumbprint}}
~~~

Kedua status harus Valid dan kedua Thumbprint harus sama dengan sertifikat uji. Jangan menjalankan atau mengunggah ZIP hasil uji ke CKU. Biner yang ditandatangani memiliki hash berbeda dari biner resmi sehingga tidak cocok dengan pemeriksaan upgrade instalasi aktif.

5. Setelah pengujian, buka certmgr.msc dengan akun yang sama. Cocokkan Thumbprint lalu hapus hanya sertifikat uji itu dari Trusted Root Certification Authorities. Jika pengujian sudah selesai dan kunci tidak akan digunakan lagi, hapus sertifikat uji dari Personal. Setelah kepercayaan dicabut, hasil verifikasi dapat berubah.

Panduan Microsoft https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_signing?view=powershell-5.1
