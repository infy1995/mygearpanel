# Uses the real window of the app by the names of its controls, as a screen
# reader tells them: opens the pages, changes a setting, a profile and the color
# of a key, lets the mouse fall asleep and quits. Each case starts its own copy
# of the release build with simulated devices, so no device is touched, and it
# runs next to a MyGearPanel in use.
#
# Its window is shown behind all others and is never made active: the mouse,
# the keys and the focus stay with you. It gets a button on the taskbar and a
# tray icon for the time of a case. If PowerShell itself is killed, the app of
# the case stays: end it, or the next run fails with its message that a copy
# with simulated devices runs.
#
# Usage (from PowerShell 5.1 or 7, in the repository):
#   cargo build --release --locked -p mygearpanel-app
#   .\scripts\window-check.ps1                 all cases, about 3 seconds
#   .\scripts\window-check.ps1 -Case setting,quit
#                                              only these
#   .\scripts\window-check.ps1 -List           the names of the cases
#   .\scripts\window-check.ps1 -Exe <path>     another build
#
# Exit code: 0 passed, 1 a case failed, 2 nothing run.
param(
    [string]$Exe,
    [string[]]$Case,
    [switch]$List
)
$ErrorActionPreference = 'Stop'
if (-not $Exe) {
    $Exe = Join-Path (Split-Path $PSScriptRoot -Parent) 'target/release/mygearpanel.exe'
}

# Every text of the app the cases use (crates/mygearpanel-i18n/src/en.rs; the
# names of the sample devices, mygearpanel-app/src/simulated.rs).
$T = @{
    Mouse = 'Sample mouse 1'
    Keyboard = 'Sample keyboard 2'
    Headset = 'Sample headset 3'
    Desk = 'Desk'
    Settings = 'Settings'
    Open = 'Open'
    Sensor = 'Sensor'
    Buttons = 'Buttons'
    Battery = 'Battery'
    Device = 'Device'
    Lighting = 'Lighting'
    KeysTab = 'Keys'
    Sound = 'Sound'
    Microphone = 'Microphone'
    Controls = 'Controls'
    Dpi = 'Sensitivity (DPI)'
    MainButtons = 'Main buttons (LIGHTFORCE), Hybrid'
    LowBattery = 'Low battery level (%), 20'
    Polling = 'Polling rate (Hz), 2000'
    Colors = 'Colors'
    KeysHelp = 'Help: Keys'
    ControlledByUs = 'Controlled by, MyGearPanel'
    SoundBoost = 'Game sound boost, Footsteps'
    NoiseGate = 'Noise gate'
    Wheel = 'Wheel, Game / chat'
    IdleOff = 'Turn off when idle, 10 min'
    KeepRunning = 'Keep running when the window is closed'
    LiftOff = 'Lift-off distance (LOD)'
    Low = 'Low'
    Medium = 'Medium'
    BackTo = 'Back to: lift-off distance (LOD), Low'
    Profile = 'Profile'
    ProfileOptions = 'Profile options'
    AddProfile = 'Add profile'
    Deselect = 'Deselect, 1 selected'
    PresetRed = 'Preset colors, red'
    Red = 'red'
    LightBlue = 'light blue'
    Asleep = 'Not answering'
    Level = 'battery 85%'
}

# The control types of UI Automation the cases use.
$Button = 50000
$ListItem = 50007
$MenuItem = 50011
$Radio = 50013
$TabItem = 50019
$Text = 50020

# What `pages` opens: each device, every tab of it in this order, and one main
# control of the tab.
$Tabs = [ordered]@{
    $T.Mouse = [ordered]@{
        $T.Sensor = @("$($T.Dpi), 1600", $Radio)
        $T.Buttons = @($T.MainButtons, $Radio)
        $T.Battery = @($T.LowBattery, $Radio)
        $T.Device = @($T.Polling, $Radio)
    }
    $T.Keyboard = [ordered]@{
        $T.Lighting = @($T.Colors, $Radio)
        $T.KeysTab = @($T.KeysHelp, $Button)
        $T.Device = @($T.ControlledByUs, $Radio)
    }
    $T.Headset = [ordered]@{
        $T.Sound = @($T.SoundBoost, $Radio)
        $T.Microphone = @($T.NoiseGate, $Button)
        $T.Controls = @($T.Wheel, $Radio)
        $T.Battery = @($T.LowBattery, $Radio)
        $T.Device = @($T.IdleOff, $Radio)
    }
}

$WaitSeconds = 10
$CaseSeconds = 60

function Stop-Script([string]$Message) {
    [Console]::Error.WriteLine($Message)
    exit 2
}

# UI Automation through COM: the managed client of .NET brings the window to the
# front before every use of a control, and cannot be told not to.
$Source = @'
using System;
using System.Runtime.InteropServices;
using System.Text;

[ComImport, Guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IAutomation2 {
    void _VtblGap1_3();
    IElement ElementFromHandle(IntPtr window);
    void _VtblGap2_14();
    [return: MarshalAs(UnmanagedType.IUnknown)] object CreateTrueCondition();
    void _VtblGap3_37();
    void SetAutoSetFocus(int on);
    void _VtblGap4_1();
    void SetConnectionTimeout(int ms);
    void _VtblGap5_1();
    void SetTransactionTimeout(int ms);
}
[ComImport, Guid("d22108aa-8ac5-49a5-837b-37bbb3d7591e"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IElement {
    void _VtblGap1_3();
    IElements FindAll(int scope, [MarshalAs(UnmanagedType.IUnknown)] object condition);
    void _VtblGap2_3();
    object GetCurrentPropertyValue(int id);
    void _VtblGap3_5();
    [return: MarshalAs(UnmanagedType.IUnknown)] object GetCurrentPattern(int id);
}
[ComImport, Guid("14314595-b4bc-4055-95f2-58f2e42c9855"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IElements { int Length(); IElement GetElement(int index); }
[ComImport, Guid("fb377fbe-8ea6-46d5-9c73-6499642d3059"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IInvoke { void Invoke(); }
[ComImport, Guid("a8efa66a-0fda-421a-9194-38021f3578ea"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface ISelectionItem { void Select(); }
[ComImport, Guid("94cf8058-9b8d-4ab9-8bfd-4cd0a33c8c70"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IToggle { void Toggle(); }

// One control of a window, as another program reads and uses it.
public class Control {
    static IAutomation2 automation;
    readonly IElement element;
    Control(IElement found) { element = found; }

    static IAutomation2 Automation {
        get {
            if (automation == null) {
                // CUIAutomation8.
                var made = (IAutomation2)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("e22ad333-b25f-460c-83d0-0581107395c9")));
                made.SetAutoSetFocus(0);
                made.SetConnectionTimeout(5000);
                made.SetTransactionTimeout(5000);
                automation = made;
            }
            return automation;
        }
    }

    public static Control[] Below(IntPtr window) {
        // 4: everything below the window.
        var found = Automation.ElementFromHandle(window).FindAll(4, Automation.CreateTrueCondition());
        var controls = new Control[found.Length()];
        for (int i = 0; i < controls.Length; i++) { controls[i] = new Control(found.GetElement(i)); }
        return controls;
    }

    public string GetName() { return element.GetCurrentPropertyValue(30005) as string; }
    public int GetKind() { return (int)element.GetCurrentPropertyValue(30003); }
    public bool IsEnabled() { return (bool)element.GetCurrentPropertyValue(30010); }
    public bool IsSelected() { return (bool)element.GetCurrentPropertyValue(30079); }
    public bool IsOn() { return (int)element.GetCurrentPropertyValue(30086) == 1; }

    object Pattern(int id, string what) {
        var pattern = element.GetCurrentPattern(id);
        if (pattern == null) { throw new InvalidOperationException(GetName() + " cannot be " + what); }
        return pattern;
    }
    public void Invoke() { ((IInvoke)Pattern(10000, "invoked")).Invoke(); }
    public void Select() { ((ISelectionItem)Pattern(10010, "selected")).Select(); }
    public void Toggle() { ((IToggle)Pattern(10015, "toggled")).Toggle(); }
}

public static class AppWindow {
    delegate bool Visit(IntPtr window, IntPtr unused);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit visit, IntPtr unused);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr window, StringBuilder name, int size);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr window, uint message, IntPtr wide, IntPtr extra);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int how);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();

    // Any window of a process counts, not only its main one.
    public static int FrontProcess() {
        uint process;
        GetWindowThreadProcessId(GetForegroundWindow(), out process);
        return (int)process;
    }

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
    // Shown without becoming active (SW_SHOWNA), behind all windows (HWND_BOTTOM;
    // NOSIZE, NOMOVE, NOACTIVATE, ASYNCWINDOWPOS).
    public static void ShowBehind(IntPtr window) {
        ShowWindowAsync(window, 8);
        SetWindowPos(window, new IntPtr(1), 0, 0, 0, 0, 0x4013);
    }
    public static void Close(IntPtr window) { PostMessageW(window, 0x0010, IntPtr.Zero, IntPtr.Zero); }
}
'@

# --- The app of a case -------------------------------------------------------

function Assert-Behind {
    if ($app -and [AppWindow]::FrontProcess() -eq $app.Id) {
        throw 'a window of the app came to the front'
    }
}

# Looks every 50 ms until $Condition gives something, and returns it. A control
# may be gone while it is read, as the page changes; then it looks again.
function Wait-Until([string]$What, [scriptblock]$Condition) {
    $end = [DateTime]::UtcNow.AddSeconds($WaitSeconds)
    $failure = ''
    while ($true) {
        Assert-Behind
        try {
            $result = & $Condition
            if ($result) { return $result }
        } catch {
            $failure = " ($_)"
        }
        if ($app.HasExited) { throw "the app ended while waiting for $What" }
        if ([DateTime]::UtcNow -gt $deadline) { throw "the case took longer than $CaseSeconds seconds" }
        if ([DateTime]::UtcNow -gt $end) { throw "timed out waiting for $What$failure" }
        Start-Sleep -Milliseconds 50
    }
}

# Every control below the window. An app that hangs can cost 5 s with each read,
# so the limit of the case is checked between the controls. Read them in a
# pipeline: `foreach (... in Get-Controls)` gets all of them before the first read.
function Get-Controls {
    foreach ($control in [Control]::Below($window)) {
        if ([DateTime]::UtcNow -gt $deadline) { throw "the case took longer than $CaseSeconds seconds" }
        $control
    }
}

# The controls of this type called $Name, or $Name and more after a comma.
function Find-Controls([string]$Name, [int]$Kind) {
    Get-Controls | Where-Object { $_.GetKind() -eq $Kind } | Where-Object {
        $told = $_.GetName()
        $told -ceq $Name -or $told -clike "$Name, *"
    }
}

# The one control of this type and name.
function Get-Control([string]$Name, [int]$Kind) {
    try {
        $found = @(Wait-Until "'$Name'" { Find-Controls $Name $Kind })
    } catch {
        $why = $_
        $others = @(try { Get-Controls | Where-Object { $_.GetKind() -eq $Kind } | ForEach-Object GetName } catch { "(the page could not be read: $_)" })
        throw "$why; there are: $($others -join ' | ')"
    }
    if ($found.Count -ne 1) {
        throw "$($found.Count) controls match '$Name': $(($found | ForEach-Object GetName) -join ' | ')"
    }
    $found[0]
}

function Wait-Selected([string]$Name, [int]$Kind) {
    [void](Wait-Until "'$Name' to be selected" { @(Find-Controls $Name $Kind)[0].IsSelected() })
}

function Select-Control([string]$Name, [int]$Kind) {
    (Get-Control $Name $Kind).Select()
    Assert-Behind
}

function Invoke-Control([string]$Name, [int]$Kind) {
    (Get-Control $Name $Kind).Invoke()
    Assert-Behind
}

# Sends one line to the simulated devices, such as `add headset` or `1 off`.
function Send-Command([string]$Line) {
    $app.StandardInput.WriteLine($Line)
}

function Start-App {
    $script:folder = Join-Path ([IO.Path]::GetTempPath()) "mygearpanel-window-$([guid]::NewGuid())"
    $sample = New-Item -ItemType Directory (Join-Path $folder 'MyGearPanel-sample')
    # No second widget on the taskbar for the keyboard and the headset.
    Set-Content (Join-Path $sample 'app.ini') 'taskbar.ffff:0001 = false', 'taskbar.ffff:0003 = false' -Encoding Ascii
    $start = New-Object Diagnostics.ProcessStartInfo $Exe, '--sample-devices --hidden --lang en'
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardError = $true
    $start.EnvironmentVariables['TEMP'] = $folder
    $start.EnvironmentVariables['TMP'] = $folder
    $script:app = [Diagnostics.Process]::Start($start)
    $script:messages = $app.StandardError.ReadToEndAsync()
    $script:window = Wait-Until 'the window of the app' {
        $found = [AppWindow]::Of($app.Id)
        if ($found -ne [IntPtr]::Zero) { $found }
    }
    [AppWindow]::ShowBehind($window)
    [void](Get-Control $T.Mouse $Radio)
}

# Ends the app this case started, if it still runs, and removes its folder.
function Stop-App {
    if ($app) {
        if (-not $app.HasExited) { $app.Kill() }
        if (-not $app.WaitForExit(5000)) { throw "the app (process $($app.Id)) did not end" }
    }
    if ($folder -and (Test-Path $folder)) { Remove-Item $folder -Recurse -Force }
}

function Write-Failure {
    if ($app -and -not $app.HasExited -and $window -ne [IntPtr]::Zero) {
        try {
            $names = Get-Controls | ForEach-Object GetName | Where-Object { $_ }
            Write-Host "     on the page: $($names -join ' | ')"
        } catch {
            Write-Host "     the page could not be read: $_"
        }
        $app.Kill()
    }
    if ($messages -and $messages.Wait(5000) -and $messages.Result) {
        Write-Host "     the app wrote: $($messages.Result.Trim())"
    }
}

# --- Cases -------------------------------------------------------------------

function Test-Pages {
    Send-Command 'add keyboard'
    Send-Command 'add headset'
    [void](Get-Control $T.Headset $Radio)
    Select-Control $T.Desk $Radio
    Wait-Selected $T.Desk $Radio
    [void](Get-Control "$($T.Open) $($T.Mouse)" $Button)
    foreach ($device in $Tabs.Keys) {
        Select-Control $device $Radio
        Wait-Selected $device $Radio
        if ($device -ceq $T.Keyboard) {
            # Only then does every tab of it have something of its own.
            Select-Control $T.Device $TabItem
            Select-Control $T.ControlledByUs $Radio
        }
        # A tab called Keys would hide the property of the same name.
        $expected = @($Tabs[$device].get_Keys()) -join ', '
        [void](Wait-Until "the tabs $expected of $device" {
                (@(Get-Controls | Where-Object { $_.GetKind() -eq $TabItem } | ForEach-Object GetName) -join ', ') -ceq $expected
            })
        foreach ($tab in $Tabs[$device].get_Keys()) {
            Select-Control $tab $TabItem
            Wait-Selected $tab $TabItem
            $name, $kind = $Tabs[$device][$tab]
            [void](Get-Control $name $kind)
        }
    }
    Select-Control $T.Settings $Radio
    Wait-Selected $T.Settings $Radio
    [void](Get-Control $T.KeepRunning $Button)
}

function Test-Setting {
    Select-Control "$($T.LiftOff), $($T.Medium)" $Radio
    Wait-Selected "$($T.LiftOff), $($T.Medium)" $Radio
    Invoke-Control $T.BackTo $Button
    Wait-Selected "$($T.LiftOff), $($T.Low)" $Radio
    [void](Wait-Until "'$($T.BackTo)' to go" { -not (Find-Controls $T.BackTo $Button) })
}

# A profile added and left again, then the color of one key: both need the
# keyboard in the hands of MyGearPanel.
function Test-Profile {
    Send-Command 'add keyboard'
    Select-Control $T.Keyboard $Radio
    Select-Control $T.Device $TabItem
    Select-Control $T.ControlledByUs $Radio
    Invoke-Control $T.ProfileOptions $Button
    Invoke-Control $T.AddProfile $MenuItem
    Wait-Selected "$($T.Profile), 2" $Radio
    Select-Control "$($T.Profile), 1" $Radio
    Wait-Selected "$($T.Profile), 1" $Radio
    if ((Get-Control "$($T.Profile), 2" $Radio).IsSelected()) { throw 'both profiles are selected' }

    Select-Control $T.Lighting $TabItem
    Select-Control 'W' $ListItem
    Wait-Selected 'W' $ListItem
    [void](Get-Control $T.Deselect $Button)
    Select-Control $T.PresetRed $Radio
    [void](Get-Control "W, $($T.Red)" $ListItem)
    [void](Get-Control "E, $($T.LightBlue)" $ListItem)
}

# The mouse falls asleep and wakes: the page and the tab stay, and so does the
# setting changed before.
function Test-Sleep {
    $dpi = "$($T.Dpi), 800"
    Select-Control $dpi $Radio
    Wait-Selected $dpi $Radio
    Send-Command '1 off'
    [void](Get-Control "$($T.Mouse), $($T.Asleep)" $Text)
    [void](Wait-Until 'the controls to be off' { -not (Get-Control $dpi $Radio).IsEnabled() })
    Send-Command '1 on'
    [void](Get-Control "$($T.Mouse), $($T.Level)" $Text)
    [void](Wait-Until 'the controls to be on' { (Get-Control $dpi $Radio).IsEnabled() })
    Wait-Selected $T.Sensor $TabItem
    Wait-Selected $dpi $Radio
}

# Without "Keep running", closing the window ends the app.
function Test-Quit {
    Select-Control $T.Settings $Radio
    (Get-Control $T.KeepRunning $Button).Toggle()
    Assert-Behind
    [void](Wait-Until 'the switch to be off' { -not (Get-Control $T.KeepRunning $Button).IsOn() })
    [AppWindow]::Close($window)
    if (-not $app.WaitForExit(5000)) { throw 'the app did not end within 5 seconds' }
    if ($app.ExitCode) { throw "the app ended with code $($app.ExitCode)" }
    $settings = Get-Content (Join-Path $folder 'MyGearPanel-sample/app.ini')
    if ($settings -notcontains 'close_to_tray = false') { throw 'app.ini does not keep the switch' }
}

$Cases = [ordered]@{
    pages = { Test-Pages }
    setting = { Test-Setting }
    profile = { Test-Profile }
    sleep = { Test-Sleep }
    quit = { Test-Quit }
}

if ($List) {
    $Cases.Keys
    exit 0
}
# `-File` gives "a,b" as one string.
$chosen = @(if ($Case) { $Case -split ',' } else { $Cases.Keys })
$unknown = @($chosen | Where-Object { -not $Cases.Contains($_) })
if ($unknown) {
    Stop-Script "unknown case: $($unknown -join ', ') (known: $($Cases.Keys -join ', '))"
}
if (-not (Test-Path $Exe)) {
    Stop-Script "$Exe not found. Build it first: cargo build --release --locked -p mygearpanel-app"
}
$Exe = (Resolve-Path $Exe).ProviderPath
try {
    Add-Type $Source
} catch {
    Stop-Script "cannot build the client of UI Automation: $_"
}

$failed = 0
$run = [Diagnostics.Stopwatch]::StartNew()
foreach ($name in $chosen) {
    $app = $messages = $folder = $null
    $window = [IntPtr]::Zero
    $deadline = [DateTime]::UtcNow.AddSeconds($CaseSeconds)
    try {
        Start-App
        & $Cases[$name]
        Assert-Behind
        Write-Host "ok   $name"
    } catch {
        $failed++
        Write-Host "FAIL $name`: $_"
        Write-Failure
    } finally {
        try {
            Stop-App
        } catch {
            $failed++
            Write-Host "FAIL $name`: $_"
        }
    }
}
Write-Host ('{0} of {1} cases failed, {2:N1} s' -f $failed, $chosen.Count, $run.Elapsed.TotalSeconds)
if ($failed) { exit 1 }
exit 0
