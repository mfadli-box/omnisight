#Requires -Version 5.1
# Regresi pembacaan JSON tanpa mengakses layanan atau antrean asli.
param([string]$Script = (Join-Path $PSScriptRoot 'Test-Agent.ps1'))
$ErrorActionPreference = 'Stop'
$tokens = $null
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Script, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw $errors[0] }
foreach ($functionName in 'ConvertFrom-AgentQueue', 'Get-BufferedSamples') {
    $node = $ast.Find({ param($n)
        $n -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $n.Name -eq $functionName
    }, $false)
    . ([scriptblock]::Create($node.Extent.Text))
}

$bufferFile = [IO.Path]::GetTempFileName()
try {
    $samples = @(1..32 | ForEach-Object { [Convert]::ToBase64String([byte[]]($_..($_ + 31))) })
    foreach ($count in 1, 2, 32) {
        $expected = @($samples | Select-Object -First $count)
        $json = ConvertTo-Json -InputObject $expected -Compress
        [IO.File]::WriteAllText($bufferFile, $json)
        $items = @(Get-BufferedSamples)
        if ($items.Count -ne $count) { throw 'Jumlah rekaman salah' }
        for ($i = 0; $i -lt $count; $i++) {
            if ($items[$i] -isnot [string] -or $items[$i] -cne $expected[$i]) { throw 'Urutan rekaman salah' }
        }
        Write-Host "PASS $count rekaman"
    }
    $overLimit = ConvertTo-Json -InputObject ($samples + $samples[0]) -Compress
    foreach ($bad in '["abc!"]', '["AA=="]', '[null]', '[["abc"]]', '{}', 'null', '[', $overLimit) {
        $rejected = $false
        try { $null = ConvertFrom-AgentQueue $bad } catch { $rejected = $true }
        if (!$rejected) { throw 'Antrean rusak diterima' }
    }
    Write-Host 'PASS penolakan antrean rusak dan melebihi batas'
} finally {
    Remove-Item -LiteralPath $bufferFile -Force
}
