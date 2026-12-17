<#
.SYNOPSIS
Samples a portable Pinlet Release on the signed-in Windows desktop.
.DESCRIPTION
With no scenario or output path, emits the original single idle sample. Select
scenarios by name to collect a detailed, repeatable JSON record. Seconds is the
settling time for each phase, with a separate sampling interval and count.
#>
[CmdletBinding()]
param(
    [string] $ExePath = (Join-Path $PSScriptRoot '../target/x86_64-pc-windows-msvc/release/pinlet.exe'),
    [ValidateRange(1, 2147483647)]
    [int] $Seconds = 10,
    [ValidateSet('Idle', 'OneLiveRegion', 'ThreeLiveRegions', 'ThreeLiveWindows', 'Settings', 'Splash')]
    [string[]] $Scenario = @('Idle'),
    [ValidateRange(1, 100000)]
    [int] $Samples = 8,
    [ValidateRange(50, 60000)]
    [int] $IntervalMs = 500,
    [string] $OutputPath,
    [switch] $IsolatedProbe
)

$ErrorActionPreference = 'Stop'
$exe = Get-Item -LiteralPath $ExePath
if ($exe -isnot [System.IO.FileInfo] -or $exe.Extension -ne '.exe') {
    throw "Expected a Pinlet executable at $ExePath"
}

Add-Type -AssemblyName System.Windows.Forms
if (-not ('Pinlet.MemoryProbe' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

namespace Pinlet {
    public static class MemoryProbe {
        [StructLayout(LayoutKind.Sequential)]
        private struct MemoryCountersEx2 {
            public uint Size;
            public uint PageFaultCount;
            public UIntPtr PeakWorkingSet;
            public UIntPtr WorkingSet;
            public UIntPtr QuotaPeakPagedPoolUsage;
            public UIntPtr QuotaPagedPoolUsage;
            public UIntPtr QuotaPeakNonPagedPoolUsage;
            public UIntPtr QuotaNonPagedPoolUsage;
            public UIntPtr PagefileUsage;
            public UIntPtr PeakPagefileUsage;
            public UIntPtr PrivateUsage;
            public UIntPtr PrivateWorkingSet;
            public ulong SharedCommitUsage;
        }

        [DllImport("kernel32.dll", EntryPoint = "K32GetProcessMemoryInfo")]
        private static extern bool GetProcessMemoryInfo(
            IntPtr process, ref MemoryCountersEx2 counters, uint size);

        [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern IntPtr FindWindowExW(
            IntPtr parent, IntPtr after, string className, string title);

        [DllImport("user32.dll")]
        private static extern uint GetWindowThreadProcessId(IntPtr window, out uint processId);

        [DllImport("user32.dll", ExactSpelling = true, SetLastError = true)]
        public static extern bool PostMessageW(
            IntPtr window, uint message, UIntPtr wParam, IntPtr lParam);

        [DllImport("user32.dll")]
        public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);

        [DllImport("user32.dll")]
        public static extern uint GetDpiForWindow(IntPtr window);

        [DllImport("user32.dll")]
        public static extern bool IsWindowVisible(IntPtr window);

        [DllImport("user32.dll")]
        public static extern uint GetGuiResources(IntPtr process, uint flags);

        public static bool TryReadWorkingSets(IntPtr process, out ulong privateSet, out ulong workingSet) {
            var counters = new MemoryCountersEx2();
            counters.Size = (uint)Marshal.SizeOf(typeof(MemoryCountersEx2));
            bool ok = GetProcessMemoryInfo(process, ref counters, counters.Size);
            privateSet = counters.PrivateWorkingSet.ToUInt64();
            workingSet = counters.WorkingSet.ToUInt64();
            return ok && privateSet > 0 && workingSet >= privateSet;
        }

        public static IntPtr FindWindow(int childId, string className, string title, bool messageOnly) {
            IntPtr parent = messageOnly ? new IntPtr(-3) : IntPtr.Zero;
            IntPtr window = IntPtr.Zero;
            while ((window = FindWindowExW(parent, window, className, title)) != IntPtr.Zero) {
                uint owner;
                if (GetWindowThreadProcessId(window, out owner) != 0 &&
                    (childId == 0 || owner == (uint)childId)) return window;
            }
            return IntPtr.Zero;
        }
    }
}
'@
}

$instanceName = 'Local\Pinlet.SingleInstance'
$hiddenClass = 'PinletHiddenWnd'
if ($IsolatedProbe) {
    $instanceName = 'Local\Pinlet.M8Bench.SingleInstance'
    $hiddenClass = 'PinletM8BenchHiddenWnd'
    $bytes = [Text.Encoding]::GetEncoding(28591)
    $literal = $bytes.GetString([Text.Encoding]::Unicode.GetBytes($instanceName))
    if (!$bytes.GetString([IO.File]::ReadAllBytes($exe.FullName)).Contains($literal)) {
        throw '-IsolatedProbe requires the Release build with the M8 benchmark instance name.'
    }
}

$existing = $null
if ([Threading.Mutex]::TryOpenExisting($instanceName, [ref]$existing)) {
    $existing.Dispose()
    throw 'Pinlet is already running for this instance name. Use the isolated benchmark build for a separate session.'
}
if ([Pinlet.MemoryProbe]::FindWindow(0, $hiddenClass, [NullString]::Value, $true) -ne [IntPtr]::Zero) {
    throw 'A Pinlet message window already exists for this instance name.'
}

function Find-ProbeWindow($Probe, [string] $Class, [string] $Title = '', [bool] $MessageOnly = $false) {
    $caption = if ($Title.Length) { $Title } else { [NullString]::Value }
    $window = [Pinlet.MemoryProbe]::FindWindow($Probe.Process.Id, $Class, $caption, $MessageOnly)
    if ($window -ne [IntPtr]::Zero) { $window }
}

function Send-ProbeMessage([IntPtr] $Window, [uint32] $Message) {
    if (![Pinlet.MemoryProbe]::PostMessageW($Window, $Message, [UIntPtr]::Zero, [IntPtr]::Zero)) {
        $code = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        throw "Could not send message $Message to the benchmark window (Win32 error $code)."
    }
}

function Wait-Until($Probe, [string] $Label, [scriptblock] $Condition) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        [Windows.Forms.Application]::DoEvents()
        if ($Probe.Process.HasExited) { throw "Pinlet exited while waiting for $Label." }
        $result = & $Condition
        if ($result) { return $result }
        Start-Sleep -Milliseconds 15
    } while ($clock.ElapsedMilliseconds -lt 20000)
    throw "Timed out waiting for $Label. See $($Probe.Directory)."
}

function Wait-WithMessages([double] $Milliseconds) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    while ($clock.Elapsed.TotalMilliseconds -lt $Milliseconds) {
        [Windows.Forms.Application]::DoEvents()
        $remaining = $Milliseconds - $clock.Elapsed.TotalMilliseconds
        Start-Sleep -Milliseconds ([int][Math]::Max(1, [Math]::Min(30, $remaining)))
    }
}

function Read-Counters($Probe, [long] $ElapsedMs) {
    $process = $Probe.Process
    $process.Refresh()
    if ($process.HasExited) { throw "Pinlet exited before sampling. See $($Probe.Directory)." }
    [uint64] $privateSet = 0
    [uint64] $workingSet = 0
    $counterSource = 'PROCESS_MEMORY_COUNTERS_EX2'
    if (![Pinlet.MemoryProbe]::TryReadWorkingSets($process.Handle, [ref]$privateSet, [ref]$workingSet)) {
        # Older supported Windows 10 builds expose the counter via PerfProc.
        $counter = Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Process -Filter "IDProcess = $($process.Id)"
        if ($null -eq $counter -or $null -eq $counter.WorkingSetPrivate -or $null -eq $counter.WorkingSet) {
            throw "Private working set counters are unavailable for Pinlet PID $($process.Id)."
        }
        $privateSet = [uint64] $counter.WorkingSetPrivate
        $workingSet = [uint64] $counter.WorkingSet
        if ($workingSet -eq 0 -or $privateSet -gt $workingSet) {
            throw "Windows returned inconsistent working set counters for Pinlet PID $($process.Id)."
        }
        $counterSource = 'PerfProc'
    }

    [pscustomobject][ordered] @{
        ElapsedMilliseconds = $ElapsedMs
        PrivateWorkingSet = $privateSet
        WorkingSet = $workingSet
        PrivateBytes = $process.PrivateMemorySize64
        Threads = $process.Threads.Count
        Handles = $process.HandleCount
        UserObjects = [Pinlet.MemoryProbe]::GetGuiResources($process.Handle, 1)
        GdiObjects = [Pinlet.MemoryProbe]::GetGuiResources($process.Handle, 0)
        TotalCpuMilliseconds = [Math]::Round($process.TotalProcessorTime.TotalMilliseconds, 3)
        Source = $counterSource
    }
}

function Measure-Phase($Probe, [int] $Count, [int] $Interval, [IntPtr] $WhileVisible = [IntPtr]::Zero) {
    $readings = [Collections.Generic.List[object]]::new()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    for ($index = 0; $index -lt $Count; $index++) {
        if ($index) { Wait-WithMessages $Interval }
        if ($WhileVisible -ne [IntPtr]::Zero -and ![Pinlet.MemoryProbe]::IsWindowVisible($WhileVisible)) { break }
        $readings.Add((Read-Counters $Probe $clock.ElapsedMilliseconds))
    }
    if (!$readings.Count) { throw "No valid readings were available for $($Probe.Directory)." }
    [ordered]@{
        PeakPrivateWorkingSet = ($readings | Measure-Object -Property PrivateWorkingSet -Maximum).Maximum
        PeakThreads = ($readings | Measure-Object -Property Threads -Maximum).Maximum
        CpuDeltaMilliseconds = [Math]::Round($readings[-1].TotalCpuMilliseconds - $readings[0].TotalCpuMilliseconds, 3)
        Samples = $readings.ToArray()
    }
}

function New-LiveFixture([int] $Index, $Desktop, [bool] $WindowCapture, $Forms) {
    $form = [Windows.Forms.Form]::new()
    $Forms.Add($form)
    $form.Text = 'Pinlet benchmark source ' + [guid]::NewGuid().ToString('N')
    $form.AutoScaleMode = 'None'
    $form.StartPosition = 'Manual'
    $form.Size = [Drawing.Size]::new(900, 600)
    $x = $Desktop.Left + [Math]::Min(12 + 220 * $Index, $Desktop.Width - 920)
    $y = $Desktop.Top + [Math]::Min(12 + 90 * $Index, $Desktop.Height - 620)
    $form.Location = [Drawing.Point]::new($x, $y)
    $form.BackColor = [Drawing.Color]::RoyalBlue
    $form.Show()
    $form.Refresh()
    $area = [ordered]@{x = $x + 36; y = $y + 72; w = 800; h = 500}
    $mode = if ($WindowCapture) {
        [ordered]@{
            kind = 'window'
            title_hint = $form.Text
            crop = [ordered]@{x = 36; y = 72; w = 800; h = 500}
            fallback_region = $area
        }
    } else {
        [ordered]@{kind = 'screen_region'; rect = $area}
    }
    [ordered]@{
        id = $Index + 1
        title = "Pinlet benchmark widget $($Index + 1)"
        mode = $mode
        frame = [ordered]@{
            x = $Desktop.Left + [Math]::Min(30 + 380 * $Index, $Desktop.Width - 800)
            y = $Desktop.Bottom - 545
            w = 800
            h = 500
        }
        source_size = [ordered]@{w = 800; h = 500}
        opacity = 1.0
        always_on_top = $true
        interaction = 'Normal'
        lock_aspect = $true
        refresh = [ordered]@{fps = 10}
        visible = $true
        created_at_unix_ms = 0
    }
}

function Start-Probe([string] $Name, [object[]] $Widgets) {
    $directory = (New-Item -ItemType Directory -Path (Join-Path $fixtureRoot $Name)).FullName
    $data = (New-Item -ItemType Directory -Path (Join-Path $directory 'data')).FullName
    $program = Join-Path $directory 'pinlet.exe'
    Copy-Item -LiteralPath $exe.FullName -Destination $program
    New-Item -ItemType File -Path (Join-Path $directory 'pinlet.portable') | Out-Null
    $restore = if ($Widgets.Count) { 'true' } else { 'false' }
    $splash = if ($Name -eq 'Splash') { 'true' } else { 'false' }
    [IO.File]::WriteAllText((Join-Path $data 'config.toml'), @"
schema_version = 1
[general]
restore_widgets_on_start = $restore
show_splash = $splash
[hotkeys]
begin_selection = "Ctrl+Alt+Shift+F9"
toggle_click_through_all = "Ctrl+Alt+Shift+F10"
toggle_visibility_all = "Ctrl+Alt+Shift+F11"
[widget]
on_source_closed = "close"
[appearance]
reduce_motion = "never"
"@)
    if ($Widgets.Count) {
        $state = [ordered]@{ schema_version = 1; widgets = $Widgets }
        [IO.File]::WriteAllText((Join-Path $data 'state.json'), ($state | ConvertTo-Json -Depth 8))
    }
    $stderr = Join-Path $directory 'stderr.log'
    $arguments = @('--log-level', 'info')
    if ($Name -ne 'Splash') { $arguments += '--no-splash' }
    $start = @{
        FilePath = $program
        WorkingDirectory = $directory
        ArgumentList = $arguments
        WindowStyle = 'Hidden'
        RedirectStandardError = $stderr
        PassThru = $true
    }
    [pscustomobject]@{ Process = (Start-Process @start); Directory = $directory; Stderr = $stderr }
}

function Stop-Probe($Probe) {
    $process = $Probe.Process
    try {
        if (!$process.HasExited) {
            $window = Find-ProbeWindow $Probe $hiddenClass '' $true
            $posted = $window -and [Pinlet.MemoryProbe]::PostMessageW($window, 0x10, [UIntPtr]::Zero, [IntPtr]::Zero)
            if ((!$posted -or !$process.WaitForExit(5000)) -and !$process.HasExited) {
                $process.Kill()
                $process.WaitForExit()
                throw "The benchmark process did not quit cleanly. See $($Probe.Directory)."
            }
        }
        if ($process.ExitCode -ne 0) { throw "Pinlet exited with code $($process.ExitCode)." }
    } finally {
        $process.Dispose()
    }
}

function Measure-Scenario([string] $Name, $Desktop) {
    $widgetCount = if ($Name -eq 'OneLiveRegion') { 1 } elseif ($Name -like 'ThreeLive*') { 3 } else { 0 }
    $wgc = $Name -eq 'ThreeLiveWindows'
    $forms = [Collections.Generic.List[Windows.Forms.Form]]::new()
    $timer = $null
    $probe = $null
    try {
        if ($widgetCount -and ($Desktop.Width -lt 1000 -or $Desktop.Height -lt 680)) {
            throw 'The live benchmark requires a primary display large enough for an 800-by-500 crop.'
        }
        $widgets = @(for ($i = 0; $i -lt $widgetCount; $i++) { New-LiveFixture $i $Desktop $wgc $forms })
        if ($widgetCount) {
            $timer = [Windows.Forms.Timer]::new()
            $timer.Interval = 250
            $timer.Add_Tick({
                foreach ($form in $forms) {
                    $form.BackColor = if ($form.BackColor -eq [Drawing.Color]::RoyalBlue) { [Drawing.Color]::SeaGreen } else { [Drawing.Color]::RoyalBlue }
                }
            }.GetNewClosure())
            $timer.Start()
        }
        $probe = Start-Probe $Name $widgets
        if ($Name -eq 'Splash') {
            $splash = Wait-Until $probe 'the visible splash' {
                $window = Find-ProbeWindow $probe 'PinletSplash'
                if ($window -and [Pinlet.MemoryProbe]::IsWindowVisible($window)) { $window }
            }
            return (Measure-Phase $probe 30 75 $splash)
        }
        $hidden = Wait-Until $probe 'the message window' { Find-ProbeWindow $probe $hiddenClass '' $true }
        foreach ($widget in $widgets) {
            Wait-Until $probe $widget.title { Find-ProbeWindow $probe 'PinletWidget' $widget.title } | Out-Null
        }
        Wait-WithMessages ($Seconds * 1000.0)
        $phase = Measure-Phase $probe $sampleCount $IntervalMs
        $phase.Dpi = [Pinlet.MemoryProbe]::GetDpiForWindow($hidden)
        foreach ($widget in $widgets) {
            $window = Find-ProbeWindow $probe 'PinletWidget' $widget.title
            if (!$window -or ![Pinlet.MemoryProbe]::IsWindowVisible($window)) {
                throw "The benchmark widget stopped being visible during sampling: $($widget.title)."
            }
        }
        if ($Name -eq 'Settings') {
            Send-ProbeMessage $hidden 0x8004
            $settings = Wait-Until $probe 'settings to open' {
                $window = Find-ProbeWindow $probe 'PinletSettings'
                if ($window -and [Pinlet.MemoryProbe]::IsWindowVisible($window)) { $window }
            }
            $opened = Measure-Phase $probe $sampleCount ([Math]::Min($IntervalMs, 125)) $settings
            if ($opened.Samples.Count -ne $sampleCount) { throw 'Settings closed before all open-window samples were collected.' }
            $settings = Find-ProbeWindow $probe 'PinletSettings'
            if ($settings) {
                try { Send-ProbeMessage $settings 0x10 } catch {
                    if (Find-ProbeWindow $probe 'PinletSettings') { throw }
                }
            }
            Wait-Until $probe 'settings to close' { !(Find-ProbeWindow $probe 'PinletSettings') } | Out-Null
            Wait-WithMessages ($Seconds * 1000.0)
            return [ordered]@{ Before = $phase; Open = $opened; AfterClose = (Measure-Phase $probe $sampleCount $IntervalMs) }
        }
        if ($wgc) {
            $timer.Stop()
            for ($i = 0; $i -lt $forms.Count; $i++) {
                $forms[$i].Close()
                $title = $widgets[$i].title
                Wait-Until $probe "$title to follow its WGC source closing" { !(Find-ProbeWindow $probe 'PinletWidget' $title) } | Out-Null
            }
            $phase.BackendEvidence = 'Three widgets followed their individual WGC sources closing'
        } elseif ($widgetCount) {
            $gdi = $env:PINLET_FORCE_GDI -eq '1' -or
                (Select-String -LiteralPath $probe.Stderr -SimpleMatch 'using GDI polling' -Quiet)
            $phase.BackendEvidence = if ($gdi) { 'GDI reported' } else { 'Auto with no GDI diagnostic' }
        }
        return $phase
    } finally {
        try {
            if ($probe) { Stop-Probe $probe }
        } finally {
            if ($timer) { $timer.Dispose() }
            foreach ($form in $forms) { $form.Dispose() }
        }
    }
}

$legacy = !$PSBoundParameters.ContainsKey('Scenario') -and !$OutputPath
$sampleCount = if ($legacy) { 1 } else { $Samples }
$fixtureRoot = (New-Item -ItemType Directory -Path (
    Join-Path $PSScriptRoot ("../target/pinlet-perf/" + [guid]::NewGuid().ToString('N'))
) -Force).FullName
Write-Verbose "Portable fixtures are in $fixtureRoot"
$previousDpi = [Pinlet.MemoryProbe]::SetThreadDpiAwarenessContext([IntPtr](-4))
if ($previousDpi -eq [IntPtr]::Zero) { throw 'Cannot benchmark physical pixels without Per-Monitor V2 awareness.' }
try {
    $desktop = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $report = [ordered]@{
        SchemaVersion = 1
        MeasuredAtUtc = [DateTime]::UtcNow.ToString('o')
        WindowsBuild = [Environment]::OSVersion.Version.Build
        PrimaryWidth = $desktop.Width
        PrimaryHeight = $desktop.Height
        MonitorCount = [Windows.Forms.Screen]::AllScreens.Count
        ExecutableBytes = $exe.Length
        ExecutableSha256 = (Get-FileHash -LiteralPath $exe.FullName).Hash
        IsolatedProbe = [bool]$IsolatedProbe
        SettleSeconds = $Seconds
        IntervalMilliseconds = $IntervalMs
        LiveCrop = [ordered]@{Width = 800; Height = 500; Fps = 10; FixtureChangesPerSecond = 4}
        Scenarios = [ordered]@{}
    }
    foreach ($name in $Scenario | Select-Object -Unique) {
        Write-Verbose "Measuring $name"
        $report.Scenarios[$name] = Measure-Scenario $name $desktop
        [IO.File]::WriteAllText((Join-Path $fixtureRoot 'progress.json'), ($report | ConvertTo-Json -Depth 8))
    }
} finally {
    $null = [Pinlet.MemoryProbe]::SetThreadDpiAwarenessContext($previousDpi)
}

if ($legacy) {
    $sample = $report.Scenarios.Idle.Samples[0]
    [ordered]@{
        PrivateWorkingSet = $sample.PrivateWorkingSet
        WorkingSet = $sample.WorkingSet
        Threads = $sample.Threads
        Handles = $sample.Handles
    } | ConvertTo-Json
} else {
    $json = $report | ConvertTo-Json -Depth 8
    if ($OutputPath) {
        $destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath)
        $null = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination))
        [IO.File]::WriteAllText($destination, $json + [Environment]::NewLine)
    }
    $json
}
