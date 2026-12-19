# Jalankan di kontainer PowerShell Linux sementara dengan ZIP di /input.zip.
# SCM, registri, ACL, PID, antrean dan waktu boot disimulasikan.
$ErrorActionPreference = 'Stop'
if (!$IsLinux -or !(Test-Path '/.dockerenv')) { throw 'Gunakan kontainer Linux uji.' }
$work = Join-Path /tmp ([guid]::NewGuid().ToString())
[IO.Compression.ZipFile]::ExtractToDirectory('/input.zip', $work)
foreach ($line in (Get-Content "$work/SHA256SUMS.txt")) {
    $hash, $file = $line -split '  '
    if ((Get-FileHash -LiteralPath "$work/$file").Hash -ne $hash) { throw 'Checksum salah' }
}
& "$PSScriptRoot/Test-Queue.ps1" -Script "$work/Test-Agent.ps1"
$env:ProgramFiles = $work
$global:simService = $null
$global:simBoot = (Get-Date).AddHours(-1)
$global:simLegacy = $true
function Get-CimInstance($ClassName, $Filter) {
    if ($ClassName -eq 'Win32_OperatingSystem') { return @{LastBootUpTime=$global:simBoot} }
    if ($Filter -eq "Name='OmniSightAgent'") {
        if ($global:simLegacy) { return @{State='Running'} }
        return
    }
    if ($Filter -ne "Name='NorthAxisAgent'") { throw 'Nama layanan salah' }
    return $global:simService
}
function icacls.exe { $global:LASTEXITCODE = 0 }
function New-ItemProperty($Path, $Name, $PropertyType, $Value) {
    if ($Path -ne 'HKLM:\SYSTEM\CurrentControlSet\Services\NorthAxisAgent' -or
        $Name -ne 'Environment' -or $Value -notcontains "AGENT_BUFFER_DIR=$state") {
        throw 'Registri salah'
    }
}
function Invoke-SimulatedAgent($Action) {
    $global:LASTEXITCODE = 0
    switch ($Action) {
        '--install' {
            if ((Split-Path -Leaf $exe) -ne 'nax-agent.exe') { throw 'Nama biner salah' }
            $global:simService = @{PathName=$exe; StartMode='Auto'; StartName='NT AUTHORITY\LocalService'; State='Stopped'; ProcessId=10}
        }
        { $_ -in '--start','--restart' } {
            $global:simService.State = 'Running'
            $global:simService.ProcessId++
            $items = @()
            if (Test-Path $bufferFile) { $items = @(Get-BufferedSamples) }
            $items += [Convert]::ToBase64String([byte[]](1..32 + $global:simService.ProcessId))
            [IO.File]::WriteAllText($bufferFile, (ConvertTo-Json -InputObject $items -Compress))
        }
        '--status' { if ($global:simService.State -ne 'Running') { throw 'Status salah' } }
        '--stop' { $global:simService.State = 'Stopped' }
        '--uninstall' { $global:simService = $null }
        default { throw 'Perintah tidak dikenal' }
    }
}
$test = "$work/Test-Agent.ps1"
$source = [IO.File]::ReadAllText($test)
if (!$source.Contains('& $exe $Action')) { throw 'Adapter simulasi tidak cocok' }
[IO.File]::WriteAllText($test, $source.Replace('& $exe $Action','Invoke-SimulatedAgent $Action'))
try {
    & $test
    throw 'Layanan lama tidak terdeteksi'
} catch {
    if ($_.Exception.Message -notlike 'Layanan OmniSightAgent masih ada*') { throw }
}
$global:simLegacy = $false
& $test -KeepForBoot
if ($global:simService.State -ne 'Running') { throw 'Layanan tidak dipertahankan' }
try {
    & $test -Mode AfterBoot
    throw 'Deteksi boot gagal'
} catch {
    if ($_.Exception.Message -ne 'Belum ada reboot') { throw }
}
$global:simBoot = Get-Date
& $test -Mode AfterBoot
if ($global:simService -or (Test-Path "$work/NorthAxis-A3-Test")) { throw 'Pembersihan gagal' }
Write-Host 'PASS simulasi paket Windows, layanan lama, restart, AfterBoot dan pembersihan'
