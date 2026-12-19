#Requires -Version 5.1
#Requires -RunAsAdministrator
# Hanya untuk VM Windows x64 kosong dan sekali pakai.
[CmdletBinding(SupportsShouldProcess=$true,ConfirmImpact='High')]
param([switch]$DisposableVM)
$ErrorActionPreference = 'Stop'
if (!$DisposableVM -or ![Environment]::Is64BitProcess) { throw 'Gunakan VM uji x64 kosong dengan -DisposableVM.' }
$root = Join-Path $env:ProgramFiles 'NorthAxisAgent'
$reg = 'HKLM:\SYSTEM\CurrentControlSet\Services\NorthAxisAgent'
$exe = Join-Path $root 'nax-agent.exe'
$queue = Join-Path (Join-Path $root 'state') 'telemetry-v1.queue'
$setup = Join-Path $PSScriptRoot 'Setup-Agent.ps1'
$pin = '7e8778bfc259107fdce746dfcaaf9c1f73da64d317c56c2b44decd41f7f1a4c3'
$id = 'qa-' + [guid]::NewGuid().ToString('N')
$url = 'https://127.0.0.1:1/api/v1/telemetry/ingest'
$backup = 'https://127.0.0.1:2/api/v1/telemetry/ingest'
function Get-LabService {
    Get-CimInstance -ClassName Win32_Service -Filter "Name='NorthAxisAgent'"
}
function Assert-LabFiles {
    if ((Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash -ne 'c7a3d9bfdd25599eaf8bdc5e42358fb71da919103cf53edb7221951c42c33802' -or
        (Get-FileHash -LiteralPath (Join-Path $PSScriptRoot 'nax-agent.exe') -Algorithm SHA256).Hash -ne $pin) {
        throw 'Gunakan paket resmi A3.6 tanpa modifikasi.'
    }
}
function Assert-LabService {
    $svc = Get-LabService
    $settings = Get-ItemPropertyValue -LiteralPath $reg -Name Environment
    if (!$svc -or $svc.PathName.Trim('"') -ine $exe -or $svc.StartName -ne 'NT AUTHORITY\LocalService' -or
        $settings -cnotcontains "AGENT_ID=$id" -or $settings -cnotcontains "BACKEND_TELEMETRY_URL=$url" -or
        $settings -cnotcontains "BACKEND_TELEMETRY_BACKUP_URL=$backup" -or
        (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $pin) {
        throw 'Identitas layanan berbeda. Tidak ada tindakan lanjutan pada layanan.'
    }
    return $svc
}
function Wait-LabQueue([int]$Minimum) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt 45) {
        if (Test-Path -LiteralPath $queue) {
            $text = [IO.File]::ReadAllText($queue)
            $items = (ConvertFrom-Json -InputObject ('{"items":' + $text + '}')).items
            if ($items -isnot [array] -or $text.Contains($id)) { throw 'Format antrean tidak sesuai.' }
            if ($items.Count -ge $Minimum) { return $items }
        }
        Start-Sleep -Seconds 1
    }
    throw 'Antrean belum bertambah.'
}
if ($env:COMPUTERNAME -eq 'SVR-022103' -or (Get-LabService) -or (Test-Path -LiteralPath $root) -or
    (Test-Path -LiteralPath $reg) -or (Get-CimInstance -ClassName Win32_Service -Filter "Name='OmniSightAgent'")) {
    throw 'Instalasi aktif atau mesin produksi terdeteksi. Gunakan VM kosong.'
}
Assert-LabFiles
if (!$PSCmdlet.ShouldProcess($env:COMPUTERNAME,'Pasang agen uji offline, restart, lalu hapus hanya instalasi uji ini')) { return }
$secrets = Join-Path (Join-Path $PSScriptRoot 'osc_docs') 'secrets'
$key = Join-Path $secrets "$id.key"
$owned = $false
try {
    $null = [IO.Directory]::CreateDirectory($secrets)
    $bytes = New-Object byte[] 32
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    [IO.File]::WriteAllText($key, [BitConverter]::ToString($bytes).Replace('-','').ToLowerInvariant())
    Write-Host 'Uji offline. Tunggu sekitar 60 detik. Penanda HTTPS memang tidak tersedia.'
    try {
        & $setup -AgentId $id -Endpoint $url -BackupEndpoint $backup -KeyFile $key -Confirm:$false
        throw 'Pengiriman tidak seharusnya berhasil pada VM offline.'
    } catch {
        if ($_.Exception.Message -ne 'Gagal healthcheck (1)') { throw }
    }
    $svc = Assert-LabService
    $owned = $true
    if ($svc.StartMode -ne 'Auto' -or $svc.State -ne 'Running') { throw 'Layanan tidak aktif otomatis.' }
    $old = @(Wait-LabQueue 1)
    $null = Assert-LabService
    & $exe --restart
    if ($LASTEXITCODE -ne 0) { throw 'Restart gagal.' }
    $new = @(Wait-LabQueue ($old.Count+1))
    $current = Assert-LabService
    if ($current.State -ne 'Running' -or $current.ProcessId -eq $svc.ProcessId -or
        (Test-Path -LiteralPath (Join-Path (Join-Path $root 'state') 'health'))) { throw 'Restart offline tidak terkonfirmasi.' }
    for ($i=0; $i -lt $old.Count; $i++) {
        if ($old[$i] -cne $new[$i]) { throw 'Rekaman lama hilang atau berubah.' }
    }
    Write-Host "PASS layanan offline dan antrean setelah restart ($($old.Count) ke $($new.Count))."
} finally {
    [IO.File]::Delete($key)
    if ($owned) {
        Assert-LabFiles
        $null = Assert-LabService
        & $setup -Mode Uninstall -Confirm:$false
        if ((Get-LabService) -or (Test-Path -LiteralPath $root) -or (Test-Path -LiteralPath $reg)) {
            throw 'Pembersihan layanan belum lengkap.'
        }
        Write-Host 'PASS layanan, biner, antrean dan kunci uji telah dibersihkan.'
    }
}
