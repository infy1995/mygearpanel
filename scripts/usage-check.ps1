# Measures what the app uses while nobody uses it: private memory, context
# switches of all its threads (each is a wakeup), CPU time and threads, with its
# window hidden, open and hidden again (CONTRIBUTING.md, "Stay light"). Exits
# with 1 if the hidden window costs more than the limits below.
#
# It runs one copy of the release build with simulated mice, so no device is
# touched, and refuses to start while another MyGearPanel runs. Its window opens
# in front of the others and takes the keyboard focus. CI runs it with
# -NoGraphicsCard: its machines have no graphics card, so it measures our own
# code only. What the driver of a card costs is seen on a computer with one.
#
# Usage (from PowerShell 5.1 or 7, in the repository):
#   cargo build --release --locked -p mygearpanel-app
#   .\scripts\usage-check.ps1                about 40 seconds
#   .\scripts\usage-check.ps1 -Rounds 20     opens and closes the window 20 times
#                                            before the last value: shows a leak.
#                                            The NVIDIA driver itself keeps about
#                                            0.2 MiB of each round
#   .\scripts\usage-check.ps1 -Minimize      minimizes the window, not closes it
#   .\scripts\usage-check.ps1 -Reader        another program reads the open window as a
#                                            screen reader does and ends, before the last
#                                            value: shows what stays of that
#   .\scripts\usage-check.ps1 -Runs 7        starts the app 7 times and takes the medians
#   .\scripts\usage-check.ps1 -Json <path>   also writes the values to a file
#   .\scripts\usage-check.ps1 -NoGraphicsCard
#                                            the limits of CI, and one more run that opens
#                                            the window 20 times
#   .\scripts\usage-check.ps1 -NoLimits      only prints
#   .\scripts\usage-check.ps1 -Exe <path>    another build
#
# Exit code: 0 within the limits, 1 over them, 2 not measured.
param(
    [string]$Exe,
    [int]$Seconds = 8,
    [int]$Rounds = 1,
    [ValidateRange(1, 99)][int]$Runs = 1,
    [string]$Json,
    [switch]$NoGraphicsCard,
    [switch]$Minimize,
    [switch]$Reader,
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

# The same without a graphics card. Measured on three machines of GitHub, 7 runs
# each: hidden 3.7 to 4.3 MiB, hidden again 5.2 to 6.8 MiB, at most 0.2 switches,
# and 1 to 2 MiB more after 20 rounds.
$CiMaxHiddenMiB = 6
$CiMaxAgainMiB = 9
$CiMaxSwitches = 0.5
# One run without a median: three switches by chance must not fail it.
$CiMaxSwitchesAfterRounds = 1
$CiRounds = 20
$CiMaxGrowthMiB = 4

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

# Reads the whole window as a screen reader does, in a process of its own that ends.
function Read-Window {
    $read = @"
`$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
`$window = [Windows.Automation.AutomationElement]::FromHandle([IntPtr]$window)
`$found = `$window.FindAll('Descendants', [Windows.Automation.Condition]::TrueCondition)
@(`$found | Where-Object { `$_.Current.FrameworkId -eq 'MyGearPanel' -and `$_.Current.Name }).Count
"@
    $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($read))
    $start = [Diagnostics.ProcessStartInfo]::new('powershell.exe', "-NoProfile -NonInteractive -EncodedCommand $encoded")
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $reader = [Diagnostics.Process]::Start($start)
    if (-not $reader.WaitForExit(30000)) {
        $reader.Kill()
        throw 'another program read the window for 30 seconds without an end'
    }
    $count = [int]$reader.StandardOutput.ReadToEnd()
    if (-not $count) { throw 'the window told another program nothing' }
    Write-Host "another program read $count names and ended"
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
    # Both would look like an app that needs nothing.
    if ($app.HasExited) { throw "the app ended while it was measured ($State)" }
    if (-not $before.Count -or -not $after.Count) { throw "Windows gave no numbers of its threads ($State)" }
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

# Starts the app, measures it hidden, open and, after `OpenRounds` times of
# opening and closing the window, hidden again, and ends it.
function Invoke-Run([int]$OpenRounds) {
    # Settings of an earlier copy could end the app with its window.
    $folder = Join-Path ([IO.Path]::GetTempPath()) 'MyGearPanel-sample'
    if (Test-Path $folder) {
        Remove-Item $folder -Recurse -Force
    }
    # In the script scope, where the functions above read them.
    $script:window = [IntPtr]::Zero
    $script:app = Start-Process $Exe -ArgumentList '--sample-devices', '--hidden' -PassThru
    try {
        Wait-Until 'starting' { ($script:window = [AppWindow]::Of($app.Id)) -ne [IntPtr]::Zero }
        Start-Sleep 3
        $hidden = Measure-App 'hidden'
        Show-App
        Start-Sleep 2
        $open = Measure-App 'open'
        if ($Reader) { Read-Window }
        for ($round = 2; $round -le $OpenRounds; $round++) {
            Hide-App
            Start-Sleep -Milliseconds 300
            Show-App
            Start-Sleep -Milliseconds 500
        }
        Hide-App
        Start-Sleep 3
        if ($app.HasExited) { throw 'the app ended with its window' }
        $again = Measure-App $(if ($Minimize) { 'minimized' } else { 'hidden again' })
        [pscustomobject]@{ Hidden = $hidden; Open = $open; Again = $again }
    } finally {
        Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
        # The next copy would find this one still running.
        [void]$app.WaitForExit(10000)
    }
}

function Get-Median([double[]]$Values) {
    $sorted = @($Values | Sort-Object)
    $half = [Math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$half] } else { ($sorted[$half - 1] + $sorted[$half]) / 2 }
}

# The medians of one state of all runs, as they go into the file.
function Get-Medians([object[]]$States) {
    [ordered]@{
        mib = [Math]::Round((Get-Median $States.MiB), 2)
        switches = [Math]::Round((Get-Median $States.Switches), 2)
    }
}

try {
    $results = @(foreach ($run in 1..$Runs) {
        if ($Runs -gt 1) { Write-Host "run $run of $Runs" }
        Invoke-Run $Rounds
    })
    $values = [ordered]@{
        runs = $Runs
        exeBytes = (Get-Item $Exe).Length
        hidden = Get-Medians $results.Hidden
        open = Get-Medians $results.Open
        hiddenAgain = Get-Medians $results.Again
    }
    if ($NoGraphicsCard) {
        Write-Host "one run that opens the window $CiRounds times"
        $values.after20Rounds = Get-Medians @((Invoke-Run $CiRounds).Again)
    }
} catch {
    Stop-Script "$_"
}

$hidden, $again, $rounds20 = $values.hidden, $values.hiddenAgain, $values.after20Rounds
if ($Runs -gt 1) {
    Write-Host ('medians: hidden {0:N1} MiB {1:N1}/s, open {2:N1} MiB {3:N1}/s, hidden again {4:N1} MiB {5:N1}/s' -f
        $hidden.mib, $hidden.switches, $values.open.mib, $values.open.switches, $again.mib, $again.switches)
}
if ($Json) {
    $path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Json)
    [IO.File]::WriteAllText($path, ($values | ConvertTo-Json))
}
if ($NoLimits) { exit 0 }

$script:over = $false
function Test-Limit([string]$What, [double]$Value, [double]$Limit, [string]$Unit) {
    if ($Value -gt $Limit) {
        $script:over = $true
        [Console]::Error.WriteLine(('Over the limit, {0}: {1:N1} {2}, at most {3:N1}.' -f $What, $Value, $Unit, $Limit))
    }
}

$perSecond = 'context switches/s'
if ($NoGraphicsCard) {
    Test-Limit 'hidden' $hidden.mib $CiMaxHiddenMiB 'MiB'
    Test-Limit 'hidden' $hidden.switches $CiMaxSwitches $perSecond
    Test-Limit 'hidden again' $again.mib $CiMaxAgainMiB 'MiB'
    Test-Limit 'hidden again' $again.switches $CiMaxSwitches $perSecond
    Test-Limit "more after $CiRounds rounds" ($rounds20.mib - $again.mib) $CiMaxGrowthMiB 'MiB'
    Test-Limit "hidden after $CiRounds rounds" $rounds20.switches $CiMaxSwitchesAfterRounds $perSecond
} else {
    Test-Limit 'hidden again' $again.mib $MaxMiB 'MiB'
    Test-Limit 'hidden again' $again.switches $MaxSwitches $perSecond
}
if ($script:over) { exit 1 }
exit 0
