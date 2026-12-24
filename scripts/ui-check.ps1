# Checks the running app on a real Windows 11 desktop: the taskbar widget, its
# clicks, the tray icon, closing to the background, a second launch and Explorer
# restarts.
# The app runs with simulated mice (`--sample-devices`), so no hardware is
# needed. This script is optional and CI does not run it.
#
# It takes over the mouse and presses keys, so use a virtual machine or Windows
# Sandbox, or leave the computer alone until it ends. The taskbar must not hide
# itself and no program may be full screen: the checks look at the taskbar.
#
# It refuses to start while MyGearPanel runs, and closes only the copies it
# started. Screenshots and the messages of the app go to target/ui-check.
#
# Usage (from PowerShell 5.1 or 7, in the repository):
#   .\scripts\ui-check.ps1 -List                  names the cases, starts nothing
#   .\scripts\ui-check.ps1                        builds a release, runs every case
#   .\scripts\ui-check.ps1 -Case widget-click,low-battery
#   .\scripts\ui-check.ps1 -Exe <path>            use another build
#   .\scripts\ui-check.ps1 -Yes                   no question first
#   .\scripts\ui-check.ps1 -AllowDesktopChanges   also restart Explorer
#   .\scripts\ui-check.ps1 -Out <folder>          files go to another folder
#
# Exit code: 0 all passed or skipped, 1 a case failed, 2 nothing was run.
param(
    [string]$Exe,
    [switch]$List,
    [string[]]$Case,
    [switch]$Yes,
    [switch]$AllowDesktopChanges,
    [string]$Out
)
$ErrorActionPreference = 'Stop'

# Share of the pixels of a widget that has to differ for "it changed".
$ChangedShare = 0.01
# A pixel differs when one of its colour channels is further apart than this.
$ChannelTolerance = 16
$VK_RETURN = 0x0D
$VK_ESCAPE = 0x1B
$VK_UP = 0x26

$cases = [ordered]@{}
# The app of the running case, what a person should look at after it, and why
# it was skipped.
$app = $null
$notes = @()
$skipReason = $null

# --- Frame -------------------------------------------------------------------

# Adds a case. $Body throws when the check fails.
function Add-Case([string]$Name, [string]$Description, [scriptblock]$Body) {
    $cases[$Name] = @{ Description = $Description; Body = $Body }
}

# Ends the running case as skipped.
function Skip-Case([string]$Reason) {
    $script:skipReason = $Reason
    throw $Reason
}

# Fails the running case with $Message unless $Condition is true.
function Assert-That($Condition, [string]$Message) {
    if (-not $Condition) {
        throw $Message
    }
}

# Asks a person to judge the screenshot $Name, as the script cannot tell; shown
# when the case is over.
function Add-Note([string]$Name, [string]$Question) {
    $script:notes += "for a person to judge, in $(Join-Path $Out "$Name.png"): $Question"
}

# Returns the first true result of $Condition, which is asked until then.
function Wait-Until([string]$What, [scriptblock]$Condition, [double]$Seconds = 10) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $result = & $Condition
        if ($result) {
            return $result
        }
        Start-Sleep -Milliseconds 100
    } while ($watch.Elapsed.TotalSeconds -lt $Seconds)
    throw "timed out waiting for $What"
}

# Ends the script before it ran anything.
function Stop-Script([string]$Message) {
    [Console]::Error.WriteLine($Message)
    exit 2
}

# --- Windows and pictures ----------------------------------------------------

function Initialize-Desktop {
    Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

public static class Desktop
{
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect
    {
        public int Left, Top, Right, Bottom;

        public override string ToString()
        {
            return "(" + Left + "," + Top + ")-(" + Right + "," + Bottom + ")";
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    struct Point
    {
        public int X, Y;
    }

    [DllImport("user32.dll", SetLastError = true)]
    static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")]
    static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string className, string title);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll", SetLastError = true)]
    static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")]
    public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")]
    public static extern bool SetForegroundWindow(IntPtr window);
    [DllImport("user32.dll")]
    public static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")]
    static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")]
    static extern IntPtr GetAncestor(IntPtr window, uint flags);
    [DllImport("user32.dll")]
    public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")]
    public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
    [DllImport("user32.dll")]
    public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")]
    public static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);

    // Makes every later call use real pixels, whatever the display scaling.
    public static bool UseRealPixels()
    {
        IntPtr perMonitorV2 = new IntPtr(-4);
        // Fails when the process has its awareness already; the thread can
        // still change its own.
        return SetProcessDpiAwarenessContext(perMonitorV2)
            || SetThreadDpiAwarenessContext(perMonitorV2) != IntPtr.Zero;
    }

    // Windows of a class directly under `parent` (zero: top level) that
    // belong to `process` (0: any).
    public static IntPtr[] FindWindows(IntPtr parent, string className, int process)
    {
        List<IntPtr> found = new List<IntPtr>();
        IntPtr window = IntPtr.Zero;
        while ((window = FindWindowEx(parent, window, className, null)) != IntPtr.Zero)
        {
            int owner;
            GetWindowThreadProcessId(window, out owner);
            if (process == 0 || owner == process)
            {
                found.Add(window);
            }
        }
        return found.ToArray();
    }

    // All zero when the window is gone.
    public static Rect GetRect(IntPtr window)
    {
        Rect rect;
        GetWindowRect(window, out rect);
        return rect;
    }

    // The top-level window that gets a click at this point of the screen.
    public static IntPtr WindowAt(int x, int y)
    {
        const uint GA_ROOT = 2;
        return GetAncestor(WindowFromPoint(new Point { X = x, Y = y }), GA_ROOT);
    }

    // Share of the 32-bit pixels with a colour channel that differs by more
    // than `tolerance`; the fourth byte is not a colour.
    public static double DifferentShare(byte[] a, byte[] b, int tolerance)
    {
        int different = 0;
        for (int i = 0; i < a.Length; i += 4)
        {
            if (Math.Abs(a[i] - b[i]) > tolerance
                || Math.Abs(a[i + 1] - b[i + 1]) > tolerance
                || Math.Abs(a[i + 2] - b[i + 2]) > tolerance)
            {
                different++;
            }
        }
        return different / (a.Length / 4.0);
    }
}
'@
    if (-not [Desktop]::UseRealPixels()) {
        throw 'cannot switch to real pixels (DPI awareness)'
    }
}

# The primary taskbar, or $null while Explorer has none.
function Get-Taskbar {
    $window = [Desktop]::FindWindows([IntPtr]::Zero, 'Shell_TrayWnd', 0) | Select-Object -First 1
    if ($window) {
        [pscustomobject]@{ Handle = $window; Rect = [Desktop]::GetRect($window) }
    }
}

# The widgets of the app on the taskbar, left to right.
function Get-Widgets {
    $taskbar = Get-Taskbar
    if (-not $taskbar) {
        return
    }
    [Desktop]::FindWindows($taskbar.Handle, 'MyGearPanelTaskbarWidget', $app.Id) | ForEach-Object {
        [pscustomobject]@{
            Handle = $_
            Visible = [Desktop]::IsWindowVisible($_)
            Rect = [Desktop]::GetRect($_)
        }
    } | Sort-Object { $_.Rect.Left }
}

# The window of the app (it also exists while it is hidden), or $null.
function Get-AppWindow {
    $window = [Desktop]::FindWindows([IntPtr]::Zero, 'MyGearPanelWindow', $app.Id) | Select-Object -First 1
    if ($window) {
        [pscustomobject]@{
            Handle = $window
            Visible = [Desktop]::IsWindowVisible($window)
            InFront = [Desktop]::GetForegroundWindow() -eq $window
        }
    }
}

function Get-ScreenRect {
    $rect = New-Object Desktop+Rect
    $rect.Right = [Desktop]::GetSystemMetrics(0)
    $rect.Bottom = [Desktop]::GetSystemMetrics(1)
    $rect
}

# Rests the pointer where it changes nothing on the taskbar.
function Move-PointerAway {
    $screen = Get-ScreenRect
    [void][Desktop]::SetCursorPos([int]($screen.Right / 2), [int]($screen.Bottom / 2))
}

function Invoke-Click([int]$X, [int]$Y, [switch]$Right) {
    [void][Desktop]::SetCursorPos($X, $Y)
    $down, $up = if ($Right) { 0x0008, 0x0010 } else { 0x0002, 0x0004 }
    [Desktop]::mouse_event($down, 0, 0, 0, [UIntPtr]::Zero)
    [Desktop]::mouse_event($up, 0, 0, 0, [UIntPtr]::Zero)
}

function Invoke-ClickInside($Rect, [switch]$Right) {
    Invoke-Click (($Rect.Left + $Rect.Right) / 2) (($Rect.Top + $Rect.Bottom) / 2) -Right:$Right
}

# Presses a key, given by its virtual key code, in the window in front.
function Send-Key([byte]$Key) {
    $KEYEVENTF_KEYUP = 0x0002
    [Desktop]::keybd_event($Key, 0, 0, [UIntPtr]::Zero)
    [Desktop]::keybd_event($Key, 0, $KEYEVENTF_KEYUP, [UIntPtr]::Zero)
}

# Copies a part of the screen. The caller disposes the bitmap.
function New-ScreenBitmap($Rect) {
    $width = $Rect.Right - $Rect.Left
    $height = $Rect.Bottom - $Rect.Top
    $bitmap = New-Object Drawing.Bitmap $width, $height, ([Drawing.Imaging.PixelFormat]::Format32bppRgb)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $graphics.CopyFromScreen($Rect.Left, $Rect.Top, 0, 0, $bitmap.Size)
    } finally {
        $graphics.Dispose()
    }
    $bitmap
}

# Saves the primary screen as $Name.png.
function Save-Screen([string]$Name) {
    $bitmap = New-ScreenBitmap (Get-ScreenRect)
    try {
        $bitmap.Save((Join-Path $Out "$Name.png"), [Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $bitmap.Dispose()
    }
}

# The pixels of a part of the screen, for Compare-Picture.
function Get-Picture($Rect) {
    $bitmap = New-ScreenBitmap $Rect
    try {
        $area = New-Object Drawing.Rectangle ([Drawing.Point]::Empty), $bitmap.Size
        $data = $bitmap.LockBits($area, [Drawing.Imaging.ImageLockMode]::ReadOnly, $bitmap.PixelFormat)
        try {
            $bytes = New-Object byte[] ($data.Stride * $data.Height)
            [Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
        } finally {
            $bitmap.UnlockBits($data)
        }
        [pscustomobject]@{ Width = $bitmap.Width; Height = $bitmap.Height; Bytes = $bytes }
    } finally {
        $bitmap.Dispose()
    }
}

# The share of pixels that differ, 0 to 1; 1 for pictures of different sizes.
function Compare-Picture($A, $B) {
    if ($A.Width -ne $B.Width -or $A.Height -ne $B.Height) {
        return 1.0
    }
    [Desktop]::DifferentShare($A.Bytes, $B.Bytes, $ChannelTolerance)
}

# --- Notification area -------------------------------------------------------

# The buttons of the notification area in $Window, the taskbar or its overflow,
# left to right; none when they cannot be read. Windows translates their names,
# so its own buttons are told apart by id, class and symbol.
function Get-TrayButtons([IntPtr]$Window) {
    $element = [Windows.Automation.AutomationElement]
    # Reads everything at once: a button can go away at any time.
    $request = New-Object Windows.Automation.CacheRequest
    $request.TreeFilter = [Windows.Automation.Automation]::RawViewCondition
    $request.TreeScope = [Windows.Automation.TreeScope]'Element, Children'
    foreach ($property in 'AutomationId', 'ClassName', 'Name', 'BoundingRectangle') {
        $request.Add($element::"${property}Property")
    }
    $active = $request.Activate()
    try {
        $found = $element::FromHandle($Window).FindAll(
            [Windows.Automation.TreeScope]::Descendants, [Windows.Automation.Condition]::TrueCondition)
    } catch [Management.Automation.MethodInvocationException] {
        # UI Automation itself failed; anything else is an error of this script.
        return
    } finally {
        $active.Dispose()
    }
    # A collapsed button is listed too, but has no size.
    $found | Where-Object {
        $rect = $_.Cached.BoundingRectangle
        $_.Cached.ClassName -like 'SystemTray.*' -and -not $rect.IsEmpty -and $rect.Width -gt 0 -and $rect.Height -gt 0
    } | ForEach-Object {
        [pscustomobject]@{
            IsApp = $_.Cached.AutomationId -eq 'NotifyItemIcon'
            Class = $_.Cached.ClassName
            Name = $_.Cached.Name
            Symbol = -join ($_.CachedChildren | ForEach-Object { $_.Cached.Name })
            Rect = $_.Cached.BoundingRectangle
        }
    } | Sort-Object { $_.Rect.Left }
}

# The open window with the icons that are not on the taskbar, or $null.
function Get-TrayOverflow {
    [Desktop]::FindWindows([IntPtr]::Zero, 'TopLevelWindowForOverflowXamlIsland', 0) |
        Where-Object { [Desktop]::IsWindowVisible($_) } | Select-Object -First 1
}

# Clicks $Opener and gives the overflow time to open. A click can get lost, and
# the button goes away with the last hidden icon, so this is no error.
function Open-TrayOverflow($Opener) {
    $before = [Desktop]::GetForegroundWindow()
    Invoke-ClickInside $Opener.Rect
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($watch.Elapsed.TotalSeconds -lt 1.5) {
        if (Get-TrayOverflow) {
            return
        }
        Start-Sleep -Milliseconds 100
    }
    # Close whatever opened instead.
    if ([Desktop]::GetForegroundWindow() -ne $before) {
        Send-Key $VK_ESCAPE
    }
}

# Looks once for the tray icon of the app, on the taskbar and in the overflow,
# which it opens for the next look. Rect is where the icon is; Reason tells why
# this look cannot say. Without both the icon is surely not there.
function Read-Tray {
    $taskbar = Get-Taskbar
    $buttons = @(if ($taskbar) { Get-TrayButtons $taskbar.Handle })
    $overflow = Get-TrayOverflow
    $hidden = @(if ($overflow) { Get-TrayButtons $overflow })
    $icon = $buttons + $hidden | Where-Object { $_.IsApp -and $_.Name -like 'MyGearPanel*' } | Select-Object -First 1
    if ($icon) {
        return [pscustomobject]@{ Rect = $icon.Rect; Reason = $null }
    }

    # Left of the app icons there is only the button that opens the overflow,
    # and only while there are hidden icons.
    $first = $buttons | Where-Object { $_.Class -eq 'SystemTray.NormalButton' } | Select-Object -First 1
    # Chevrons up and down of the Windows symbol font.
    $chevrons = [char]0xE971, [char]0xE972

    $reason = $null
    if ($buttons.Count -eq 0) {
        # Windows has buttons of its own there, such as the clock.
        $reason = 'the notification area cannot be read'
    } elseif ($overflow) {
        if ($hidden.Count -eq 0) {
            $reason = 'the hidden icons cannot be read'
        }
    } elseif ($first -and -not $first.IsApp) {
        if ($first.Symbol -in $chevrons) {
            $reason = 'the hidden icons do not open'
            # When the button has just appeared, the widgets still make room for
            # it, and a click would hit one of them.
            if (-not (Get-Widgets | Where-Object { $_.Visible -and $_.Rect.Right -gt $first.Rect.Left })) {
                Open-TrayOverflow $first
            }
        } else {
            $reason = 'the button for hidden icons cannot be told from the other buttons'
        }
    }
    [pscustomobject]@{ Rect = $null; Reason = $reason }
}

# Where the tray icon of the app is, or $null when two looks in a row agree that
# it is not there. Leaves the overflow open. Skips the case when no look can say.
function Find-TrayIcon {
    $misses = 0
    $reason = 'the notification area keeps changing'
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $look = Read-Tray
        if ($look.Rect) {
            return $look.Rect
        }
        if ($look.Reason) {
            $reason = $look.Reason
            $misses = 0
        } else {
            $misses++
        }
        if ($misses -eq 2) {
            return
        }
        Start-Sleep -Milliseconds 100
    } while ($watch.Elapsed.TotalSeconds -lt 8)
    Skip-Case $reason
}

# Where the tray icon is once a click reaches it. A notification can lie over
# the hidden icons, and a right click on it offers to turn notifications off.
function Get-UncoveredTrayIcon {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    do {
        $icon = Find-TrayIcon
        Assert-That $icon 'the tray icon went away'
        $top = [Desktop]::WindowAt(($icon.Left + $icon.Right) / 2, ($icon.Top + $icon.Bottom) / 2)
        if ($top -eq (Get-TrayOverflow) -or $top -eq (Get-Taskbar).Handle) {
            return $icon
        }
        Start-Sleep -Milliseconds 100
    } while ($watch.Elapsed.TotalSeconds -lt 20)
    Skip-Case 'something covers the tray icon, such as a notification'
}

function Close-TrayOverflow {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    while ($overflow = Get-TrayOverflow) {
        if ($watch.Elapsed.TotalSeconds -gt 3) {
            Write-Host '     the hidden icons are still open' -ForegroundColor Yellow
            return
        }
        # The key goes to the window in front, and Windows may refuse to change it.
        [void][Desktop]::SetForegroundWindow($overflow)
        if ([Desktop]::GetForegroundWindow() -eq $overflow) {
            Send-Key $VK_ESCAPE
        }
        Start-Sleep -Milliseconds 200
    }
}

# --- The app -----------------------------------------------------------------

# Starts the app with one simulated mouse, a clean sample folder and
# $Preferences as the lines of its app.txt, and waits for its window.
function Start-App([string[]]$Arguments = @(), [string[]]$Preferences = @()) {
    $folder = Join-Path ([IO.Path]::GetTempPath()) 'MyGearPanel-sample'
    if (Test-Path $folder) {
        Remove-Item $folder -Recurse -Force
    }
    New-Item -ItemType Directory $folder | Out-Null
    # An empty file would count as damaged.
    if ($Preferences) {
        Set-Content (Join-Path $folder 'app.txt') $Preferences -Encoding Ascii
    }

    $start = New-Object Diagnostics.ProcessStartInfo $Exe, ((@('--sample-devices') + $Arguments) -join ' ')
    $start.UseShellExecute = $false
    $start.RedirectStandardInput = $true
    $start.RedirectStandardError = $true
    $script:app = [Diagnostics.Process]::Start($start)
    $script:appMessages = $app.StandardError.ReadToEndAsync()

    [void](Wait-Until 'the window of the app' { $app.HasExited -or (Get-AppWindow) })
    Assert-That (-not $app.HasExited) 'the app did not start'
}

# Sends one line to the simulated mice, such as `1 15` or `1 off`.
function Send-Command([string]$Line) {
    $app.StandardInput.WriteLine($Line)
}

# Closes the app of the case, if it still runs, and saves what it wrote to
# standard error as $Name.log. Returns a message if it did not end.
function Stop-App([string]$Name) {
    if (-not $app) {
        return
    }
    Stop-Process -Id $app.Id -Force -ErrorAction SilentlyContinue
    if ($app.WaitForExit(5000)) {
        try {
            Assert-That ($appMessages.Wait(5000)) 'its messages did not end'
            [IO.File]::WriteAllText((Join-Path $Out "$Name.log"), $appMessages.Result)
        } catch {
            Write-Host "     cannot write $Name.log: $_" -ForegroundColor Yellow
        }
    } else {
        "the app (process $($app.Id)) did not end"
    }
    $app.Dispose()
    $script:app = $null
}

# Waits for the one widget of the app.
function Wait-Widget([double]$Seconds = 10) {
    Wait-Until 'one visible widget on the taskbar' {
        $found = @(Get-Widgets)
        if ($found.Count -eq 1 -and $found[0].Visible) {
            $found[0]
        }
    } $Seconds
}

function Wait-AppWindow([bool]$Visible) {
    $state = if ($Visible) { 'visible' } else { 'hidden' }
    [void](Wait-Until "the window of the app to be $state" { (Get-AppWindow).Visible -eq $Visible })
}

function Invoke-WidgetClick {
    Invoke-ClickInside (Wait-Widget).Rect
}

# The picture of the only widget once it no longer moves or changes.
function Get-WidgetPicture {
    Move-PointerAway
    $last = @{ Picture = Get-Picture (Wait-Widget).Rect }
    Wait-Until 'a widget that stays the same' {
        Start-Sleep -Milliseconds 200
        $picture = Get-Picture (Wait-Widget).Rect
        $same = (Compare-Picture $last.Picture $picture) -eq 0
        $last.Picture = $picture
        if ($same) {
            $picture
        }
    }
}

# Waits until the widget looks different from $Before ($Changed), or like it,
# and still does once it no longer changes.
function Wait-WidgetPicture($Before, [bool]$Changed) {
    $what = if ($Changed) { 'the widget to look different' } else { 'the widget to look as before' }
    [void](Wait-Until $what {
        $share = Compare-Picture $Before (Get-Picture (Wait-Widget).Rect)
        ($share -ge $ChangedShare) -eq $Changed
    })
    $share = Compare-Picture $Before (Get-WidgetPicture)
    Assert-That (($share -ge $ChangedShare) -eq $Changed) "expected $what, but it did so only for a moment"
}

# --- Cases -------------------------------------------------------------------

Add-Case 'widget-visible' 'the widget is on the taskbar, left of the notification area' {
    Start-App
    $widget = (Wait-Widget).Rect
    $taskbar = Get-Taskbar
    $bar = $taskbar.Rect
    $area = [Desktop]::FindWindows($taskbar.Handle, 'TrayNotifyWnd', 0) | Select-Object -First 1
    Assert-That $area 'the taskbar has no notification area'
    $tray = [Desktop]::GetRect($area)

    $inside = $widget.Left -ge $bar.Left -and $widget.Top -ge $bar.Top -and
        $widget.Right -le $bar.Right -and $widget.Bottom -le $bar.Bottom
    Assert-That $inside "the widget $widget is not inside the taskbar $bar"
    Assert-That ($widget.Right -le $tray.Left) "the widget $widget covers the notification area $tray"
}

Add-Case 'widget-click' 'clicks on the widget show, hide and show the window' {
    Start-App -Arguments '--hidden'
    # The window would show before the devices are found.
    [void](Wait-Widget)
    Assert-That (-not (Get-AppWindow).Visible) 'the window is visible after a hidden start'

    Invoke-WidgetClick
    Wait-AppWindow $true
    # A click hides only a window that is in front.
    [void](Wait-Until 'the window of the app to be in front' { (Get-AppWindow).InFront })
    Invoke-WidgetClick
    Wait-AppWindow $false
    Invoke-WidgetClick
    Wait-AppWindow $true
}

Add-Case 'close-keeps-running' 'closing the window keeps the app and its widget' {
    Start-App
    Wait-AppWindow $true
    [void](Wait-Widget)

    $WM_CLOSE = 0x0010
    [void][Desktop]::PostMessage((Get-AppWindow).Handle, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero)
    Wait-AppWindow $false

    # Ending takes the app up to a second, so give it time to go wrong.
    Start-Sleep -Seconds 2
    Assert-That (-not $app.HasExited) 'the app ended'
    [void](Wait-Widget)
}

Add-Case 'battery-change' 'the widget changes with the battery level, and back' {
    Start-App -Arguments '--hidden'
    $before = Get-WidgetPicture

    Send-Command '1 40'
    Wait-WidgetPicture $before $true

    # The level a simulated mouse starts with.
    Send-Command '1 85'
    Wait-WidgetPicture $before $false
}

# The tray cases come before low-battery: its notification covers the icons.
Add-Case 'exit-no-icon' 'Exit in the tray menu ends the app and takes the icon away' {
    # Mouse 1 is ffff:0001; without its widget the app needs the icon.
    Start-App -Arguments '--hidden' -Preferences 'taskbar.ffff:0001 = false'
    [void](Wait-Until 'the tray icon' { Find-TrayIcon })

    Invoke-ClickInside (Get-UncoveredTrayIcon) -Right
    [void](Wait-Until 'the menu of the tray icon' {
        $menu = [Desktop]::FindWindows([IntPtr]::Zero, '#32768', $app.Id) | Select-Object -First 1
        # The keys go to the window in front.
        $menu -and [Desktop]::IsWindowVisible($menu) -and (Get-AppWindow).InFront
    })
    # Up from the top selects the last entry, Exit.
    Send-Key $VK_UP
    Send-Key $VK_RETURN

    Assert-That ($app.WaitForExit(10000)) 'the app still runs 10 s after Exit'
    Assert-That ($app.ExitCode -eq 0) "the app ended with exit code $($app.ExitCode)"
    # Windows also drops the icon of a process that was killed, so this cannot
    # tell who removed it.
    [void](Wait-Until 'the tray icon to go away' { -not (Find-TrayIcon) })
}

Add-Case 'more-than-fit' 'widgets fill the taskbar without overlap, the tray icon stands for the rest' {
    $mostMice = 30
    Start-App -Arguments '--hidden'
    [void](Wait-Widget)
    [void](Wait-Until 'no tray icon while the widget is there' { -not (Find-TrayIcon) })

    $mice = 1
    $allPlaced = { @(Get-Widgets | Where-Object { $_.Visible }).Count -eq $mice }
    do {
        if ($mice -eq $mostMice) {
            Skip-Case "the taskbar has room for $mostMice widgets"
        }
        Send-Command 'add'
        $mice++
        # A mouse that does not fit has a hidden widget.
        [void](Wait-Until "the widget of mouse $mice" { @(Get-Widgets).Count -eq $mice })
        [void](Wait-Until "a place for mouse $mice or the tray icon" { (& $allPlaced) -or (Find-TrayIcon) })
        # The icon may show only until the widget has its place.
        for ($reads = 0; $reads -lt 5 -and -not (& $allPlaced); $reads++) {
            Start-Sleep -Milliseconds 200
        }
    } while (& $allPlaced)

    $placed = @(Get-Widgets | Where-Object { $_.Visible })
    Assert-That ($placed.Count -lt $mice) 'the last widget got its place late'
    Assert-That ($placed.Count -gt 0) "none of the $mice widgets shows"
    for ($i = 1; $i -lt $placed.Count; $i++) {
        $left, $right = $placed[$i - 1].Rect, $placed[$i].Rect
        Assert-That ($left.Right -le $right.Left) "the widgets $left and $right overlap"
    }
    [void](Wait-Until 'the tray icon' { Find-TrayIcon })
}

Add-Case 'low-battery' 'the widget changes at 15 %; screenshot of the notification' {
    Start-App -Arguments '--hidden'
    $start = Get-WidgetPicture
    Send-Command '1 21'
    Wait-WidgetPicture $start $true
    $before = Get-WidgetPicture

    Send-Command '1 15'

    Wait-WidgetPicture $before $true
    # The notification slides in; nothing tells when it is there.
    Start-Sleep -Seconds 2
    Save-Screen 'low-battery'
    Add-Note 'low-battery' 'does the widget have its low battery colour, and does one notification show?'
}

Add-Case 'device-lost' 'the widget of a lost mouse stays in place, muted, until it is back' {
    Start-App -Arguments '--hidden'
    $before = Get-WidgetPicture
    $place = (Wait-Widget).Rect

    Send-Command '1 off'
    Wait-WidgetPicture $before $true
    $lost = (Wait-Widget).Rect
    Assert-That ("$lost" -eq "$place") "the widget moved from $place to $lost"
    Save-Screen 'device-lost'
    Add-Note 'device-lost' 'is the widget muted, without a fill, and does it keep its level?'

    Send-Command '1 on'
    Wait-WidgetPicture $before $false
}

Add-Case 'second-launch' 'a second start shows the hidden window and ends' {
    Start-App -Arguments '--hidden'
    # Without the first copy the second would run as the real app. If that
    # happens after this check, the empty folder keeps the real settings safe.
    Assert-That (-not $app.HasExited) 'the first copy ended'
    $realAppData = $env:APPDATA
    $emptyFolder = Join-Path ([IO.Path]::GetTempPath()) "MyGearPanel-ui-check-$PID"
    New-Item -ItemType Directory -Force $emptyFolder | Out-Null

    $second = $null
    try {
        $env:APPDATA = $emptyFolder
        # Start-Process would lose the exit code in Windows PowerShell.
        $start = New-Object Diagnostics.ProcessStartInfo $Exe
        $start.UseShellExecute = $false
        $second = [Diagnostics.Process]::Start($start)
        Assert-That ($second.WaitForExit(10000)) 'the second copy still runs after 10 s'
        Assert-That ($second.ExitCode -eq 0) "the second copy ended with exit code $($second.ExitCode)"
    } finally {
        $env:APPDATA = $realAppData
        if ($second -and -not $second.HasExited) {
            Stop-Process -Id $second.Id -Force -ErrorAction SilentlyContinue
            [void]$second.WaitForExit(5000)
        }
        Remove-Item $emptyFolder -Recurse -Force -ErrorAction SilentlyContinue
    }

    Wait-AppWindow $true
    $running = @(Get-Process ([IO.Path]::GetFileNameWithoutExtension($Exe)) -ErrorAction SilentlyContinue |
        Where-Object { $_.SessionId -eq $app.SessionId })
    Assert-That ($running.Count -eq 1 -and $running[0].Id -eq $app.Id) "$($running.Count) copies run, expected only the first"
}

# Last: the desktop needs a while to settle after it.
Add-Case 'explorer-restart' 'the widget is back after Explorer restarts (needs -AllowDesktopChanges)' {
    if (-not $AllowDesktopChanges) {
        Skip-Case 'it restarts Explorer; allow it with -AllowDesktopChanges'
    }
    Start-App -Arguments '--hidden'
    [void](Wait-Widget)
    $old = (Get-Taskbar).Handle
    $isNew = { $taskbar = Get-Taskbar; $taskbar -and $taskbar.Handle -ne $old }

    $session = $app.SessionId
    $getExplorer = { Get-Process explorer -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq $session } }

    $stopped = @(& $getExplorer)
    try {
        $stopped | Stop-Process -Force
        try {
            [void](Wait-Until 'Windows to restart Explorer' $isNew)
        } catch {
            Start-Process explorer.exe
            [void](Wait-Until 'the new taskbar' $isNew)
        }
    } finally {
        # Also after Ctrl+C: never leave the desktop without a taskbar. A
        # process that is still ending does not count.
        $stopped | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue
        if (-not (& $getExplorer)) {
            Start-Process explorer.exe
        }
    }

    [void](Wait-Widget -Seconds 20)
}

# --- Run ---------------------------------------------------------------------

# `powershell -File` passes `a,b` as one string.
$names = @($Case -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
$unknown = @($names | Where-Object { -not $cases.Contains($_) })
if ($unknown.Count -gt 0) {
    Stop-Script "Unknown case(s): $($unknown -join ', '). Known: $(@($cases.Keys) -join ', ')"
}
if ($names.Count -eq 0) {
    $names = @($cases.Keys)
}
if ($List) {
    foreach ($name in $names) {
        Write-Host ('{0,-20} {1}' -f $name, $cases[$name].Description)
    }
    exit 0
}

$root = Split-Path $PSScriptRoot -Parent
$build = -not $Exe
if ($build) {
    $Exe = Join-Path $root 'target/release/mygearpanel.exe'
} elseif (-not (Test-Path $Exe -PathType Leaf)) {
    Stop-Script "$Exe not found."
}
if (-not $Out) {
    $Out = Join-Path $root 'target/ui-check'
}
# .NET does not follow the location of PowerShell.
$Exe = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Exe)
$Out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Out)

Initialize-Desktop
if ([Desktop]::FindWindows([IntPtr]::Zero, 'MyGearPanelWindow', 0).Count -gt 0) {
    Stop-Script 'MyGearPanel is already running. Close it first (Exit in its menu).'
}

if (-not $Yes) {
    Write-Host "This runs $($names.Count) case(s) on this desktop; all of them take about 20 seconds."
    Write-Host 'It moves the mouse, clicks and presses keys: do not touch the mouse or keyboard until it ends.'
    if ($AllowDesktopChanges -and $names -contains 'explorer-restart') {
        Write-Host 'It also restarts Explorer, which closes its folder windows.'
    }
    if ($build) {
        Write-Host 'It builds a release first, which can take minutes.'
    }
    if ((Read-Host 'Type yes to start') -ne 'yes') {
        Stop-Script 'Not started.'
    }
}

if ($build) {
    Set-Location $root
    cargo build --release --locked -q -p mygearpanel-app
    if ($LASTEXITCODE -ne 0) {
        Stop-Script 'The build failed.'
    }
}
New-Item -ItemType Directory -Force $Out | Out-Null

$passed = 0
$failed = 0
$skipped = 0
foreach ($name in $names) {
    $notes = @()
    $skipReason = $null
    $failure = $null
    $notEnded = $null
    $failurePicture = "$name-failed"
    Remove-Item (Join-Path $Out "$failurePicture.png") -ErrorAction SilentlyContinue
    try {
        & $cases[$name].Body | Out-Null
    } catch {
        if (-not $skipReason) {
            $failure = "$_"
        }
        if ($failure -and $app -and $app.HasExited) {
            $failure += " (the app ended with exit code $($app.ExitCode), see $name.log)"
        }
        if ($failure) {
            try { Save-Screen $failurePicture } catch { $failure += "; no screenshot: $_" }
        }
    } finally {
        # Also after Ctrl+C.
        $notEnded = Stop-App $name
        Close-TrayOverflow
    }

    if ($failure -or $notEnded) {
        $failed++
        Write-Host "FAIL $name - $(@($failure, $notEnded | Where-Object { $_ }) -join '; ')" -ForegroundColor Red
    } elseif ($skipReason) {
        $skipped++
        Write-Host "SKIP $name - $skipReason" -ForegroundColor Yellow
    } else {
        $passed++
        Write-Host "PASS $name" -ForegroundColor Green
    }
    foreach ($note in $notes) {
        Write-Host "     $note"
    }
}
Write-Host "$passed passed, $failed failed, $skipped skipped"
if ($failed -gt 0) {
    exit 1
}
exit 0
