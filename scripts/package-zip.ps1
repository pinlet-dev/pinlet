[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$RepoRoot = Split-Path -Parent $PSScriptRoot

function Find-VcVars64 {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (Test-Path -LiteralPath $vswhere) {
        $installPath = & $vswhere -latest -products '*' `
            -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 `
            -property installationPath 2>$null | Select-Object -First 1
        if ($installPath) {
            $candidate = Join-Path $installPath 'VC\Auxiliary\Build\vcvars64.bat'
            if (Test-Path -LiteralPath $candidate) {
                return $candidate
            }
        }
    }

    $roots = @(
        (Join-Path $env:ProgramFiles 'Microsoft Visual Studio'),
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio')
    )
    $candidates = foreach ($root in $roots) {
        if (Test-Path -LiteralPath $root) {
            Get-ChildItem -Path (Join-Path $root '*\*\VC\Auxiliary\Build\vcvars64.bat') `
                -File -ErrorAction SilentlyContinue
        }
    }
    $selected = $candidates | Sort-Object FullName -Descending | Select-Object -First 1
    if ($selected) {
        return $selected.FullName
    }
    throw 'Could not locate MSVC vcvars64.bat. Install Visual Studio Build Tools with C++ x64 tools.'
}

function Import-MsvcEnvironment {
    param([Parameter(Mandatory)][string]$VcVarsPath)

    $envDump = & cmd.exe /d /s /c "`"$VcVarsPath`" >nul 2>&1 && set"
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to initialize MSVC environment via $VcVarsPath (exit code $LASTEXITCODE)."
    }
    foreach ($line in $envDump) {
        $sep = $line.IndexOf('=')
        if ($sep -gt 0) {
            $name = $line.Substring(0, $sep)
            $value = $line.Substring($sep + 1)
            [Environment]::SetEnvironmentVariable($name, $value, 'Process')
        }
    }
}

function Ensure-WindowsKitsX64Rc {
    $kitsBin = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $rcPath = $null
    if (Test-Path -LiteralPath $kitsBin) {
        $versioned = Get-ChildItem -LiteralPath $kitsBin -Directory -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
            Sort-Object { [version]$_.Name } -Descending
        foreach ($dir in $versioned) {
            $candidate = Join-Path $dir.FullName 'x64\rc.exe'
            if (Test-Path -LiteralPath $candidate) {
                $rcPath = $candidate
                break
            }
        }
        if (-not $rcPath) {
            $fallback = Join-Path $kitsBin 'x64\rc.exe'
            if (Test-Path -LiteralPath $fallback) {
                $rcPath = $fallback
            }
        }
    }

    if (-not $rcPath) {
        $cmd = Get-Command rc.exe -ErrorAction SilentlyContinue
        if ($cmd) {
            $rcPath = $cmd.Source
        }
    }
    if (-not $rcPath) {
        throw 'Could not locate Windows Kits x64\rc.exe. Install the Windows 10/11 SDK.'
    }

    $rcDir = Split-Path -Parent $rcPath
    $pathEntries = @($env:PATH -split ';' | Where-Object { $_ })
    if ($pathEntries.Count -eq 0 -or ($pathEntries[0].TrimEnd('\') -ine $rcDir.TrimEnd('\'))) {
        $env:PATH = "$rcDir;$env:PATH"
    }
    return $rcPath
}

function Read-WorkspaceVersion {
    param([Parameter(Mandatory)][string]$CargoTomlPath)

    $inWorkspacePackage = $false
    foreach ($line in [IO.File]::ReadLines($CargoTomlPath)) {
        $trimmed = $line.Trim()
        if ($trimmed -match '^\[(.+)\]$') {
            $inWorkspacePackage = ($Matches[1].Trim() -ceq 'workspace.package')
            continue
        }
        if ($inWorkspacePackage -and $trimmed -match '^version\s*=\s*"([^"]+)"') {
            return $Matches[1]
        }
    }
    throw "Could not read [workspace.package] version from $CargoTomlPath."
}

$vcvars = Find-VcVars64
Write-Host "Loading MSVC x64 toolchain: $vcvars"
Import-MsvcEnvironment -VcVarsPath $vcvars

$rcExe = Ensure-WindowsKitsX64Rc
Write-Host "Using Windows Kits x64 rc.exe: $rcExe"

if (-not $env:RUSTUP_TOOLCHAIN) {
    $hostLine = (& rustc -vV 2>$null | Select-String '^host:\s*(.+)$' | Select-Object -First 1)
    if ($hostLine -and $hostLine.Matches[0].Groups[1].Value.Trim() -ine 'x86_64-pc-windows-msvc') {
        $toolchains = & rustup toolchain list 2>$null
        if ($toolchains -match 'stable-x86_64-pc-windows-msvc') {
            $env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-msvc'
            Write-Host "Using Rust MSVC toolchain: $env:RUSTUP_TOOLCHAIN"
        }
    }
}

$cargoToml = Join-Path $RepoRoot 'Cargo.toml'
$version = Read-WorkspaceVersion -CargoTomlPath $cargoToml
Write-Host "Detected Pinlet version: $version"

Push-Location $RepoRoot
try {
    & cargo build --locked --release --target x86_64-pc-windows-msvc -p pinlet-app
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE."
    }
} finally {
    Pop-Location
}

$exePath = Join-Path $RepoRoot 'target\x86_64-pc-windows-msvc\release\pinlet.exe'
if (-not (Test-Path -LiteralPath $exePath)) {
    throw "Expected release binary was not found at $exePath."
}

$distDir = Join-Path $RepoRoot 'dist'
if (-not (Test-Path -LiteralPath $distDir)) {
    New-Item -ItemType Directory -Path $distDir | Out-Null
}

$zipName = "Pinlet-v$version-win64-portable.zip"
$zipPath = Join-Path $distDir $zipName
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$archive = [System.IO.Compression.ZipFile]::Open($zipPath, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
        $archive,
        $exePath,
        'pinlet.exe',
        [System.IO.Compression.CompressionLevel]::Optimal
    ) | Out-Null
} finally {
    $archive.Dispose()
}

# Strictly verify the archive contains ONLY pinlet.exe at root.
$verify = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
try {
    $entries = @($verify.Entries | ForEach-Object { $_.FullName })
    if ($entries.Count -ne 1 -or $entries[0] -cne 'pinlet.exe') {
        throw "Portable ZIP verification failed: expected only ['pinlet.exe'], found [$($entries -join ', ')]."
    }
} finally {
    $verify.Dispose()
}

$exeInfo = Get-Item -LiteralPath $exePath
$zipInfo = Get-Item -LiteralPath $zipPath
$zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()

Write-Host "Packaged single-file portable ZIP successfully:"
Write-Host "  Archive : $zipPath"
Write-Host "  Entries : pinlet.exe ($($exeInfo.Length) bytes)"
Write-Host "  ZIP Size: $($zipInfo.Length) bytes"
Write-Host "  SHA-256 : $zipHash"
