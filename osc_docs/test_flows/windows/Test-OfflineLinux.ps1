# Hanya simulasi kontrol alur pada kontainer Linux sekali pakai.
$ErrorActionPreference = 'Stop'
if (!$IsLinux -or !(Test-Path '/.dockerenv')) { throw 'Gunakan kontainer Linux uji.' }
$work = Join-Path /tmp ([guid]::NewGuid().ToString())
[IO.Compression.ZipFile]::ExtractToDirectory('/input.zip',$work)
$env:ProgramFiles = $work
$env:COMPUTERNAME = 'QA'
$script = [IO.File]::ReadAllText('/offline.ps1')
$script = $script.Replace('& $setup ', 'Invoke-FixtureSetup ').Replace('& $exe --restart','Invoke-FixtureRestart')
$test = Join-Path $work 'Test-OfflineService.ps1'
[IO.File]::WriteAllText($test,$script)
$global:sim = $null
$global:settings = @()
function Get-CimInstance($ClassName,$Filter) {
    if ($Filter -eq "Name='NorthAxisAgent'") { return $global:sim }
}
function Get-ItemPropertyValue($LiteralPath,$Name) { return $global:settings }
function Invoke-FixtureSetup($AgentId,$Endpoint,$BackupEndpoint,$KeyFile,$Mode,[switch]$Confirm) {
    if ($Mode -eq 'Uninstall') {
        if (!$global:sim) {throw 'Tidak ada layanan uji'}
        $global:sim = $null
        [IO.Directory]::Delete($root,$true)
        return
    }
    if ([IO.File]::ReadAllText($KeyFile) -cnotmatch '^[0-9a-f]{64}$') { throw 'Format kunci salah.' }
    $null = [IO.Directory]::CreateDirectory((Split-Path $queue))
    Copy-Item "$work/nax-agent.exe" $exe
    $global:settings = @("AGENT_ID=$AgentId","BACKEND_TELEMETRY_URL=$Endpoint","BACKEND_TELEMETRY_BACKUP_URL=$BackupEndpoint")
    $global:sim = @{State='Running';StartMode='Auto';StartName='NT AUTHORITY\LocalService';PathName=$exe;ProcessId=55}
    [IO.File]::WriteAllText($queue,'["lama"]')
    throw 'Gagal healthcheck (1)'
}
function Invoke-FixtureRestart {
    $global:LASTEXITCODE = 0
    $global:sim = $global:sim.Clone()
    $global:sim.ProcessId++
    [IO.File]::WriteAllText($queue,'["lama","baru"]')
}
& $test -DisposableVM -WhatIf
if ($global:sim) {throw 'WhatIf tidak dipatuhi'}
$global:sim = @{State='Running'}
try {
    & $test -DisposableVM -Confirm:$false
    throw 'Instalasi lama tidak ditolak.'
} catch { if ($_.Exception.Message -notlike 'Instalasi aktif*') { throw } }
if (!$global:sim) {throw 'Layanan lama terganggu.'}
$global:sim = $null
& $test -DisposableVM -Confirm:$false
if ($global:sim -or (Get-ChildItem "$work/osc_docs/secrets" -File)) {throw 'Sisa data uji'}
Write-Host 'PASS perlindungan instalasi lama dan pembersihan sumber kunci.'
