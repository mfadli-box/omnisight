#Requires -Version 5.1
# Jalankan di mesin rilis Windows dengan folder kerja khusus administrator.
[CmdletBinding(SupportsShouldProcess=$true,DefaultParameterSetName='Release')]
param(
    [Parameter(Mandatory,ParameterSetName='Create')][switch]$NewTestCertificate,
    [Parameter(Mandatory,ParameterSetName='Test')][switch]$LocalTest,
    [Parameter(Mandatory,ParameterSetName='Release')]
    [Parameter(ParameterSetName='Test')]
    [string]$Package = (Join-Path $PSScriptRoot 'NorthAxisAgent-A3.6-Setup-Windows-x64.zip'),
    [Parameter(Mandatory,ParameterSetName='Release')]
    [Parameter(Mandatory,ParameterSetName='Test')]
    [ValidatePattern('^[A-Fa-f0-9]{40}$')][string]$Thumbprint,
    [Parameter(Mandatory,ParameterSetName='Release')][uri]$TimestampServer
)
$ErrorActionPreference = 'Stop'
$testName = 'North Axis CKU - LOCAL TEST ONLY'
if ($PSCmdlet.ParameterSetName -eq 'Create') {
    if (!$NewTestCertificate) { throw 'Mode pembuatan sertifikat tidak aktif.' }
    $public = Join-Path $PSScriptRoot 'NorthAxis-LocalTest.cer'
    if (Test-Path -LiteralPath $public) { throw 'Sertifikat publik sudah ada. Periksa thumbprint sebelum melanjutkan.' }
    if (!$PSCmdlet.ShouldProcess('Cert:\CurrentUser\My','Buat sertifikat Code Signing uji lokal selama 90 hari')) { return }
    $options = @{
        Type = 'CodeSigningCert'
        Subject = "CN=$testName"
        FriendlyName = $testName
        CertStoreLocation = 'Cert:\CurrentUser\My'
        KeyAlgorithm = 'RSA'
        KeyLength = 3072
        HashAlgorithm = 'SHA256'
        KeyExportPolicy = 'NonExportable'
        KeyProtection = 'ProtectHigh'
        NotAfter = (Get-Date).AddDays(90)
    }
    $created = New-SelfSignedCertificate @options
    $created | Select-Object Subject, Thumbprint, NotAfter, HasPrivateKey
    $null = Export-Certificate -Cert $created -FilePath $public -Type CERT -NoClobber
    Write-Host 'PASS sertifikat publik NorthAxis-LocalTest.cer. Kepercayaan Windows tidak diubah.'
    return
}
$testing = $PSCmdlet.ParameterSetName -eq 'Test'
if ($testing -and !$LocalTest) { throw 'Mode uji lokal tidak aktif.' }
$pin = '426ec607a6261750a681a0cb7fb568d523c13e9e00915f81db4f3c1b11b908ce'
$packagePath = (Get-Item -LiteralPath $Package).FullName
if ((Get-FileHash -LiteralPath $packagePath -Algorithm SHA256).Hash -ne $pin) {
    throw 'ZIP sumber berbeda dari paket Windows A3.6 yang diperiksa.'
}
if (!$testing -and (!$TimestampServer.IsAbsoluteUri -or $TimestampServer.Scheme -ne 'https' -or
    $TimestampServer.UserInfo -or $TimestampServer.Query -or $TimestampServer.Fragment)) {
    throw 'Gunakan URL HTTPS server timestamp yang disetujui.'
}
$label = if ($testing) { 'LOCAL-TEST' } else { 'Signed' }
$dest = Join-Path ([IO.Path]::GetDirectoryName($packagePath)) "NorthAxisAgent-A3.6-$label-Windows-x64.zip"
if (Test-Path -LiteralPath $dest) { throw 'Paket tujuan sudah ada.' }
if (!$PSCmdlet.ShouldProcess($dest,'Tandatangani biner dan installer A3.6')) { return }
$cert = Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert |
    Where-Object { $_.Thumbprint -eq $Thumbprint -and $_.HasPrivateKey }
if (!$cert -or !$cert.Verify()) { throw 'Sertifikat Code Signing tidak tersedia atau tidak dipercaya.' }

if ($testing) {
    if ($cert.Subject -ne "CN=$testName" -or $cert.Issuer -ne $cert.Subject -or
        !(Test-Path -LiteralPath "Cert:\CurrentUser\Root\$Thumbprint")) {
        throw 'Gunakan hanya sertifikat uji lokal yang dipercaya pengguna saat ini.'
    }
} elseif ($cert.Issuer -eq $cert.Subject) {
    throw 'Sertifikat self-signed tidak diizinkan untuk rilis.'
}

function Sign-Checked([string]$Path) {
    $params = @{ LiteralPath = $Path; Certificate = $cert; HashAlgorithm = 'SHA256' }
    if (!$testing) { $params.TimestampServer = $TimestampServer.AbsoluteUri }
    $null = Set-AuthenticodeSignature @params
    $sig = Get-AuthenticodeSignature -LiteralPath $Path
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Thumbprint -ne $Thumbprint -or (!$testing -and !$sig.TimeStamperCertificate)) {
        throw 'Tanda tangan atau timestamp tidak valid.'
    }
}

Add-Type -AssemblyName System.IO.Compression.FileSystem
$work = Join-Path ([IO.Path]::GetDirectoryName($dest)) ([guid]::NewGuid().ToString())
$stage = "$work.zip"
$null = New-Item -ItemType Directory -Path $work
try {
    $sourceCopy = Join-Path $work 'source.zip'
    [IO.File]::Copy($packagePath,$sourceCopy)
    if ((Get-FileHash -LiteralPath $sourceCopy -Algorithm SHA256).Hash -ne $pin) { throw 'ZIP sumber berubah.' }
    [IO.Compression.ZipFile]::ExtractToDirectory($sourceCopy,$work)
    [IO.File]::Delete($sourceCopy)
    $exe = Join-Path $work 'nax-agent.exe'
    $setup = Join-Path $work 'Setup-Agent.ps1'
    $readme = Join-Path $work 'README.md'
    $before = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
    $script = [IO.File]::ReadAllText($setup)
    if (!$script.Contains("'$before'")) { throw 'Referensi hash biner tidak sesuai.' }
    Sign-Checked $exe
    $after = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
    [IO.File]::WriteAllText($setup,$script.Replace("'$before'","'$after'"),[Text.Encoding]::UTF8)
    Sign-Checked $setup
    $text = [IO.File]::ReadAllText($readme).Replace('Skrip dan biner belum ditandatangani.','Skrip dan biner ditandatangani. Verifikasi penerbit sebelum pemasangan.')
    if ($testing) {
        $text = "# HANYA UJI LOKAL - A3.6

Tanda tangan self-signed tanpa timestamp. Jangan pasang di produksi atau distribusikan. Periksa kedua tanda tangan dengan Get-AuthenticodeSignature pada mesin uji."
    }
    [IO.File]::WriteAllText($readme,$text)
    $hashes = foreach ($file in @($exe,$setup,$readme)) {
        (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash + '  ' + [IO.Path]::GetFileName($file)
    }
    [IO.File]::WriteAllLines((Join-Path $work 'SHA256SUMS.txt'),[string[]]$hashes,[Text.Encoding]::ASCII)
    [IO.Compression.ZipFile]::CreateFromDirectory($work,$stage)
    [IO.File]::Move($stage,$dest)
    Get-FileHash -LiteralPath $dest -Algorithm SHA256
} finally {
    [IO.File]::Delete($stage)
    [IO.Directory]::Delete($work,$true)
}
