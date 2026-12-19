#Requires -Version 5.1
#Requires -RunAsAdministrator
param(
    [ValidateSet('Test','AfterBoot','Cleanup')][string]$Mode = 'Test',
    [switch]$KeepForBoot,
    [string]$Endpoint, [string]$BackupEndpoint, [string]$AgentId, [string]$KeyFile
)
$ErrorActionPreference = 'Stop'
$name = 'NorthAxisAgent'
$root = Join-Path $env:ProgramFiles 'NorthAxis-A3-Test'
$exe = Join-Path $root 'nax-agent.exe'
$state = Join-Path $root 'state'
$health = Join-Path $state 'health'
$bufferFile = Join-Path $state 'telemetry-v1.queue'
$key = Join-Path $root 'hmac_key'
$record = Join-Path $root 'test.json'
$reg = "HKLM:\SYSTEM\CurrentControlSet\Services\$name"
function Get-AgentService {
    Get-CimInstance -ClassName Win32_Service -Filter "Name='$name'"
}
function Invoke-Agent([string]$Action) {
    & $exe $Action
    if ($LASTEXITCODE -ne 0) { throw "Gagal $Action ($LASTEXITCODE)" }
}
function Get-BootTime {
    (Get-CimInstance -ClassName Win32_OperatingSystem).LastBootUpTime.ToUniversalTime().Ticks.ToString()
}
function ConvertFrom-AgentQueue([string]$Json) {
    # Properti objek mempertahankan array JSON di PowerShell 5.1 dan 7.
    try {
        $snapshot = ConvertFrom-Json -InputObject ('{"records":' + $Json + '}') -ErrorAction Stop
    } catch {
        throw 'Format JSON antrean tidak valid.'
    }
    $items = $snapshot.records
    if ($items -isnot [array] -or $items.Count -gt 32) {
        throw 'Antrean harus berupa array berisi maksimal 32 rekaman.'
    }
    foreach ($item in $items) {
        if ($item -isnot [string]) { throw 'Rekaman antrean harus berupa string Base64.' }
        try {
            $decoded = [Convert]::FromBase64String($item)
        } catch {
            throw 'Rekaman antrean berisi Base64 tidak valid.'
        }
        if ($decoded.Length -le 28) { throw 'Rekaman antrean terlalu pendek.' }
    }
    return $items
}
function Get-BufferedSamples {
    $until = (Get-Date).AddSeconds(35)
    while ((Get-Date) -lt $until) {
        if (Test-Path -LiteralPath $bufferFile) {
            $raw = Get-Content -LiteralPath $bufferFile -Raw -ErrorAction Stop
            $items = @(ConvertFrom-AgentQueue $raw)
            if ($items.Count -gt 0) { return $items }
        }
        Start-Sleep -Seconds 1
    }
    throw 'Buffer tidak terisi dalam 35 detik'
}
function Confirm-Agent([bool]$Online) {
    $service = Get-AgentService
    if ($service.State -ne 'Running' -or $service.StartMode -ne 'Auto' -or
        $service.StartName -ne 'NT AUTHORITY\LocalService') { throw 'Periksa status, akun dan mode startup' }
    Invoke-Agent '--status'
    if ($Online) {
        $until = (Get-Date).AddSeconds(60)
        while (!(Test-Path $health) -and (Get-Date) -lt $until) { Start-Sleep -Seconds 1 }
        $env:AGENT_HEALTH_FILE = $health
        Invoke-Agent 'healthcheck'
        Write-Host 'PASS pengiriman HTTPS'
    } else {
        Start-Sleep -Seconds 3
        if ((Test-Path $health) -or (Get-AgentService).State -ne 'Running') { throw 'Status offline tidak sesuai' }
        Write-Host 'PASS layanan hidup tanpa penanda pengiriman (uji offline)'
    }
}
function Remove-TestAgent {
    $svc = Get-AgentService
    if ($svc) {
        if ($svc.PathName.Trim('"') -ine $exe) { throw 'Layanan lain terdeteksi. Pembersihan dibatalkan.' }
        Invoke-Agent '--stop'
        Invoke-Agent '--uninstall'
        for ($i=0; $i -lt 15 -and (Get-AgentService); $i++) { Start-Sleep -Seconds 1 }
        if (Get-AgentService) { throw 'Layanan belum terhapus' }
    }
    foreach ($path in @($health,$key,$exe,$record,(Join-Path $state "telemetry-v1.queue"),(Join-Path $state "telemetry-v1.queue.tmp"))) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
    }
    if (Test-Path $state) { [IO.Directory]::Delete($state) }
    [IO.Directory]::Delete($root)
    Write-Host 'PASS pembersihan'
}
$oldHealth = $env:AGENT_HEALTH_FILE
$cleanup = $false
try {
    if ($Mode -ne 'Test') {
        $meta = Get-Content -LiteralPath $record -Raw | ConvertFrom-Json
        if ((Get-FileHash $exe).Hash -ne $meta.Hash) { throw 'Biner uji berubah' }
        if ($Mode -eq 'AfterBoot') {
            if ($meta.Boot -eq (Get-BootTime)) { throw 'Belum ada reboot' }
            Confirm-Agent $meta.Online
            Write-Host 'PASS startup setelah reboot'
        }
        Remove-TestAgent
        return
    }
    if (Get-CimInstance -ClassName Win32_Service -Filter "Name='OmniSightAgent'") {
        throw 'Layanan OmniSightAgent masih ada. Gunakan mesin uji kosong atau selesaikan uji lama dengan paket asal.'
    }
    if ((Get-AgentService) -or (Test-Path $root) -or (Test-Path $reg)) {
        throw 'Instalasi NorthAxisAgent sudah ada. Untuk uji sebelumnya setelah reboot, gunakan -Mode AfterBoot.'
    }
    $online = [bool]($Endpoint -or $BackupEndpoint -or $AgentId -or $KeyFile)
    if ($online) {
        foreach ($url in @($Endpoint, $BackupEndpoint)) {
            if (!$url) { continue }
            if (![Uri]::IsWellFormedUriString($url, [UriKind]::Absolute) -or
                ([uri]$url).Scheme -ne 'https' -or ([uri]$url).UserInfo -or
                ([uri]$url).Query -or ([uri]$url).Fragment) { throw 'Endpoint harus HTTPS tanpa kredensial, query dan fragmen' }
        }
        if ($BackupEndpoint -and ([uri]$Endpoint).Authority -eq ([uri]$BackupEndpoint).Authority) {
            throw 'Gunakan dua origin terpisah'
        }
        if ($AgentId -notmatch '^[A-Za-z0-9_-]{1,128}$' -or $Endpoint -notmatch '^https://' -or
            !(Test-Path -LiteralPath $KeyFile -PathType Leaf)) { throw 'Periksa Endpoint, AgentId dan KeyFile' }
    } else {
        $AgentId = 'windows-a3-offline'
        $Endpoint = 'https://127.0.0.1:1/ingest'
    }
    $src = Join-Path $PSScriptRoot 'nax-agent.exe'
    $expected = (Get-Content (Join-Path $PSScriptRoot 'SHA256SUMS.txt') | Where-Object { $_ -match '  nax-agent\.exe$' }) -split '  '
    if (!$expected -or (Get-FileHash $src).Hash -ne $expected[0]) { throw 'Checksum biner tidak cocok' }
    New-Item -ItemType Directory -Path $root | Out-Null
    $cleanup = $true
    & icacls.exe $root /inheritance:r /grant:r '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F' '*S-1-5-19:(OI)(CI)RX' | Out-Null
    if ($LASTEXITCODE) { throw 'ACL instalasi gagal' }
    New-Item -ItemType Directory -Path $state | Out-Null
    & icacls.exe $state /grant:r '*S-1-5-19:(OI)(CI)M' | Out-Null
    if ($LASTEXITCODE) { throw 'ACL status gagal' }
    Copy-Item -LiteralPath $src -Destination $exe
    if ((Get-FileHash $exe).Hash -ne $expected[0]) { throw 'Salinan tidak cocok' }
    if ($online) {
        Copy-Item -LiteralPath $KeyFile -Destination $key
    } else {
        $bytes = New-Object byte[] 32
        $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
        $rng.GetBytes($bytes)
        $rng.Dispose()
        [IO.File]::WriteAllText($key,[Convert]::ToBase64String($bytes))
    }
    @{Boot=Get-BootTime; Online=$online; Hash=$expected[0]} | ConvertTo-Json | Set-Content $record
    Invoke-Agent '--install'
    $settings = @("AGENT_ID=$AgentId","AGENT_HMAC_KEY_FILE=$key","BACKEND_TELEMETRY_URL=$Endpoint","AGENT_HEALTH_FILE=$health","AGENT_BUFFER_DIR=$state")
    if ($BackupEndpoint) { $settings += "BACKEND_TELEMETRY_BACKUP_URL=$BackupEndpoint" }
    New-ItemProperty -Path $reg -Name Environment -PropertyType MultiString -Value $settings | Out-Null
    Invoke-Agent '--start'
    Confirm-Agent $online
    if (!$online) { $prior = @(Get-BufferedSamples) }
    $first = (Get-AgentService).ProcessId
    Invoke-Agent '--restart'
    Confirm-Agent $online
    if ((Get-AgentService).ProcessId -eq $first) { throw 'PID belum berubah' }
    if (!$online) {
        $until = (Get-Date).AddSeconds(35)
        do {
            $after = @(Get-BufferedSamples)
            if ($after.Count -gt $prior.Count) { break }
            Start-Sleep -Seconds 1
        } while ((Get-Date) -lt $until)
        if ($after.Count -le $prior.Count) { throw 'Antrean tidak bertambah setelah restart' }
        for ($i = 0; $i -lt $prior.Count; $i++) {
            if ($after[$i] -cne $prior[$i]) { throw 'Antrean lama tidak dipertahankan' }
        }
        Write-Host 'PASS antrean offline bertahan setelah restart'
    }
    Invoke-Agent '--stop'
    if ((Get-AgentService).State -ne 'Stopped' -or (Test-Path $health)) { throw 'Penghentian gagal' }
    Write-Host 'PASS install, start, status, restart, stop'
    if ($KeepForBoot) {
        Invoke-Agent '--start'
        Confirm-Agent $online
        $cleanup = $false
        Write-Host 'Layanan dipertahankan. Setelah reboot manual jalankan -Mode AfterBoot.'
    }
} finally {
    $env:AGENT_HEALTH_FILE = $oldHealth
    if ($cleanup) { Remove-TestAgent }
}
