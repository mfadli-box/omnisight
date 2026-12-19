$ErrorActionPreference = 'Stop'
$thumb = '0' * 40
& /sign.ps1 -Package /input.zip -Thumbprint $thumb -TimestampServer 'https://time.example.org' -WhatIf
try {
    & /sign.ps1 -Package /sign.ps1 -Thumbprint $thumb -TimestampServer 'https://time.example.org' -WhatIf
    throw 'Paket salah diterima'
} catch { if ($_.Exception.Message -notlike 'ZIP sumber berbeda*') { throw } }
try {
    & /sign.ps1 -Package /input.zip -Thumbprint $thumb -TimestampServer 'http://time.example.org' -WhatIf
    throw 'HTTP diterima'
} catch { if ($_.Exception.Message -notlike 'Gunakan URL HTTPS*') { throw } }
Write-Host 'PASS pratinjau, penolakan sumber salah dan timestamp HTTP'
& /sign.ps1 -NewTestCertificate -WhatIf
& /sign.ps1 -Package /input.zip -Thumbprint $thumb -LocalTest -WhatIf
try {
    & /sign.ps1 -Package /input.zip -Thumbprint $thumb -LocalTest -TimestampServer 'https://time.example.org' -WhatIf
    throw 'Mode uji bercampur dengan rilis'
} catch [System.Management.Automation.ParameterBindingException] {}
if (Test-Path /NorthAxis-LocalTest.cer) { throw 'WhatIf menulis sertifikat' }
Write-Host 'PASS pemisahan mode uji dan rilis'

# Semua fungsi tiruan di bawah hanya untuk kontainer Linux tanpa penyimpanan sertifikat Windows.
if (!$IsLinux -or !(Test-Path '/.dockerenv')) { throw 'Perlu kontainer Linux.' }
$work = New-Item -ItemType Directory -Path "/tmp/$([guid]::NewGuid())"
Copy-Item /sign.ps1 "$work/Sign-Release.ps1"
Copy-Item /input.zip "$work/NorthAxisAgent-A3.6-Setup-Windows-x64.zip"
$fakeCert = [PSCustomObject]@{
    Subject='CN=North Axis CKU - LOCAL TEST ONLY'
    Issuer='CN=North Axis CKU - LOCAL TEST ONLY'
    Thumbprint=$thumb
    HasPrivateKey=$true
}
$fakeCert | Add-Member -MemberType ScriptMethod -Name Verify -Value { return $true }
function New-SelfSignedCertificate {
    param($Type,$Subject,$FriendlyName,$CertStoreLocation,$KeyAlgorithm,$KeyLength,$HashAlgorithm,$KeyExportPolicy,$KeyProtection,$NotAfter)
    if ($Type -ne 'CodeSigningCert' -or $KeyExportPolicy -ne 'NonExportable' -or $KeyProtection -ne 'ProtectHigh' -or
        $CertStoreLocation -ne 'Cert:\CurrentUser\My' -or $Subject -ne $fakeCert.Subject) { throw 'Konfigurasi uji tidak sesuai.' }
    return $fakeCert
}
function Export-Certificate($Cert,$FilePath,$Type,[switch]$NoClobber) {
    if ($Type -ne 'CERT' -or !$NoClobber) { throw 'Ekspor salah' }
    [IO.File]::WriteAllText($FilePath,'PUBLIC TEST')
}
function Get-ChildItem($Path,[switch]$CodeSigningCert) {
    if ($Path -ne 'Cert:\CurrentUser\My' -or !$CodeSigningCert) {throw 'Store salah'}
    return $fakeCert
}
function Test-Path($LiteralPath) {
    if ($LiteralPath -eq "Cert:\CurrentUser\Root\$thumb") { return $true }
    return [IO.File]::Exists($LiteralPath)
}
function Set-AuthenticodeSignature($LiteralPath,$Certificate,$HashAlgorithm,$TimestampServer) {
    if ($TimestampServer -or $HashAlgorithm -ne 'SHA256') { throw 'Parameter uji salah' }
    [IO.File]::AppendAllText($LiteralPath,'MOCK')
}
function Get-AuthenticodeSignature($LiteralPath) {
    return [PSCustomObject]@{ Status='Valid'; SignerCertificate=$fakeCert }
}
& "$work/Sign-Release.ps1" -NewTestCertificate | Out-Null
& "$work/Sign-Release.ps1" -LocalTest -Thumbprint $thumb | Out-Null
$out = "$work/NorthAxisAgent-A3.6-LOCAL-TEST-Windows-x64.zip"
[IO.Compression.ZipFile]::ExtractToDirectory($out,"$work/result")
$hash = (Get-FileHash "$work/result/nax-agent.exe").Hash.ToLowerInvariant()
if (!([IO.File]::ReadAllText("$work/result/Setup-Agent.ps1").Contains($hash))) { throw 'Hash tidak diperbarui' }
if ([IO.Directory]::GetFiles("$work/result").Length -ne 4) { throw 'Isi ZIP tidak sesuai' }
try {
    & "$work/Sign-Release.ps1" -Package /input.zip -Thumbprint $thumb -TimestampServer 'https://time.example.org'
    throw 'Rilis menerima self-signed'
} catch { if ($_.Exception.Message -notlike 'Sertifikat self-signed*') { throw } }
Write-Host 'PASS simulasi pembuatan sertifikat, ZIP lokal, hash biner dan penolakan rilis self-signed'
