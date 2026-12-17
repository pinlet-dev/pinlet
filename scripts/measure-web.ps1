<# .SYNOPSIS
Measures WebView2 startup and reclamation in disposable portable Pinlet instances.
.DESCRIPTION
Run on the signed-in Windows desktop with serve-test-pages.ps1 running.
The cycle scenario opens and closes real widgets in the same Pinlet process.
#>
[CmdletBinding()]
param(
    [string] $Exe = (Join-Path $PSScriptRoot '../target/x86_64-pc-windows-msvc/release/pinlet.exe'),
    [ValidateSet('idle', 'one', 'three', 'cycle', 'picker', 'companion-cycle', 'soak')]
    [string] $Scenario = 'cycle',
    [uri] $Pages = 'http://127.0.0.1:8765',
    [switch] $Interact,
    [switch] $Companion,
    [string] $WireFixture = (Join-Path $PSScriptRoot '../testdata/wire/chrome-clip.json'),
    [ValidateRange(1, 100)] [int] $Cycles = 20,
    [ValidateRange(1, 48)] [int] $Hours = 8,
    [string] $OutputPath = (Join-Path $PSScriptRoot "../target/pinlet-verification/web-$Scenario.json")
)

$ErrorActionPreference = 'Stop'
if ($Companion -and $Scenario -ne 'idle') {
    throw '-Companion selects the listening variant of the idle scenario.'
}
if ($Interact -and $Scenario -ne 'cycle') {
    throw '-Interact selects the two-widget interactive variant of cycle.'
}
if ($Pages.Scheme -ne 'http' -or $Pages.Host -notin '127.0.0.1', 'localhost') {
    throw 'Use the loopback reference-page server.'
}
$exeFile = Get-Item -LiteralPath $Exe
$mutex = $null
if ([Threading.Mutex]::TryOpenExisting('Local\Pinlet.SingleInstance', [ref]$mutex)) {
    $mutex.Dispose()
    throw 'A Pinlet instance already owns the desktop session.'
}
$testCompanion = $Companion -or $Scenario -eq 'companion-cycle'
$hostKeys = @(
    'HKCU:\Software\Google\Chrome\NativeMessagingHosts\com.pinlet.webclip',
    'HKCU:\Software\Microsoft\Edge\NativeMessagingHosts\com.pinlet.webclip'
)
if ($testCompanion -and @($hostKeys | Where-Object { Test-Path -LiteralPath $_ }).Count) {
    throw 'Use a test account without an existing Pinlet Native Messaging registration.'
}

if (-not ('Pinlet.WebProbe' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace Pinlet {
    public static class WebProbe {
        [StructLayout(LayoutKind.Sequential)]
        struct Counters {
            public uint Size, PageFaultCount;
            public UIntPtr PeakWorkingSet, WorkingSet, PeakPagedPool, PagedPool,
                PeakNonPagedPool, NonPagedPool, PagefileUsage, PeakPagefileUsage,
                PrivateUsage, PrivateWorkingSet;
            public ulong SharedCommitUsage;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct Rect { public int Left, Top, Right, Bottom; }
        [StructLayout(LayoutKind.Sequential)]
        struct Point { public int X, Y; }
        [DllImport("kernel32.dll", EntryPoint = "K32GetProcessMemoryInfo")]
        static extern bool GetProcessMemoryInfo(IntPtr process, ref Counters counters, uint size);
        [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string className, string title);
        [DllImport("user32.dll")]
        static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);
        [DllImport("user32.dll")]
        static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll", ExactSpelling = true, SetLastError = true)]
        public static extern bool PostMessageW(IntPtr window, uint message, UIntPtr data, IntPtr unused);
        [DllImport("user32.dll")]
        static extern bool GetWindowRect(IntPtr window, out Rect rect);
        [DllImport("user32.dll")]
        static extern bool SetCursorPos(int x, int y);
        [DllImport("user32.dll")]
        static extern bool GetCursorPos(out Point point);
        [DllImport("user32.dll")]
        static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
        static extern IntPtr GetWindowLongPtr(IntPtr window, int index);
        [DllImport("user32.dll")]
        static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")]
        static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);

        public static ulong PrivateWorkingSet(IntPtr handle) {
            var counters = new Counters { Size = (uint)Marshal.SizeOf(typeof(Counters)) };
            return GetProcessMemoryInfo(handle, ref counters, counters.Size)
                ? counters.PrivateWorkingSet.ToUInt64() : 0;
        }
        public static IntPtr[] Windows(int pid, string className, bool messageOnly) {
            var result = new List<IntPtr>();
            var parent = messageOnly ? new IntPtr(-3) : IntPtr.Zero;
            var window = IntPtr.Zero;
            while ((window = FindWindowExW(parent, window, className, null)) != IntPtr.Zero) {
                uint owner;
                if (GetWindowThreadProcessId(window, out owner) != 0 &&
                    owner == (uint)pid && (messageOnly || IsWindowVisible(window))) result.Add(window);
            }
            return result.ToArray();
        }
        public static int[] Pointer() {
            var dpi = SetThreadDpiAwarenessContext(new IntPtr(-4));
            try { return GetCursorPos(out Point p) ? new int[] { p.X, p.Y } : null; }
            finally { if (dpi != IntPtr.Zero) SetThreadDpiAwarenessContext(dpi); }
        }
        public static bool MovePointer(int x, int y) {
            var dpi = SetThreadDpiAwarenessContext(new IntPtr(-4));
            try { return SetCursorPos(x, y); }
            finally { if (dpi != IntPtr.Zero) SetThreadDpiAwarenessContext(dpi); }
        }
        public static bool MoveToWidget(IntPtr window) {
            var dpi = SetThreadDpiAwarenessContext(new IntPtr(-4));
            try {
                return GetWindowRect(window, out Rect r) &&
                    SetCursorPos(r.Left+(r.Right-r.Left)/2, r.Top+(r.Bottom-r.Top)/2);
            } finally {
                if (dpi != IntPtr.Zero) SetThreadDpiAwarenessContext(dpi);
            }
        }
        public static bool Interactive(IntPtr window) {
            const long NoActivate = 0x08000000;
            return IsWindowVisible(window) && (GetWindowLongPtr(window,-20).ToInt64() & NoActivate) == 0
                && GetForegroundWindow() == window;
        }
        public static void ToggleInteractive() {
            foreach (byte key in new byte[] { 0x11, 0x12, 0x49 })
                keybd_event(key, 0, 0, UIntPtr.Zero);
            foreach (byte key in new byte[] { 0x49, 0x12, 0x11 })
                keybd_event(key, 0, 2, UIntPtr.Zero);
        }
    }
}
'@
}

$output = [IO.Path]::GetFullPath($OutputPath)
$root = Join-Path ([IO.Path]::GetDirectoryName($output)) ('web-probe-' + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $root -Force
$samples = [Collections.Generic.List[object]]::new()
$cases = [Collections.Generic.List[object]]::new()
$gates = [ordered]@{}
foreach ($key in @('G-IDLE') + @(1..6 | ForEach-Object { "G-MEM-$_" })) {
    $gates[$key] = [ordered]@{ status = 'not_run'; values = $null }
}
$startedAt = [DateTimeOffset]::UtcNow
$clock = [Diagnostics.Stopwatch]::StartNew()

function Send-Message([IntPtr] $Window, [uint32] $Message, [uint32] $Value = 0) {
    if (![Pinlet.WebProbe]::PostMessageW($Window, $Message, [UIntPtr]::new($Value), [IntPtr]::Zero)) {
        throw "Could not post message $Message to the test instance."
    }
}

function Wait-Windows($Run, [string] $Class, [int] $Count, [bool] $Hidden = $false) {
    $timeout = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($Run.process.HasExited) { throw "Pinlet exited early. See $($Run.dir)" }
        $windows = [Pinlet.WebProbe]::Windows($Run.process.Id, $Class, $Hidden)
        if ($windows.Length -eq $Count) { return $windows }
        Start-Sleep -Milliseconds 20
    } while ($timeout.Elapsed.TotalSeconds -lt 12)
    throw "Expected $Count windows of class $Class. See $($Run.dir)"
}

function Start-Run([string] $Name, [string] $Page) {
    $dir = Join-Path $root $Name
    $null = New-Item -ItemType Directory -Path $dir
    $binary = Join-Path $dir 'pinlet.exe'
    Copy-Item -LiteralPath $exeFile.FullName -Destination $binary
    $null = New-Item -ItemType File -Path (Join-Path $dir 'pinlet.portable')
    $arguments = @('--no-splash')
    if ($Companion) {
        $data = New-Item -ItemType Directory -Path (Join-Path $dir 'data')
        [IO.File]::WriteAllText((Join-Path $data.FullName 'config.toml'),
            "schema_version = 2`n[web.companion]`nenabled = true`n")
    }
    if ($Page) {
        $url = [Uri]::new($Pages, "/$Page.html")
        if ((Invoke-WebRequest -UseBasicParsing $url -TimeoutSec 5).StatusCode -ne 200) {
            throw "Reference page $Page was not served."
        }
        $arguments += @('--debug-web-clip', $url.AbsoluteUri, '--viewport', '1200x800', '--region', '0,0,540,330')
    }
    $original = $env:PINLET_WEB_MEASURE
    try {
        $env:PINLET_WEB_MEASURE = '1'
        $p = Start-Process -FilePath $binary -WorkingDirectory $dir -ArgumentList $arguments -PassThru -WindowStyle Hidden
    } finally {
        $env:PINLET_WEB_MEASURE = $original
    }
    $run = [pscustomobject]@{
        process = $p; dir = $dir; name = $Name; hidden = [IntPtr]::Zero; binary = $binary
        tracked = [Collections.Generic.HashSet[int]]::new()
    }
    try {
        $run.hidden = @(Wait-Windows $run 'PinletHiddenWnd' 1 $true)[0]
        Start-Sleep -Seconds 11
        return $run
    } catch {
        Stop-Run $run
        throw
    }
}

function Stop-Run($Run) {
    if (!$Run.process.HasExited) {
        try {
            if ($Run.hidden -ne [IntPtr]::Zero) { Send-Message $Run.hidden 0x10 }
        } finally {
            if (!$Run.process.WaitForExit(5000)) {
                Stop-Process -Id $Run.process.Id
                $Run.process.WaitForExit()
            }
        }
    }
    if ($testCompanion) {
        $cleanup = Start-Process -FilePath $Run.binary -ArgumentList '--unregister-native-host' -Wait -PassThru -WindowStyle Hidden
        if ($cleanup.ExitCode -ne 0) { throw 'The portable test registration could not be removed.' }
    }
}

function Wait-Companion([bool] $Enabled) {
    $timeout = [Diagnostics.Stopwatch]::StartNew()
    do {
        $listening = [IO.Directory]::GetFiles('\\.\pipe\') -contains '\\.\pipe\PinletWebClip'
        $registrations = @($hostKeys | Where-Object { Test-Path -LiteralPath $_ }).Count
        if ($listening -eq $Enabled -and $registrations -eq (2 * [int] $Enabled)) { return }
        Start-Sleep -Milliseconds 25
    } while ($timeout.Elapsed.TotalSeconds -lt 5)
    throw "Companion did not reach enabled=$Enabled."
}

function Set-Companion($Run, [bool] $Enabled) {
    Send-Message $Run.hidden 0x8015 ([uint32] $Enabled)
    Wait-Companion $Enabled
}

function Measure-Companion($Run, $Baseline, $Measurements) {
    foreach ($toggle in 1..10) {
        Set-Companion $Run $true
        Set-Companion $Run $false
    }
    Start-Sleep -Seconds 11
    $off = Read-Sample $Run 'after-ten-toggles'
    $offDelta = [int] $off.handles - [int] $Baseline.handles
    Set-Gate 'companion-toggle-handles' ([Math]::Abs($offDelta) -le 3) ([ordered]@{
        repetitions = 10; baseline = $Baseline.handles; after = $off.handles; delta = $offDelta
    })
    Set-Companion $Run $true
    Start-Sleep -Seconds 11
    $on = Read-Sample $Run 'companion-listening'
    $idleDelta = [long] $on.pws - [long] $off.pws
    Set-Gate 'companion-idle-delta' ($idleDelta -le 500000 -and $on.threads -le $off.threads) ([ordered]@{
        private_working_set_delta = $idleDelta; threads_off = $off.threads; threads_on = $on.threads
    })
    $request = Get-Content -Raw -LiteralPath $WireFixture | ConvertFrom-Json
    if ($request.type -ne 'clip.create') { throw 'Use a clip.create wire fixture.' }
    $request.page.url = [uri]::new($Pages, '/dashboard.html').AbsoluteUri
    $request.cookies = @()
    for ($cycle = 1; $cycle -le $Cycles; $cycle++) {
        $request.req_id = "companion-cycle-$cycle"
        $json = $request | ConvertTo-Json -Compress -Depth 12
        $start = $clock.ElapsedMilliseconds
        $reply = & (Join-Path $PSScriptRoot 'nm-smoke.ps1') -Exe $Run.binary -Request $json
        $ackMs = $clock.ElapsedMilliseconds - $start
        if ($reply.type -ne 'clip.ack' -or $reply.req_id -ne $request.req_id) {
            throw "Clip $cycle was not acknowledged. Reply type $($reply.type), code $($reply.code)."
        }
        $null = Wait-Windows $Run 'PinletWebWidget' 1
        $null = Read-Sample $Run 'companion-open' $cycle
        $closed = Close-Widgets $Run
        $record = Measure-Close $Run $on $closed $cycle
        $record | Add-Member -NotePropertyName ack_ms -NotePropertyValue $ackMs
        $Measurements.Add($record)
        Write-Host "companion cycle $cycle/$Cycles pws=$($record.pws) threads=$($record.threads) handles=$($record.handles)"
    }
    Set-Companion $Run $false
}

function Open-Widgets($Run, [int] $Count, [string] $Class = 'PinletWebWidget') {
    $start = $clock.ElapsedMilliseconds
    Send-Message $Run.hidden 0x8014 $Count
    $windowsExpected = if ($Class -eq 'PinletWebPicker') { 1 } else { $Count }
    $null = Wait-Windows $Run $Class $windowsExpected
    return $clock.ElapsedMilliseconds - $start
}

function Close-Widgets($Run, [string] $Class = 'PinletWebWidget') {
    foreach ($window in [Pinlet.WebProbe]::Windows($Run.process.Id, $Class, $false)) {
        Send-Message $window 0x10
    }
    $null = Wait-Windows $Run $Class 0
    return $clock.ElapsedMilliseconds
}

function Enter-WebInteraction($Run) {
    $targetTimeout = [Diagnostics.Stopwatch]::StartNew()
    do {
        $window = @([Pinlet.WebProbe]::Windows($Run.process.Id, 'PinletWebWidget', $false))[0]
        $targeted = $window -and [Pinlet.WebProbe]::MoveToWidget($window)
        if ($targeted) { break }
        Start-Sleep -Milliseconds 50
    } while ($targetTimeout.Elapsed.TotalSeconds -lt 3)
    if (!$targeted) { throw 'Could not move the pointer onto the test widget. Run from an unlocked input desktop.' }
    [Pinlet.WebProbe]::ToggleInteractive()
    $timeout = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ([Pinlet.WebProbe]::Interactive($window)) { return $timeout.ElapsedMilliseconds }
        Start-Sleep -Milliseconds 18
    } while ($timeout.Elapsed.TotalSeconds -lt 3)
    throw 'The web widget did not acquire focus. Run from an unlocked input desktop.'
}

function Read-Sample($Run, [string] $Phase, [int] $Cycle = 0) {
    $p = $Run.process
    $p.Refresh()
    if ($p.HasExited) { throw "Pinlet exited before sampling. See $($Run.dir)" }
    $private = [Pinlet.WebProbe]::PrivateWorkingSet($p.Handle)
    if (!$private) {
        $counter = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess = $($p.Id)"
        if (!$counter.WorkingSetPrivate) { throw 'Private working set is unavailable.' }
        $private = [uint64] $counter.WorkingSetPrivate
    }
    $modules = @($p.Modules | Where-Object { $_.ModuleName -ieq 'EmbeddedBrowserWebView.dll' })
    $threads = $p.Threads.Count
    $handles = $p.HandleCount
    $pinletPrivate = $p.PrivateMemorySize64
    $all = @(Get-CimInstance Win32_Process -Filter "Name = 'msedgewebview2.exe'")
    $profile = Join-Path $Run.dir 'data\WebViewProfile'
    $desc = [Collections.Generic.HashSet[int]]::new()
    $null = $desc.Add($p.Id)
    do {
        $before = $desc.Count
        foreach ($wv in $all) {
            if ($desc.Contains($wv.ParentProcessId) -or $Run.tracked.Contains($wv.ProcessId) -or
                ($wv.CommandLine -and $wv.CommandLine.IndexOf($profile, [StringComparison]::OrdinalIgnoreCase) -ge 0)) {
                $null = $desc.Add($wv.ProcessId)
            }
        }
    } while ($desc.Count -gt $before)
    $null = $desc.Remove($p.Id)
    $Run.tracked.Clear()
    foreach ($idValue in $desc) { $null = $Run.tracked.Add($idValue) }
    $browser = @($all | Where-Object { $_.ParentProcessId -eq $p.Id } | ForEach-Object { [int] $_.ProcessId })
    $treePrivate = $pinletPrivate
    foreach ($child in $desc) {
        $childProcess = Get-Process -Id $child -ErrorAction SilentlyContinue
        if ($childProcess) {
            $treePrivate += $childProcess.PrivateMemorySize64
            $childProcess.Dispose()
        }
    }
    $row = [pscustomobject][ordered]@{
        elapsed_ms = $clock.ElapsedMilliseconds; case = $Run.name; phase = $Phase; cycle = $Cycle
        pid = $p.Id; pws = $private; threads = $threads; handles = $handles
        embedded_browser_module = $modules.Count -ne 0; pinlet_private_bytes = $pinletPrivate
        tree_private_bytes = $treePrivate; browser = $browser; descendants = @($desc | Sort-Object)
    }
    $samples.Add($row)
    return $row
}

function Measure-Close($Run, $Baseline, [long] $Closed, [int] $Cycle) {
    for ($second = 1; $second -le 15; $second++) {
        $remaining = $Closed + 1000 * $second - $clock.ElapsedMilliseconds
        if ($remaining -gt 0) { Start-Sleep -Milliseconds $remaining }
        $sample = Read-Sample $Run "close+$second" $Cycle
        if ($second -eq 10) { $ten = $sample }
    }
    $closedAt = $startedAt.AddMilliseconds($Closed)
    $exitMs = $null
    $logs = @(Get-ChildItem -LiteralPath (Join-Path $Run.dir 'data/logs') -File)
    if ($logs.Count) {
        foreach ($line in (Select-String -LiteralPath $logs.FullName -SimpleMatch 'BrowserProcessExited')) {
            if ($line.Line -notmatch '\bINFO\s+.*: BrowserProcessExited pid=\d+') { continue }
            $first = $line.Line.Split(' ', 2)[0]
            $logged = [DateTimeOffset]::MinValue
            if ([DateTimeOffset]::TryParse($first, [ref]$logged) -and $logged -ge $closedAt) {
                $exitMs = [Math]::Round(($logged - $closedAt).TotalMilliseconds)
                break
            }
        }
    }
    return [pscustomobject]@{
        cycle = $Cycle; zero_children = $ten.descendants.Count -eq 0
        memory = $sample.pws -le 15000000 -and $sample.pws -le $Baseline.pws + 3000000
        resources = $sample.threads -eq $Baseline.threads -and $sample.handles -le $Baseline.handles + 10
        pws = $sample.pws; delta = [long] $sample.pws - [long] $Baseline.pws
        threads = $sample.threads; handles = $sample.handles; browser_exit_ms = $exitMs
    }
}

function Set-Gate([string] $Name, [bool] $Pass, $Values) {
    $gates[$Name] = [ordered]@{ status = $(if ($Pass) { 'pass' } else { 'fail' }); values = $Values }
}

$failure = $null
$pointer = if ($Interact) { [Pinlet.WebProbe]::Pointer() }
try {
    $fixtures = switch ($Scenario) {
        'one' { @('static','ticker','breakpoint','chat','dashboard','login') }
        'idle' { '' }
        'companion-cycle' { '' }
        default { 'static' }
    }
    foreach ($fixture in $fixtures) {
        $name = if ($fixture) { $fixture } elseif ($Companion) { 'idle-companion' } else { $Scenario }
        $run = Start-Run $name $fixture
        $measurements = [Collections.Generic.List[object]]::new()
        try {
            if ($Companion) { Wait-Companion $true }
            $base = Read-Sample $run 'baseline'
            $cases.Add([ordered]@{ fixture = $fixture; baseline = $base; cycles = $measurements; run_dir = $run.dir })
            if ($Scenario -eq 'companion-cycle') {
                Measure-Companion $run $base $measurements
                continue
            }
            if (!$fixture) { continue }
            $picker = $Scenario -eq 'picker'
            $class = if ($picker) { 'PinletWebPicker' } else { 'PinletWebWidget' }
            $count = if ($picker) { 0 } elseif ($Scenario -eq 'one') { 1 } elseif ($Interact) { 2 } else { 3 }
            $repeat = if ($Scenario -in 'cycle', 'picker') { $Cycles } else { 1 }
            for ($cycle = 1; $cycle -le $repeat; $cycle++) {
                $cold = Open-Widgets $run $count $class
                Start-Sleep -Seconds 1
                $open = Read-Sample $run 'open' $cycle
                if (!$open.browser.Count) { throw "No WebView2 browser process for cycle $cycle." }
                if ($Scenario -eq 'one') {
                    foreach ($i in 2..3) {
                        Start-Sleep -Seconds 1
                        $null = Read-Sample $run 'open' $cycle
                    }
                }
                if ($Scenario -eq 'cycle' -and $cycle -eq 1) {
                    $closed = Close-Widgets $run
                    $warm = Open-Widgets $run $count
                    $reopen = Read-Sample $run 'reopen' $cycle
                    $same = $open.browser.Count -eq 1 -and $reopen.browser.Count -eq 1 -and
                        $open.browser[0] -eq $reopen.browser[0]
                    Set-Gate 'G-MEM-5' $same ([ordered]@{
                        before = $open.browser; after = $reopen.browser
                        reopen_visible_ms = $warm; after_close_ms = $reopen.elapsed_ms - $closed
                    })
                }
                if ($Scenario -eq 'soak') {
                    $until = $clock.ElapsedMilliseconds + $Hours * 3600000L
                    while ($clock.ElapsedMilliseconds -lt $until) {
                        Start-Sleep -Seconds 1
                        $null = Read-Sample $run 'soak' $cycle
                    }
                }
                $interactiveMs = if ($Interact) { Enter-WebInteraction $run }
                $closed = Close-Widgets $run $class
                $record = Measure-Close $run $base $closed $cycle
                $record | Add-Member -NotePropertyName cold_visible_ms -NotePropertyValue $cold
                if ($Interact) { $record | Add-Member -NotePropertyName interactive_ms -NotePropertyValue $interactiveMs }
                $measurements.Add($record)
                Write-Host "$name cycle $cycle/$repeat pws=$($record.pws) threads=$($record.threads) handles=$($record.handles)"
            }
        } finally {
            Stop-Run $run
        }
    }
    $bases = @($cases | ForEach-Object { $_.baseline }) + @($samples | Where-Object phase -eq 'companion-listening')
    Set-Gate 'G-IDLE' (@($bases | Where-Object { $_.pws -gt 15000000 -or $_.threads -gt 4 -or $_.embedded_browser_module -or $_.descendants.Count }).Count -eq 0) $bases
    $records = @($cases | ForEach-Object { $_.cycles } | ForEach-Object { $_ })
    if ($records.Count) {
        Set-Gate 'G-MEM-1' (@($records | Where-Object { !$_.zero_children }).Count -eq 0) $records
        Set-Gate 'G-MEM-2' (@($records | Where-Object { !$_.memory }).Count -eq 0) $records
        Set-Gate 'G-MEM-3' (@($records | Where-Object { !$_.resources }).Count -eq 0) $records
    }
    if ($Scenario -eq 'one') {
        $live = @($samples | Where-Object { $_.phase -eq 'open' })
        Set-Gate 'G-MEM-4' (@($live | Where-Object { $_.tree_private_bytes -gt 300000000 }).Count -eq 0) $live
    }
    if ($Scenario -eq 'cycle' -and $Cycles -ge 20) {
        $pws = $records | Measure-Object -Property pws -Minimum -Maximum
        $drift = $pws.Maximum - $pws.Minimum
        Set-Gate 'G-MEM-6' ($drift -le 3000000 -and @($records | Where-Object {
            !$_.zero_children -or !$_.memory -or !$_.resources
        }).Count -eq 0) ([ordered]@{ cycles = $records.Count; drift_bytes = $drift })
    }
} catch {
    $failure = $_.Exception.Message
} finally {
    $report = [ordered]@{
        scenario = $Scenario; interact = [bool]$Interact; exe_sha256 = (Get-FileHash -LiteralPath $exeFile.FullName).Hash
        baseline = @($cases | ForEach-Object { $_.baseline }); cases = $cases.ToArray()
        samples = $samples.ToArray(); gates = $gates; error = $failure
    }
    $report | ConvertTo-Json -Depth 12 | Set-Content -Encoding utf8 -LiteralPath $output
    if ($pointer) { $null = [Pinlet.WebProbe]::MovePointer($pointer[0],$pointer[1]) }
    Write-Host "Web memory evidence written to $output"
}
if ($failure) { Write-Error $failure }
if (@($gates.Values | Where-Object { $_.status -eq 'fail' }).Count) { exit 1 }
