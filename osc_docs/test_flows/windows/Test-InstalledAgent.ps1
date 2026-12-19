#Requires -Version 5.1
# Pemeriksaan baca-saja untuk paket resmi Windows A3.6 tanpa perubahan layanan.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[a-zA-Z0-9_-]{1,128}$')][string]$AgentId,
    [string]$PreviousCheckUtc
)
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:ProgramFiles 'NorthAxisAgent'
$exe = Join-Path $root 'nax-agent.exe'
$marker = Join-Path (Join-Path $root 'state') 'health'
$svc = Get-CimInstance -ClassName Win32_Service -Filter "Name='NorthAxisAgent'"
if (!$svc -or $svc.State -ne 'Running' -or $svc.StartMode -ne 'Auto' -or
    $svc.StartName -ne 'NT AUTHORITY\LocalService' -or $svc.PathName.Trim('"') -ine $exe) {
    throw 'Periksa layanan, mode startup, akun dan path NorthAxisAgent.'
}
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne '7e8778bfc259107fdce746dfcaaf9c1f73da64d317c56c2b44decd41f7f1a4c3') {
    throw 'Biner tidak cocok dengan paket resmi A3.6.'
}
$settings = Get-ItemPropertyValue -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Services\NorthAxisAgent' -Name Environment
if ($settings -cnotcontains "AGENT_ID=$AgentId" -or $settings -notcontains "AGENT_HEALTH_FILE=$marker") {
    throw 'Periksa ID agen atau lokasi penanda.'
}
$boot = (Get-CimInstance -ClassName Win32_OperatingSystem).LastBootUpTime.ToUniversalTime()
$started = (Get-Process -Id $svc.ProcessId).StartTime.ToUniversalTime()
$sent = (Get-Item -LiteralPath $marker).LastWriteTimeUtc
$now = [DateTime]::UtcNow
if ($started -lt $boot -or $sent -lt $started -or $sent -gt $now -or ($now-$sent).TotalSeconds -gt 150) {
    throw 'Belum ada pengiriman baru yang valid sejak layanan berjalan. Coba lagi setelah siklus berikutnya.'
}
if ($PSBoundParameters.ContainsKey('PreviousCheckUtc')) {
    $prior = [DateTimeOffset]::ParseExact($PreviousCheckUtc, "yyyy-MM-dd'T'HH:mm:ss'Z'",
        [Globalization.CultureInfo]::InvariantCulture, [Globalization.DateTimeStyles]::AssumeUniversal)
    if ($boot -le $prior.UtcDateTime) { throw 'Belum ada boot baru setelah pemeriksaan awal.' }
    Write-Host 'PASS boot baru, mode otomatis, layanan aktif dan penanda pengiriman setelah startup.'
} else {
    Write-Host 'PASS pemeriksaan awal A3.6. Catat CheckUtc untuk pemeriksaan setelah reboot terjadwal.'
}
[PSCustomObject]@{
    AgentId = $AgentId
    BootUtc = $boot.ToString('u')
    ServiceStartUtc = $started.ToString('u')
    DeliveryUtc = $sent.ToString('u')
    CheckUtc = $now.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'")
} | Format-List
