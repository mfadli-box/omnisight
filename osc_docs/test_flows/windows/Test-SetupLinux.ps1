# Uji paket di kontainer tanpa akses jaringan. SCM, registry, ACL dan biner disimulasikan.
$ErrorActionPreference = 'Stop'
if (!$IsLinux -or !(Test-Path '/.dockerenv')) { throw 'Gunakan kontainer PowerShell Linux.' }
$work = Join-Path /tmp ([guid]::NewGuid().ToString())
[IO.Compression.ZipFile]::ExtractToDirectory('/input.zip',$work)
foreach ($line in (Get-Content "$work/SHA256SUMS.txt")) {
    $hash, $file = $line -split '  '
    if ((Get-FileHash -LiteralPath "$work/$file").Hash -ne $hash) { throw 'Checksum salah' }
}
$env:ProgramFiles = $work
$setup = "$work/Setup-Agent.ps1"
$source = [IO.File]::ReadAllText($setup)
if (!$source.Contains('& $exe $Action')) { throw 'Adapter tidak cocok' }
[IO.File]::WriteAllText($setup,$source.Replace('& $exe $Action','Invoke-SimulatedAgent $Action'))
$global:svcMock = $null
$global:failStart = $false
$global:simLegacy = $false
function Get-CimInstance($ClassName,$Filter) {
    if ($Filter -eq "Name='OmniSightAgent'") {
        if ($global:simLegacy) { return @{State='Running'} }
        return
    }
    if ($Filter -ne "Name='NorthAxisAgent'") { throw 'Nama layanan salah' }
    return $global:svcMock
}
function icacls.exe { $global:LASTEXITCODE = 0 }
function New-ItemProperty($Path,$Name,$PropertyType,$Value) {
    if ($Name -ne 'Environment' -or $PropertyType -ne 'MultiString' -or
        $Value -notcontains "AGENT_BUFFER_DIR=$state" -or
        $Value -notcontains "BACKEND_TELEMETRY_BACKUP_URL=$($options.BackupEndpoint)" -or
        $Value -notcontains "BACKEND_TELEMETRY_URL=$($options.Endpoint)" -or
        $Value -notcontains "AGENT_HMAC_KEY_FILE=$key") { throw 'Registry salah' }
    $global:settingsMock = $Value
}
function Get-ItemPropertyValue($LiteralPath,$Name) { return $global:settingsMock }
function Set-ItemProperty($LiteralPath,$Name,$Value) {
    if ($Name -ne 'Environment' -or $Value -notcontains "AGENT_BUFFER_DIR=$state") {throw 'Registry berubah'}
    $global:settingsMock = $Value
}
function Invoke-SimulatedAgent($Action) {
    $global:LASTEXITCODE = 0
    switch ($Action) {
        '--install' {
            $global:svcMock = @{PathName=$exe; StartMode='Auto'; StartName='NT AUTHORITY\LocalService'; State='Stopped'}
        }
        '--start' {
            if ($global:failStart) { $global:failStart = $false; $global:LASTEXITCODE = 1; return }
            $global:svcMock.State = 'Running'
            [IO.File]::WriteAllText($health,'')
        }
        '--version' { Write-Host 'A3.6' }
        '--diagnose' {
            if ($env:BACKEND_TELEMETRY_URL -ne 'https://primary.example.org/api/v1/telemetry/ingest' -or $env:BACKEND_TELEMETRY_BACKUP_URL) { throw 'Endpoint diagnosis salah' }
            $global:diagnosed = $true
        }
        '--status' { if (!$global:svcMock) { throw 'Layanan hilang' } }
        'healthcheck' { if (!(Test-Path $env:AGENT_HEALTH_FILE)) { $global:LASTEXITCODE = 1 } }
        '--stop' { $global:svcMock.State = 'Stopped' }
        '--report-uninstall' {
            if ($global:svcMock -or !$env:AGENT_DEPLOYMENT -or !(Test-Path $env:AGENT_HMAC_KEY_FILE)) {
                throw 'Waktu notifikasi salah'
            }
            $global:reported = $true
        }
        '--uninstall' { $global:svcMock = $null }
        default { throw 'Perintah tidak dikenal' }
    }
}
function Expect-Failure([scriptblock]$Run,[string]$Pattern) {
    try { & $Run } catch { if ($_.Exception.Message -like $Pattern) { return }; throw }
    throw "Gagal mendeteksi kesalahan $Pattern"
}
$options = @{AgentId='windows-a2-test';KeyFile="$work/source";Endpoint='https://nax-tower.pronasindo.com/api/v1/telemetry/ingest';BackupEndpoint='https://172.27.22.66:36663/api/v1/telemetry/ingest'}
$folder = "$work/NorthAxisAgent"
[IO.File]::WriteAllText($options.KeyFile,'invalid')
Expect-Failure { & $setup @options } 'Gunakan berkas*'
[IO.File]::WriteAllText($options.KeyFile,('a'*64))
$bad = $options.Clone()
$bad.BackupEndpoint = $bad.Endpoint
Expect-Failure { & $setup @bad } 'Gunakan dua*'
$bad.Endpoint = 'http://localhost/api/v1/telemetry/ingest'
Expect-Failure { & $setup @bad } 'URL ingest*'
$global:simLegacy = $true
Expect-Failure { & $setup @options } 'Instalasi sudah*'
$global:simLegacy = $false
& $setup @options -WhatIf
if (Test-Path $folder) { throw 'WhatIf menulis data' }
$global:failStart = $true
Expect-Failure { & $setup @options } 'Gagal --start*'
if ($global:svcMock -or (Test-Path $folder)) { throw 'Rollback gagal' }
$global:failStart = $false
& $setup @options
Expect-Failure { & $setup @options } 'Instalasi sudah*'
if (Test-Path '/previous.zip') {
    [IO.Compression.ZipFile]::ExtractToDirectory('/previous.zip', "$work/previous")
    $installedExe = "$folder/nax-agent.exe"
    [IO.File]::Copy("$work/previous/nax-agent.exe", $installedExe, $true)
    if (!($global:settingsMock -like 'AGENT_DEPLOYMENT=install:*')) {throw 'Penanda instalasi hilang'}
    $global:settingsMock = @($global:settingsMock | Where-Object {$_ -notlike 'AGENT_DEPLOYMENT=*'})
    $oldHash = (Get-FileHash $installedExe).Hash
    $page = "$folder/state/telemetry-v1.queue.0000000001"
    [IO.File]::WriteAllText($page,'[]')
    $global:failStart = $true
    Expect-Failure { & $setup -Mode Upgrade } 'Gagal --start*'
    if ((Get-FileHash $installedExe).Hash -ne $oldHash -or $global:svcMock.State -ne 'Running') {
        throw 'Rollback upgrade gagal'
    }
    & $setup -Mode Upgrade
    if ((Get-FileHash $installedExe).Hash -ne (Get-FileHash "$work/nax-agent.exe").Hash -or
        !(Test-Path $page) -or [IO.File]::ReadAllText("$folder/hmac_key") -ne ('a'*64)) {
        throw 'Upgrade mengubah kunci atau antrean'
    }
    if (!($global:settingsMock -like 'AGENT_DEPLOYMENT=upgrade:*:A3.5')) {throw 'Penanda upgrade hilang'}
    $newEndpoint = 'https://primary.example.org/api/v1/telemetry/ingest'
    $global:failStart = $true
    Expect-Failure { & $setup -SetEndpoints -Endpoint $newEndpoint } 'Gagal --start*'
    if ($global:settingsMock -notcontains "BACKEND_TELEMETRY_URL=$($options.Endpoint)") {throw 'Rollback endpoint gagal'}
    & $setup -SetEndpoints -Endpoint $newEndpoint
    if ($global:settingsMock -notcontains "BACKEND_TELEMETRY_URL=$newEndpoint" -or
        ($global:settingsMock -like 'BACKEND_TELEMETRY_BACKUP_URL=*')) { throw 'Perubahan endpoint gagal' }
    $env:SystemRoot = $work
    $env:BACKEND_TELEMETRY_BACKUP_URL = 'test'
    & $setup -Mode Diagnose
    if (!$global:diagnosed -or $env:BACKEND_TELEMETRY_BACKUP_URL -ne 'test' -or $global:svcMock.State -ne 'Running') { throw 'Diagnostik mengubah lingkungan' }
    Write-Host 'PASS diagnostik tanpa restart dan pemulihan lingkungan'
    Write-Host 'PASS upgrade dan rollback A3.5 ke A3.6 serta konfigurasi endpoint'
}
& $setup -Mode Status
[IO.File]::Delete("$folder/state/health")
Expect-Failure { & $setup -Mode Status } 'Gagal healthcheck*'
if ($global:svcMock.State -ne 'Running') { throw 'Layanan hilang saat offline' }
$original = $global:svcMock.PathName
$global:svcMock.PathName = 'foreign.exe'
Expect-Failure { & $setup -Mode Uninstall } 'Layanan tidak*'
$global:svcMock.PathName = $original
& $setup -Mode Uninstall
if (!$global:reported -or $global:svcMock -or (Test-Path $folder) -or !(Test-Path $options.KeyFile)) { throw 'Uninstall gagal' }
Write-Host 'PASS validasi, ACL simulasi, rollback, instalasi, status, offline dan uninstall'
