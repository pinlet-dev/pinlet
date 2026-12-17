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

function Find-InnoSetupCompiler {
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) {
        return $cmd.Source
    }

    $candidates = @(
        'C:\Program Files (x86)\Inno Setup 6\ISCC.exe',
        'C:\Program Files\Inno Setup 6\ISCC.exe'
    )
    if ($env:LOCALAPPDATA) {
        $candidates += (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
    }
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            return $candidate
        }
    }

    $regKeys = @(
        'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1',
        'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1',
        'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Inno Setup 6_is1'
    )
    foreach ($key in $regKeys) {
        if (Test-Path -LiteralPath $key) {
            $installLoc = (Get-ItemProperty -LiteralPath $key -ErrorAction SilentlyContinue).InstallLocation
            if ($installLoc) {
                $candidate = Join-Path $installLoc 'ISCC.exe'
                if (Test-Path -LiteralPath $candidate) {
                    return $candidate
                }
            }
        }
    }

    throw 'Could not locate ISCC.exe. Install Inno Setup 6 or add ISCC.exe to PATH.'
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

$isccExe = Find-InnoSetupCompiler
Write-Host "Using Inno Setup compiler: $isccExe"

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

$baseName = "Pinlet-v$version-win64-setup"
$setupPath = Join-Path $distDir "$baseName.exe"
if (Test-Path -LiteralPath $setupPath) {
    Remove-Item -LiteralPath $setupPath -Force
}

$issPath = Join-Path $RepoRoot 'installer\pinlet.iss'
if (-not (Test-Path -LiteralPath $issPath)) {
    throw "Inno Setup script was not found at $issPath."
}

& $isccExe "/DAppVersion=$version" "/O$distDir" "/F$baseName" $issPath
if ($LASTEXITCODE -ne 0) {
    throw "Inno Setup compilation failed with exit code $LASTEXITCODE."
}

if (-not (Test-Path -LiteralPath $setupPath)) {
    throw "Expected installer executable was not found at $setupPath."
}

$exeInfo = Get-Item -LiteralPath $exePath
$setupInfo = Get-Item -LiteralPath $setupPath
$setupHash = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash.ToLowerInvariant()

Write-Host "Packaged Windows installer successfully:"
Write-Host "  Installer: $setupPath"
Write-Host "  Payload  : pinlet.exe ($($exeInfo.Length) bytes)"
Write-Host "  Size     : $($setupInfo.Length) bytes"
Write-Host "  SHA-256  : $setupHash"
