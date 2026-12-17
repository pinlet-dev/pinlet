param([switch] $Report)

$ErrorActionPreference = 'Stop'
if ($args.Count -eq 1 -and $args[0] -ceq '--report') {
    $Report = $true
} elseif ($args.Count -ne 0) {
    [Console]::Error.WriteLine('Usage: check-file-size.ps1 [--report]')
    exit 2
}
$root = Split-Path -Parent $PSScriptRoot
$directories = [System.Collections.Generic.Stack[string]]::new()
$directories.Push($root)
$sizes = [System.Collections.Generic.List[object]]::new()
$failed = $false

while ($directories.Count -gt 0) {
    $directory = $directories.Pop()
    foreach ($entry in Get-ChildItem -LiteralPath $directory -Force) {
        if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) {
            continue
        }
        if ($entry.PSIsContainer) {
            if ($directory -ne $root -or $entry.Name -notin @('.git', 'target')) {
                $directories.Push($entry.FullName)
            }
            continue
        }
        $path = $entry.FullName.Substring($root.Length + 1).Replace('\', '/')
        if ($entry.Extension -ceq '.rs') {
            $limit = 600
        } elseif ($path -clike 'extension/*.js') {
            $limit = 400
        } else {
            continue
        }

        $lines = 0
        foreach ($line in [IO.File]::ReadLines($entry.FullName)) {
            $lines++
        }
        if ($Report) {
            $sizes.Add([pscustomobject]@{ Lines = $lines; Path = $path })
        }
        if ($lines -gt $limit) {
            [Console]::Error.WriteLine(('{0}: {1} lines (limit: {2})' -f $path, $lines, $limit))
            $failed = $true
        } elseif ($limit -eq 600 -and $lines -ge 500) {
            [Console]::Error.WriteLine(('Warning: {0}: {1} lines (limit: {2})' -f $path, $lines, $limit))
        }
    }
}

if ($Report) {
    Write-Output 'Longest source files (up to 20):'
    $sizes | Sort-Object @{ Expression = 'Lines'; Descending = $true }, Path |
        Select-Object -First 20 | ForEach-Object { '{0,4} {1}' -f $_.Lines, $_.Path }
}

if ($failed) {
    exit 1
}
Write-Output 'All Rust source and extension JavaScript files are within their line limits.'
