# Reze vs Obsidian on Windows: same notes, same window size, fresh profiles.
#
# Must run inside the signed-in desktop session (not over SSH's session 0), for
# example through a scheduled task with /it (see run_windows.sh). It starts and
# stops only the two apps given, and only scrolls inside their windows: run it
# on a machine or VM nobody else is using.
#
# Per run: window_ms, first_paint_ms, ready_ms (screen captures), idle CPU and
# context switches, private working set ("Memory" in Task Manager), working set
# and commit summed over every process of the app, then CPU while the wheel
# scrolls ten notches a second.
param(
    [Parameter(Mandatory)] [string] $Reze,
    [Parameter(Mandatory)] [string] $Obsidian,
    [Parameter(Mandatory)] [string] $Notes,
    [Parameter(Mandatory)] [string] $Out,
    [string] $Work = "$env:TEMP\reze-bench-work",
    [int] $Runs = 5,
    [string] $Commit = '',
    [string] $Label = ''
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
public static class Bench {
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern uint GetDpiForSystem();
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int data, IntPtr extra);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    delegate bool EnumProc(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr p);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    // The first visible window of at least 400x300 owned by one of the processes.
    public static long[] Window(int[] pids) {
        var own = new HashSet<uint>();
        foreach (var p in pids) own.Add((uint)p);
        long[] found = null;
        EnumWindows((h, p) => {
            uint pid; GetWindowThreadProcessId(h, out pid);
            RECT r;
            if (own.Contains(pid) && IsWindowVisible(h) && GetWindowRect(h, out r) && r.R - r.L >= 400 && r.B - r.T >= 300) {
                found = new long[] { h.ToInt64(), r.L, r.T, r.R - r.L, r.B - r.T };
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    // Every second pixel of every second row of the screen.
    public static int[] Capture(int w, int h) {
        using (var bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb)) {
            using (var g = Graphics.FromImage(bmp)) g.CopyFromScreen(0, 0, 0, 0, bmp.Size);
            var data = bmp.LockBits(new Rectangle(0, 0, w, h), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            var row = new int[w];
            var small = new int[(w / 2) * (h / 2)];
            for (int y = 0; y < h / 2; y++) {
                Marshal.Copy(IntPtr.Add(data.Scan0, 2 * y * data.Stride), row, 0, w);
                for (int x = 0; x < w / 2; x++) small[y * (w / 2) + x] = row[2 * x];
            }
            bmp.UnlockBits(data);
            return small;
        }
    }
    public static double Changed(int[] a, int[] b) {
        int n = 0;
        for (int i = 0; i < a.Length; i++) {
            int p = a[i], q = b[i];
            if (Math.Abs((p & 255) - (q & 255)) > 8 || Math.Abs(((p >> 8) & 255) - ((q >> 8) & 255)) > 8 ||
                Math.Abs(((p >> 16) & 255) - ((q >> 16) & 255)) > 8) n++;
        }
        return (double)n / a.Length;
    }
}
'@
[void][Bench]::SetProcessDpiAwarenessContext([IntPtr](-4))
$screen = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$W = $screen.Width; $H = $screen.Height
$dpi = [Bench]::GetDpiForSystem()
# Reze opens maximized when 1440x920 (logical) does not fit; Obsidian is then asked to as well.
$maximize = ($W * 96 / $dpi -lt 1500) -or ($H * 96 / $dpi -lt 1010)
$cores = [Environment]::ProcessorCount
$utf8 = New-Object System.Text.UTF8Encoding $false
function WriteText($path, $text) { [IO.File]::WriteAllText($path, $text, $utf8) }
$exes = @{ reze = $Reze; obsidian = $Obsidian }

function AppProcs($app) {
    $exe = $exes[$app]
    $name = [IO.Path]::GetFileNameWithoutExtension($exe)
    # The engine and other helpers live beside the app.
    $dir = [IO.Path]::GetDirectoryName($exe) + '\'
    @(Get-Process -ErrorAction SilentlyContinue | Where-Object {
        $_.ProcessName -eq $name -or ($_.Path -and $_.Path.StartsWith($dir, 'OrdinalIgnoreCase')) })
}
function StopApp($app) {
    for ($i = 0; $i -lt 50; $i++) {
        $p = AppProcs $app
        if (-not $p) { return }
        $p | Stop-Process -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 200
    }
    throw "$app did not stop"
}
function Prepare($app, $note) {
    $dir = Join-Path $Work $app
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    $vault = Join-Path $dir 'notes'
    New-Item -ItemType Directory -Force $vault | Out-Null
    Copy-Item (Join-Path $Notes $note) $vault
    if (Test-Path (Join-Path $Notes 'assets')) { Copy-Item -Recurse (Join-Path $Notes 'assets') $vault }
    $file = Join-Path $vault $note
    if ($app -eq 'reze') {
        $cfg = Join-Path $dir 'config'
        New-Item -ItemType Directory $cfg | Out-Null
        $now = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds()
        WriteText "$cfg\settings.json" (@{ gpuiMode = 'read'; startup = 'new'; updateLastCheck = $now } | ConvertTo-Json)
        $env:REZE_CONFIG_DIR = $cfg
        $env:SUPERMD_NO_DESKTOP_INTEGRATION = '1'
        return @("`"$file`"")
    }
    $data = Join-Path $dir 'userdata'
    New-Item -ItemType Directory $data, "$vault\.obsidian" | Out-Null
    $id = 'smdbench0000000'
    $ts = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    WriteText "$data\obsidian.json" (@{ vaults = @{ $id = @{ path = $vault; ts = $ts; open = $true } }; updateDisabled = $true } | ConvertTo-Json -Depth 5)
    $x = [int](($W - 1440) / 2); $y = [int](($H - 920) / 2)
    WriteText "$data\$id.json" (@{ x = $x; y = $y; width = 1440; height = 920; isMaximized = $maximize; devTools = $false; zoom = 0 } | ConvertTo-Json)
    $leaf = @{ id = 'l'; type = 'leaf'; state = @{ type = 'markdown'; state = @{ file = $note; mode = 'preview'; source = $false } } }
    $workspace = @{ main = @{ id = 'm'; type = 'split'; direction = 'vertical'; children = @(@{ id = 't'; type = 'tabs'; children = @($leaf) }) }; active = 'l'; lastOpenFiles = @($note) }
    WriteText "$vault\.obsidian\workspace.json" ($workspace | ConvertTo-Json -Depth 12)
    return @("--user-data-dir=`"$data`"")
}
function Cpu($procs) {
    $total = 0.0
    foreach ($p in $procs) { try { $p.Refresh(); $total += $p.TotalProcessorTime.TotalSeconds } catch {} }
    $total
}
function Switches($procs) {
    $ids = @{}; foreach ($p in $procs) { $ids[[uint32]$p.Id] = $true }
    $sum = 0L
    foreach ($t in Get-CimInstance Win32_PerfRawData_PerfProc_Thread) {
        if ($ids.ContainsKey([uint32]$t.IDProcess) -and $t.Name -notlike '_Total*') { $sum += $t.ContextSwitchesPersec }
    }
    $sum
}
function Memory($procs) {
    $ids = @{}; foreach ($p in $procs) { $ids[[uint32]$p.Id] = $true }
    $private = 0L; $ws = 0L; $commit = 0L
    foreach ($c in Get-CimInstance Win32_PerfRawData_PerfProc_Process) {
        if ($ids.ContainsKey([uint32]$c.IDProcess)) { $private += $c.WorkingSetPrivate; $ws += $c.WorkingSet; $commit += $c.PrivateBytes }
    }
    @{ private_ws_mb = [math]::Round($private / 1MB, 1); ws_mb = [math]::Round($ws / 1MB, 1); commit_mb = [math]::Round($commit / 1MB, 1) }
}
# Graphics memory of the app's processes (Windows' own GPU counters), MB.
function GpuMemory($procs) {
    $dedicated = 0L; $shared = 0L; $luids = @{}
    foreach ($c in Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUProcessMemory -ErrorAction SilentlyContinue) {
        if ($c.Name -match '^pid_(\d+)_luid_(0x\w+_0x\w+)' -and $procs.Id -contains [int]$Matches[1]) {
            $dedicated += $c.DedicatedUsage; $shared += $c.SharedUsage
            if ($c.DedicatedUsage + $c.SharedUsage -gt 0) { $luids[$Matches[2]] = $true }
        }
    }
    @{ gpu_mb = [math]::Round(($dedicated + $shared) / 1MB, 1); dedicated_mb = [math]::Round($dedicated / 1MB, 1)
       shared_mb = [math]::Round($shared / 1MB, 1); adapters = @($luids.Keys) }
}
# Seconds of GPU engine time used so far by the app's processes.
function GpuSeconds($procs) {
    $sum = 0L
    foreach ($c in Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -ErrorAction SilentlyContinue) {
        if ($c.Name -match '^pid_(\d+)_' -and $procs.Id -contains [int]$Matches[1]) { $sum += $c.RunningTime }
    }
    $sum / 1e7
}
function BusyPct { [math]::Round((Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'").PercentProcessorTime, 1) }
function WaitQuiet {
    for ($i = 0; $i -lt 60; $i++) {
        $busy = BusyPct
        if ($busy -le 15) { return $busy }
        Start-Sleep 5
    }
    BusyPct
}

function RunOnce($app, $note, $shot) {
    StopApp reze; StopApp obsidian
    $busy = WaitQuiet
    $arguments = Prepare $app $note
    Start-Sleep -Milliseconds 800
    $baseline = [Bench]::Capture($W, $H)
    $prev = $baseline
    $clock = [Diagnostics.Stopwatch]::StartNew()
    Start-Process -FilePath $exes[$app] -ArgumentList $arguments -WorkingDirectory $Work | Out-Null
    $window = $null; $tWindow = $null; $tPaint = $null; $tChange = $null; $frames = 0
    while ($true) {
        if ($clock.Elapsed.TotalSeconds -gt 90) { throw "$app not ready in 90 s (window $tWindow, paint $tPaint)" }
        $frame = [Bench]::Capture($W, $H)
        $ts = $clock.Elapsed.TotalMilliseconds
        $frames++
        if (-not $window) {
            $procs = AppProcs $app
            if ($procs) { $window = [Bench]::Window([int[]]@($procs.Id)); if ($window) { $tWindow = $clock.Elapsed.TotalMilliseconds } }
        }
        if ($null -eq $tPaint -and [Bench]::Changed($frame, $baseline) -ge 0.01) { $tPaint = $ts }
        if ([Bench]::Changed($frame, $prev) -ge 0.002) { $tChange = $ts }
        $prev = $frame
        if ($window -and $null -ne $tPaint -and $ts - $tChange -ge 3000) { break }
        Start-Sleep -Milliseconds 15
    }
    $interval = $clock.Elapsed.TotalMilliseconds / $frames
    Start-Sleep 10
    $procs = AppProcs $app
    $window = [Bench]::Window([int[]]@($procs.Id))
    $s0 = Switches $procs; $c0 = Cpu $procs; $t0 = $clock.Elapsed.TotalSeconds
    Start-Sleep 30
    $c1 = Cpu $procs; $s1 = Switches $procs; $t1 = $clock.Elapsed.TotalSeconds
    if (-not (AppProcs $app)) { throw "$app exited while idle" }
    $mem = Memory $procs
    $gpu = GpuMemory $procs
    if ($shot) {
        $bmp = New-Object System.Drawing.Bitmap $W, $H
        [System.Drawing.Graphics]::FromImage($bmp).CopyFromScreen(0, 0, 0, 0, $bmp.Size)
        $bmp.Save($shot); $bmp.Dispose()
    }
    [Bench]::SetCursorPos([int]($window[1] + $window[3] / 2), [int]($window[2] + $window[4] / 2)) | Out-Null
    Start-Sleep -Milliseconds 500
    $before = [Bench]::Capture($W, $H)
    $procs = AppProcs $app
    $g2 = GpuSeconds $procs
    $c2 = Cpu $procs; $sw = [Diagnostics.Stopwatch]::StartNew()
    $sent = 0
    while ($sw.Elapsed.TotalSeconds -lt 10) {
        [Bench]::mouse_event(0x0800, 0, 0, -120, [IntPtr]::Zero)
        $sent++
        $wait = [int]($sent * 100 - $sw.Elapsed.TotalMilliseconds)
        if ($wait -gt 0) { Start-Sleep -Milliseconds $wait }
    }
    $c3 = Cpu $procs; $span = $sw.Elapsed.TotalSeconds
    $g3 = GpuSeconds $procs; $gpuSpan = $sw.Elapsed.TotalSeconds
    $moved = [Bench]::Changed($before, [Bench]::Capture($W, $H))
    if ($moved -lt 0.05 -and (Get-Item (Join-Path $Notes $note)).Length -gt 20000) { throw "$app did not scroll ($moved)" }
    $after = Memory $procs
    $gpuAfter = GpuMemory $procs
    $count = @($procs).Count
    $names = @($procs | ForEach-Object ProcessName)
    StopApp $app
    [ordered]@{
        started_at = (Get-Date -Format 'HH:mm:ss'); busy_before_pct = $busy
        window_ms = [math]::Round($tWindow); first_paint_ms = [math]::Round($tPaint); ready_ms = [math]::Round($tChange)
        capture_interval_ms = [math]::Round($interval)
        # Percentages of one core.
        idle_cpu_pct = [math]::Round(100 * ($c1 - $c0) / ($t1 - $t0), 2)
        idle_wakeups_s = [math]::Round(($s1 - $s0) / ($t1 - $t0), 1)
        private_ws_mb = $mem.private_ws_mb; ws_mb = $mem.ws_mb; commit_mb = $mem.commit_mb
        scroll_cpu_pct = [math]::Round(100 * ($c3 - $c2) / $span, 1); scroll_notches = $sent
        gpu_mb = $gpu.gpu_mb; gpu_dedicated_mb = $gpu.dedicated_mb; gpu_shared_mb = $gpu.shared_mb; gpu_adapters = $gpu.adapters
        gpu_after_scroll_mb = $gpuAfter.gpu_mb; scroll_gpu_pct = [math]::Round(100 * ($g3 - $g2) / $gpuSpan, 1)
        scroll_changed_frac = [math]::Round($moved, 3); private_ws_after_scroll_mb = $after.private_ws_mb
        process_count = $count; processes = $names; window = @($window[1], $window[2], $window[3], $window[4])
    }
}
function Try3($app, $note, $shot) {
    for ($i = 0; $i -lt 3; $i++) {
        try { return RunOnce $app $note $shot } catch { "invalid run: $_" | Write-Host; StopApp $app; Start-Sleep 5 }
    }
    throw "$app $note failed three times"
}

New-Item -ItemType Directory -Force $Work | Out-Null
$os = Get-CimInstance Win32_OperatingSystem
$result = [ordered]@{
    label = $Label; commit = $Commit
    system = [ordered]@{
        os = "$($os.Caption) $($os.Version)"; arch = $env:PROCESSOR_ARCHITECTURE; cores = $cores
        ram_gb = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1); screen = "${W}x$H"
        video = @(Get-CimInstance Win32_VideoController | ForEach-Object Name)
        dpi = $dpi
        refresh_hz = @(Get-CimInstance Win32_VideoController | ForEach-Object CurrentRefreshRate)
        note = 'Virtual machine on an Apple silicon Mac mini; GPU passed through by UTM (virtio, viogpu3d)'
    }
    versions = [ordered]@{
        reze = (Get-Item $Reze).VersionInfo.ProductVersion
        obsidian = (Get-Item $Obsidian).VersionInfo.ProductVersion
    }
    settings = [ordered]@{ runs = $Runs; idle_s = 30; settle_s = 3; scroll_s = 10; scroll_hz = 10 }
    started = (Get-Date -Format o)
    results = [ordered]@{}
}
foreach ($label_ in 'small', 'medium', 'large') {
    $note = "$label_.md"
    foreach ($app in 'reze', 'obsidian') { Write-Host "warm-up $app $label_"; $null = Try3 $app $note $null }
    $rows = @{ reze = @(); obsidian = @() }
    for ($i = 0; $i -lt $Runs; $i++) {
        $order = if ($i % 2 -eq 0) { 'reze', 'obsidian' } else { 'obsidian', 'reze' }
        foreach ($app in $order) {
            $shot = if ($i -eq 0) { Join-Path $Work "$app-$label_.png" } else { $null }
            $row = Try3 $app $note $shot
            Write-Host "$label_ run $($i + 1) $app $($row | ConvertTo-Json -Compress)"
            $rows[$app] += $row
        }
    }
    $result.results[$label_] = [ordered]@{ reze = @{ runs = $rows.reze }; obsidian = @{ runs = $rows.obsidian } }
    WriteText $Out ($result | ConvertTo-Json -Depth 12)
}
$result['finished'] = (Get-Date -Format o)
WriteText $Out ($result | ConvertTo-Json -Depth 12)
Write-Host DONE
