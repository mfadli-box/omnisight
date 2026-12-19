#Requires -Version 5.1
#Requires -RunAsAdministrator
[CmdletBinding(DefaultParameterSetName='Manage', SupportsShouldProcess=$true)]
param(
    [Parameter(Mandatory,ParameterSetName='Install')]
    [ValidatePattern('^[a-zA-Z0-9_-]{1,128}$')][string]$AgentId,
    [Parameter(Mandatory,ParameterSetName='Configure')][switch]$SetEndpoints,
    [Parameter(Mandatory,ParameterSetName='Configure')]
    [Parameter(Mandatory,ParameterSetName='Install')][string]$Endpoint,
    [Parameter(ParameterSetName='Configure')]
    [Parameter(ParameterSetName='Install')][string]$BackupEndpoint,
    [Parameter(Mandatory,ParameterSetName='Install')][string]$KeyFile,
    [Parameter(ParameterSetName='Manage')][ValidateSet('Status','Upgrade','Uninstall','Diagnose')][string]$Mode='Status'
)
$ErrorActionPreference = 'Stop'
if (![Environment]::Is64BitProcess) { throw 'Gunakan PowerShell 64-bit.' }
$name = 'NorthAxisAgent'
$root = Join-Path $env:ProgramFiles $name
$exe = Join-Path $root 'nax-agent.exe'
$key = Join-Path $root 'hmac_key'
$state = Join-Path $root 'state'
$health = Join-Path $state 'health'
$reg = "HKLM:\SYSTEM\CurrentControlSet\Services\$name"
$expected = '7e8778bfc259107fdce746dfcaaf9c1f73da64d317c56c2b44decd41f7f1a4c3'
$previous = 'ded5202048ca3d732cd116f9c5ae457c29f75d760f4eaf93c93ce664a990a8e0'

function Get-AgentService {
    Get-CimInstance -ClassName Win32_Service -Filter "Name='$name'"
}
function Assert-LocalPath([string]$Path) {
    if ((Get-Item -LiteralPath $Path -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw "Tautan tidak diizinkan pada $Path"
    }
}
function Assert-Binary([string]$Path, [string]$Hash=$expected) {
    Assert-LocalPath $Path
    if ((Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash -ne $Hash) {
        throw 'Checksum biner tidak cocok.'
    }
}
function Invoke-Agent([string]$Action) {
    & $exe $Action
    if ($LASTEXITCODE -ne 0) { throw "Gagal $Action ($LASTEXITCODE)" }
}
function Assert-Service([string]$Hash=$expected) {
    $svc = Get-AgentService
    if (!$svc -or $svc.PathName.Trim('"') -ine $exe -or $svc.StartName -ine 'NT AUTHORITY\LocalService') {
        throw 'Layanan tidak ditemukan atau bukan milik instalasi ini.'
    }
    Assert-LocalPath $root
    Assert-Binary $exe $Hash
    Assert-LocalPath $state
    return $svc
}
function Remove-AgentFiles {
    Assert-LocalPath $root
    if (Test-Path -LiteralPath $state) {
        Assert-LocalPath $state
        foreach ($item in (Get-ChildItem -LiteralPath $state -File -Force)) {
            if ($item.Name -cmatch '\A(health|telemetry-v1\.queue(\.[0-9]{10})?(\.tmp)?)\z') {
                Assert-LocalPath $item.FullName
                [IO.File]::Delete($item.FullName)
            }
        }
    }
    foreach ($path in @($key,$exe)) {
        if (Test-Path -LiteralPath $path -PathType Leaf) { [IO.File]::Delete($path) }
    }
    foreach ($path in @($state,$root)) {
        if (Test-Path -LiteralPath $path) { [IO.Directory]::Delete($path) }
    }
}
function Send-UninstallReport([string[]]$Settings) {
    $prior = @{}
    try {
        foreach ($name in @('AGENT_ID','AGENT_DEPLOYMENT','BACKEND_TELEMETRY_URL','BACKEND_TELEMETRY_BACKUP_URL','AGENT_HMAC_KEY_FILE')) {
            $prior[$name] = [Environment]::GetEnvironmentVariable($name)
            $value = $null
            foreach ($setting in $Settings) {
                if ($setting.StartsWith("$name=")) { $value = $setting.Substring($name.Length + 1) }
            }
            if ($name -eq 'AGENT_HMAC_KEY_FILE') { $value = $key }
            [Environment]::SetEnvironmentVariable($name,$value)
        }
        if (!$env:AGENT_ID -or !$env:AGENT_DEPLOYMENT -or !$env:BACKEND_TELEMETRY_URL) { throw 'Data instalasi kurang.' }
        Invoke-Agent '--report-uninstall'
        Write-Host 'PASS server menerima laporan uninstall.'
    } catch {
        Write-Warning 'Uninstall lokal dilanjutkan. Penerimaan laporan oleh server belum terkonfirmasi.'
    } finally {
        foreach ($name in $prior.Keys) { [Environment]::SetEnvironmentVariable($name,$prior[$name]) }
    }
}
function Remove-AgentService {
    $null = Assert-Service
    Invoke-Agent '--stop'
    Invoke-Agent '--uninstall'
    for ($i=0; $i -lt 15 -and (Get-AgentService); $i++) { Start-Sleep -Seconds 1 }
    if (Get-AgentService) { throw 'SCM belum menghapus layanan. Berkas dipertahankan.' }
}
function Confirm-Delivery {
    $svc = Assert-Service
    Invoke-Agent '--version'
    Invoke-Agent '--status'
    if ($svc.State -ne 'Running' -or $svc.StartMode -ne 'Auto') {
        throw 'Periksa status layanan dan mode startup.'
    }
    $prior = $env:AGENT_HEALTH_FILE
    try {
        $env:AGENT_HEALTH_FILE = $health
        Invoke-Agent 'healthcheck'
        $stamp = (Get-Item -LiteralPath $health).LastWriteTimeUtc
        Write-Host ("Pengiriman terakhir (UTC) {0:u}" -f $stamp)
        Write-Host 'PASS layanan otomatis berjalan dan penanda pengiriman HTTPS valid.'
    } finally { $env:AGENT_HEALTH_FILE = $prior }
}

function Test-AgentDelivery {
    $svc = Assert-Service
    Write-Host "Layanan $($svc.State) - Startup $($svc.StartMode)"
    $failed = $false
    try { Confirm-Delivery } catch { Write-Warning 'Periksa layanan dan penanda pengiriman.'; $failed = $true }
    $clock = Join-Path $env:SystemRoot 'System32\w32tm.exe'
    if (Test-Path -LiteralPath $clock) {
        & $clock /query /source
        if ($LASTEXITCODE -ne 0) { Write-Warning 'Sumber waktu Windows tidak tersedia.' }
        & $clock /query /status
        if ($LASTEXITCODE -ne 0) { Write-Warning 'Status waktu Windows tidak tersedia.' }
    } else { Write-Warning 'w32tm tidak tersedia.' }
    $settings = Get-ItemPropertyValue -LiteralPath $reg -Name Environment
    $prior = @{}
    try {
        foreach ($name in @('BACKEND_TELEMETRY_URL','BACKEND_TELEMETRY_BACKUP_URL')) {
            $prior[$name] = [Environment]::GetEnvironmentVariable($name)
            $value = $null
            foreach ($entry in $settings) {
                if ($entry.StartsWith("$name=")) { $value = $entry.Substring($name.Length + 1) }
            }
            [Environment]::SetEnvironmentVariable($name,$value)
        }
        Invoke-Agent '--diagnose'
    } finally {
        foreach ($name in $prior.Keys) { [Environment]::SetEnvironmentVariable($name,$prior[$name]) }
    }
    if ($failed) { throw 'Kesehatan pengiriman belum terkonfirmasi.' }
}

if ($PSCmdlet.ParameterSetName -eq 'Manage') {
    if ($Mode -eq 'Diagnose') { Test-AgentDelivery; return }
    if ($Mode -eq 'Upgrade') {
        $src = Join-Path $PSScriptRoot 'nax-agent.exe'
        Assert-Binary $src
        $svc = Assert-Service $previous
        if ($svc.State -ne 'Running' -or $svc.StartMode -ne 'Auto') {
            throw 'Upgrade memerlukan layanan A3.5 yang sedang berjalan otomatis.'
        }
        $stage = Join-Path $root 'nax-agent.new'
        $backup = Join-Path $root 'nax-agent.previous'
        if ((Test-Path -LiteralPath $stage) -or (Test-Path -LiteralPath $backup)) {
            throw 'Periksa sisa pembaruan sebelumnya.'
        }
        if (!$PSCmdlet.ShouldProcess($root,'Perbarui A3.5 ke A3.6 dan mulai ulang layanan')) { return }
        $original = Get-ItemPropertyValue -LiteralPath $reg -Name Environment
        $settings = @($original | Where-Object { $_ -notlike 'AGENT_DEPLOYMENT=*' })
        $settings += "AGENT_DEPLOYMENT=upgrade:$([guid]::NewGuid()):A3.5"
        [IO.File]::Copy($src,$stage)
        try {
            Assert-Binary $stage
            Invoke-Agent '--stop'
            try {
                [IO.File]::Delete($health)
                [IO.File]::Replace($stage,$exe,$backup)
                Assert-Binary $exe
                Set-ItemProperty -Confirm:$false -LiteralPath $reg -Name Environment -Value ([string[]]$settings)
                Invoke-Agent '--start'
                $null = Assert-Service
            } catch {
                if (Test-Path -LiteralPath $backup) {
                    Assert-Binary $backup $previous
                    if ((Get-AgentService).State -ne 'Stopped') { Invoke-Agent '--stop' }
                    [IO.File]::Replace($backup,$exe,$stage)
                }
                Assert-Binary $exe $previous
                Set-ItemProperty -Confirm:$false -LiteralPath $reg -Name Environment -Value ([string[]]$original)
                Invoke-Agent '--start'
                throw
            }
            [IO.File]::Delete($backup)
        } finally { [IO.File]::Delete($stage) }
        Write-Host 'PASS upgrade A3.6. Identitas, kunci dan konfigurasi dipertahankan.'
        $until = (Get-Date).AddSeconds(60)
        while (!(Test-Path -LiteralPath $health) -and (Get-Date) -lt $until) { Start-Sleep -Seconds 1 }
        Confirm-Delivery
        return
    }
    if ($Mode -eq 'Status') { Confirm-Delivery; return }
    if ($PSCmdlet.ShouldProcess($root,'Hapus layanan, kunci lokal dan antrean')) {
        $null = Assert-Service
        $settings = Get-ItemPropertyValue -LiteralPath $reg -Name Environment
        Remove-AgentService
        Send-UninstallReport $settings
        Remove-AgentFiles
        Write-Host 'PASS uninstall. Kredensial server dan berkas kunci asal tetap ada.'
    }
    return
}
foreach ($url in @($Endpoint,$BackupEndpoint)) {
    if (!$url) { continue }
    if (![Uri]::IsWellFormedUriString($url,[UriKind]::Absolute) -or ([uri]$url).Scheme -ne 'https' -or
        ([uri]$url).UserInfo -or ([uri]$url).Query -or ([uri]$url).Fragment -or
        ([uri]$url).AbsolutePath -cne '/api/v1/telemetry/ingest') { throw 'URL ingest HTTPS tidak valid.' }
}
if ($BackupEndpoint -and ([uri]$Endpoint).Authority -eq ([uri]$BackupEndpoint).Authority) {
    throw 'Gunakan dua origin berbeda.'
}
if ($SetEndpoints) {
    $svc = Assert-Service
    if ($svc.State -ne 'Running') { throw 'Layanan harus berjalan.' }
    $original = Get-ItemPropertyValue -LiteralPath $reg -Name Environment
    $settings = @($original | Where-Object { $_ -notmatch '^BACKEND_TELEMETRY(_BACKUP)?_URL=' })
    $settings += "BACKEND_TELEMETRY_URL=$Endpoint"
    if ($BackupEndpoint) { $settings += "BACKEND_TELEMETRY_BACKUP_URL=$BackupEndpoint" }
    if (!$PSCmdlet.ShouldProcess($name,"Terapkan utama $Endpoint dan cadangan [$BackupEndpoint]")) { return }
    Invoke-Agent '--stop'
    try {
        [IO.File]::Delete($health)
        Set-ItemProperty -Confirm:$false -LiteralPath $reg -Name Environment -Value ([string[]]$settings)
        Invoke-Agent '--start'
        $until = (Get-Date).AddSeconds(60)
        while (!(Test-Path -LiteralPath $health) -and (Get-Date) -lt $until) { Start-Sleep -Seconds 1 }
        Confirm-Delivery
    } catch {
        Invoke-Agent '--stop'
        Set-ItemProperty -Confirm:$false -LiteralPath $reg -Name Environment -Value ([string[]]$original)
        Invoke-Agent '--start'
        throw
    }
    return
}
if ((Get-AgentService) -or (Test-Path -LiteralPath $root) -or (Test-Path -LiteralPath $reg) -or
    (Get-CimInstance -ClassName Win32_Service -Filter "Name='OmniSightAgent'")) {
    throw 'Instalasi sudah ada. Periksa layanan dan folder sebelum melanjutkan.'
}
$src = Join-Path $PSScriptRoot 'nax-agent.exe'
Assert-Binary $src
$file = Get-Item -LiteralPath $KeyFile -Force
if ($file.PSIsContainer -or $file.Length -ne 64 -or
    [IO.File]::ReadAllText($file.FullName) -cnotmatch '\A[0-9a-f]{64}\z') {
    throw 'Gunakan berkas hmac_key asli dari Telemetri.'
}
if (!$PSCmdlet.ShouldProcess($root,"Pasang $name untuk $AgentId")) { return }
New-Item -Confirm:$false -ItemType Directory -Path $root | Out-Null
$installed = $false
try {
    & icacls.exe $root /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-19:(OI)(CI)RX' | Out-Null
    if ($LASTEXITCODE) { throw 'ACL instalasi gagal.' }
    New-Item -Confirm:$false -ItemType Directory -Path $state | Out-Null
    & icacls.exe $state /grant:r '*S-1-5-19:(OI)(CI)M' | Out-Null
    if ($LASTEXITCODE) { throw 'ACL state gagal.' }
    Copy-Item -Confirm:$false -LiteralPath $src -Destination $exe
    Assert-Binary $exe
    [IO.File]::WriteAllBytes($key,[IO.File]::ReadAllBytes($file.FullName))
    Invoke-Agent '--install'
    $installed = $true
    $settings = @("AGENT_DEPLOYMENT=install:$([guid]::NewGuid())","AGENT_ID=$AgentId","AGENT_HMAC_KEY_FILE=$key","BACKEND_TELEMETRY_URL=$Endpoint",
                  "AGENT_HEALTH_FILE=$health","AGENT_BUFFER_DIR=$state")
    if ($BackupEndpoint) { $settings += "BACKEND_TELEMETRY_BACKUP_URL=$BackupEndpoint" }
    New-ItemProperty -Confirm:$false -Path $reg -Name Environment -PropertyType MultiString -Value $settings | Out-Null
    Invoke-Agent '--start'
    $svc = Assert-Service
    if ($svc.State -ne 'Running' -or $svc.StartMode -ne 'Auto') { throw 'Startup layanan gagal.' }
} catch {
    if ($installed) { Remove-AgentService }
    if (!(Get-AgentService)) { Remove-AgentFiles }
    throw
}
Write-Host "PASS instalasi permanen $name. Layanan tetap terpasang jika pengiriman belum berhasil."
$until = (Get-Date).AddSeconds(60)
while (!(Test-Path -LiteralPath $health) -and (Get-Date) -lt $until) { Start-Sleep -Seconds 1 }
Confirm-Delivery
