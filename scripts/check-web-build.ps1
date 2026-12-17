[CmdletBinding()]
param(
    [string] $WebExe = (Join-Path $PSScriptRoot '../target/x86_64-pc-windows-msvc/release/pinlet.exe'),
    [string] $V1Exe = (Join-Path $PSScriptRoot '../target/v1/x86_64-pc-windows-msvc/release/pinlet.exe')
)

$ErrorActionPreference = 'Stop'
$dumpbin = (Get-Command dumpbin.exe -ErrorAction SilentlyContinue).Source
if (!$dumpbin) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    $dumpbin = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -find 'VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe' | Select-Object -First 1
}
if (!$dumpbin) { throw 'Install the MSVC tools to inspect the Pinlet import table.' }

$report = foreach ($build in @(
    @{ name = 'Default features'; path = $WebExe; limit = 5000000 },
    @{ name = 'No default features'; path = $V1Exe; limit = 3500000 }
)) {
    $binary = Get-Item -LiteralPath $build.path
    $imports = & $dumpbin /imports $binary.FullName
    if ($LASTEXITCODE -ne 0) { throw "dumpbin could not read $($binary.FullName)." }
    $forbidden = @($imports | Select-String '(?i)\b(ws2_32|winhttp|wininet|mswsock)\.dll\b')
    if ($forbidden.Count) { throw "$($build.name) imports $($forbidden.Line.Trim() -join ', ')." }
    if ($binary.Length -gt $build.limit) { throw "$($build.name) executable exceeds $($build.limit) bytes." }
    "- $($build.name) | $($binary.Length) bytes | SHA-256 $((Get-FileHash -LiteralPath $binary.FullName).Hash) | no network DLL imports"
}
$report | Write-Output
if ($env:GITHUB_STEP_SUMMARY) {
    @('### Pinlet executable size and imports', '', $report) | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY
}
