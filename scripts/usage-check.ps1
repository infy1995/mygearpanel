# Measures what the app uses while nobody uses it: private memory, context
# switches of all its threads (each is a wakeup), CPU time and threads, with its
# window hidden, open and hidden again (CONTRIBUTING.md, "Stay light"). Exits
# with 1 if the hidden window costs more than the limits below.
#
# It runs one copy of the release build with simulated mice, so no device is
# touched, and refuses to start while another MyGearPanel runs. Its window opens
# in front of the others and takes the keyboard focus. CI does not run this: its
# machines have no graphics card, so the driver whose threads matter is missing.
#
# Usage (from PowerShell 5.1 or 7, in the repository):
#   cargo build --release --locked -p mygearpanel-app
#   .\scripts\usage-check.ps1                about 40 seconds
#   .\scripts\usage-check.ps1 -Rounds 20     opens and closes the window 20 times
#                                            before the last value: shows a leak.
#                                            The NVIDIA driver itself keeps about
#                                            0.2 MiB of each round
#   .\scripts\usage-check.ps1 -Minimize      minimizes the window, not closes it
#   .\scripts\usage-check.ps1 -NoLimits      only prints
#   .\scripts\usage-check.ps1 -Exe <path>    another build
#
# Exit code: 0 within the limits, 1 over them, 2 not measured.
param(
    [string]$Exe,
    [int]$Seconds = 8,
    [int]$Rounds = 1,
    [switch]$Minimize,
    [switch]$NoLimits
)
$ErrorActionPreference = 'Stop'
if (-not $Exe) {
    $Exe = Join-Path (Split-Path $PSScriptRoot -Parent) 'target/release/mygearpanel.exe'
}

# A window that was open once and is hidden again: about 11 MiB and no switches
# measured with an NVIDIA card. With the graphics still held it is 60 MiB and 65.
# What the driver keeps of each round comes on top.
$MaxMiB = 20 + 0.2 * ($Rounds - 1)
$MaxSwitches = 5

function Stop-Script([string]$Message) {
    [Console]::Error.WriteLine($Message)
    exit 2
}

if (-not (Test-Path $Exe)) {
    Stop-Script "$Exe not found. Build it first: cargo build --release --locked -p mygearpanel-app"
}
if (Get-Process mygearpanel -ErrorAction SilentlyContinue) {
    Stop-Script 'MyGearPanel is already running. Close it first (Exit in its menu).'
}

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;

public static class AppWindow {
    delegate bool Visit(IntPtr window, IntPtr unused);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr unused);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder name, int size);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr wide, IntPtr extra);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int how);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr window);

    public static IntPtr Of(int process) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((window, unused) => {
            uint owner;
            GetWindowThreadProcessId(window, out owner);
            var name = new StringBuilder(64);
            GetClassNameW(window, name, name.Capacity);
            if (owner == process && name.ToString() == "MyGearPanelWindow") { found = window; }
            return found == IntPtr.Zero;
        }, IntPtr.Zero);
        return found;
    }
    public static bool IsOnScreen(IntPtr window) { return IsWindowVisible(window) && !IsIconic(window); }
    // WM_APP + 6: what a second copy tells the first one, to show its window.
    public static void Show(IntPtr window) { PostMessageW(window, 0x8000 + 6, IntPtr.Zero, IntPtr.Zero); }
    public static void Close(IntPtr window) { PostMessageW(window, 0x0010, IntPtr.Zero, IntPtr.Zero); }
    public static void Minimize(IntPtr window) { ShowWindowAsync(window, 6); }
}
'@

function Wait-Until([string]$What, [scriptblock]$Condition) {
    $end = [DateTime]::UtcNow.AddSeconds(10)
    while (-not (& $Condition)) {
        if ($app.HasExited) { throw 'the app ended' }
        if ([DateTime]::UtcNow -gt $end) { throw "$What did not happen" }
        Start-Sleep -Milliseconds 50
    }
}

function Show-App {
    [AppWindow]::Show($window)
    Wait-Until 'opening the window' { [AppWindow]::IsOnScreen($window) }
}

function Hide-App {
    if ($Minimize) { [AppWindow]::Minimize($window) } else { [AppWindow]::Close($window) }
    Wait-Until 'hiding the window' { -not [AppWindow]::IsOnScreen($window) }
}

# The switches of each thread so far. Read from WMI, whose names are the same in
# every language of Windows and which needs no administrator.
function Get-Switches {
    $threads = @{}
    Get-CimInstance Win32_PerfRawData_PerfProc_Thread -Filter "IDProcess = $($app.Id)" |
        ForEach-Object { $threads[[uint32]$_.IDThread] = $_ }
    $threads
}

function Measure-App([string]$State) {
    $app.Refresh()
    $cpu = $app.TotalProcessorTime
    $before = Get-Switches
    Start-Sleep $Seconds
    $after = Get-Switches
    $app.Refresh()
    $switches = 0
    $elapsed = $Seconds
    foreach ($id in $after.Keys) {
        $thread = $after[$id]
        $first = $before[$id]
        $switches += $thread.ContextSwitchesPersec
        # A new thread has all its switches from this time. Those of one that
        # ended meanwhile are not counted.
        if ($first) {
            $switches -= $first.ContextSwitchesPersec
            $elapsed = ($thread.Timestamp_Sys100NS - $first.Timestamp_Sys100NS) / 1e7
        }
    }
    $result = [pscustomobject]@{
        MiB = $app.PrivateMemorySize64 / 1MB
        Switches = $switches / $elapsed
    }
    Write-Host ('{0,-14} {1,6:N1} MiB {2,7:N1} context switches/s {3,5:N0} ms CPU in {4:N0} s {5,3} threads' -f
        $State, $result.MiB, $result.Switches, ($app.TotalProcessorTime - $cpu).TotalMilliseconds, $elapsed, $app.Threads.Count)
    $result
}

# Settings of an earlier copy could end the app with its window.
$folder = Join-Path ([IO.Path]::GetTempPath()) 'MyGearPanel-sample'
if (Test-Path $folder) {
    Remove-Item $folder -Recurse -Force
}

$app = Start-Process $Exe -ArgumentList '--sample-devices', '--hidden' -PassThru
try {
    $window = [IntPtr]::Zero
    Wait-Until 'starting' { ($script:window = [AppWindow]::Of($app.Id)) -ne [IntPtr]::Zero }
    Start-Sleep 3
    [void](Measure-App 'hidden')
    Show-App
    Start-Sleep 2
    [void](Measure-App 'open')
    foreach ($round in 2..$Rounds | Where-Object { $_ -le $Rounds -and $Rounds -gt 1 }) {
        Hide-App
        Start-Sleep -Milliseconds 300
        Show-App
        Start-Sleep -Milliseconds 500
    }
    Hide-App
    Start-Sleep 3
    if ($app.HasExited) { throw 'the app ended with its window' }
    $last = Measure-App $(if ($Minimize) { 'minimized' } else { 'hidden again' })
} catch {
    Stop-Script "$_"
} finally {
    Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
}

if (-not $NoLimits -and ($last.MiB -gt $MaxMiB -or $last.Switches -gt $MaxSwitches)) {
    [Console]::Error.WriteLine("More than $MaxMiB MiB or $MaxSwitches context switches per second for a window that nobody sees.")
    exit 1
}
exit 0
