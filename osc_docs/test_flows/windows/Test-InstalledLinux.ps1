# Uji di kontainer PowerShell Linux tanpa akses Windows.
$ErrorActionPreference = 'Stop'
if (!$IsLinux -or !(Test-Path '/.dockerenv')) { throw 'Khusus kontainer uji.' }
$env:ProgramFiles = '/tmp'
[IO.Compression.ZipFile]::ExtractToDirectory('/input.zip','/tmp/NorthAxisAgent')
$global:sentMock = [DateTime]::UtcNow.AddSeconds(-10)
$global:nowMock = [DateTime]::UtcNow
function Get-CimInstance($ClassName,$Filter) {
    if ($ClassName -eq 'Win32_OperatingSystem') { return @{LastBootUpTime=$global:nowMock.AddMinutes(-4)} }
    return @{State='Running'; StartMode='Auto'; PathName='/tmp/NorthAxisAgent/nax-agent.exe'; StartName='NT AUTHORITY\LocalService'; ProcessId=70}
}
function Get-ItemPropertyValue($LiteralPath,$Name) { return @('AGENT_ID=qa','AGENT_HEALTH_FILE=/tmp/NorthAxisAgent/state/health') }
function Get-Process($Id) { return @{StartTime=$global:nowMock.AddMinutes(-3)} }
function Get-Item($LiteralPath) { return @{LastWriteTimeUtc=$global:sentMock} }
function Expect-Failure([scriptblock]$Run,[string]$Pattern) {
    try { & $Run } catch { if ($_.Exception.Message -like $Pattern) {return}; throw }
    throw 'Pengujian seharusnya ditolak.'
}
$prior = $global:nowMock.AddHours(-1).ToString("yyyy-MM-dd'T'HH:mm:ss'Z'")
$current = $global:nowMock.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'")
& /check.ps1 -AgentId qa
& /check.ps1 -AgentId qa -PreviousCheckUtc $prior
Expect-Failure { & /check.ps1 -AgentId qa -PreviousCheckUtc $current } 'Belum ada boot*'
Expect-Failure { & /check.ps1 -AgentId QA } 'Periksa ID*'
$global:sentMock = $global:nowMock.AddSeconds(-151)
Expect-Failure { & /check.ps1 -AgentId qa } 'Belum ada pengiriman*'
Write-Host 'PASS simulasi penolakan boot sama, ID berbeda dan penanda kedaluwarsa'
