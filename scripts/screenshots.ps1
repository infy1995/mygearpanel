# Renders the main page, the main page with sample devices (`--sample-devices`,
# no hardware needed: the mouse connected, with a low battery, charging, not
# connected, `several` devices, and every tab of a headset), the page without
# devices, the page with all devices (two, three, six and every state), the settings
# page
# and the widget gallery in every language to PNG files with
# `mygearpanel-app --screenshot`, so the look can be
# reviewed without opening a window. CI uploads them as the "screenshots"
# artifact.
#
# A runner without the Windows 11 icon font still renders (the app falls back
# to another font); only an error exit of the app or a missing PNG fails.
#
# Usage (from PowerShell, in the repository):
#   cargo build --release --locked -p mygearpanel-app
#   .\scripts\screenshots.ps1                 PNGs go to target/screenshots
#   .\scripts\screenshots.ps1 <path-to-exe>   use another build
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$exe = if ($args.Count -gt 0) { $args[0] } else { 'target/release/mygearpanel.exe' }
if (-not (Test-Path $exe)) {
    [Console]::Error.WriteLine("$exe not found. Build it first: cargo build --release --locked -p mygearpanel-app")
    exit 2
}
$outDir = 'target/screenshots'
New-Item -ItemType Directory -Force $outDir | Out-Null

$pages = [ordered]@{
    main = @()
    mouse = @('--sample-devices')
    'mouse-buttons' = @('--sample-devices', 'connected', '--tab', '1')
    'mouse-battery' = @('--sample-devices', 'connected', '--tab', '2')
    'mouse-device' = @('--sample-devices', 'connected', '--tab', '3')
    'mouse-low-battery' = @('--sample-devices', 'low-battery')
    'mouse-charging' = @('--sample-devices', 'charging')
    'mouse-not-connected' = @('--sample-devices', 'not-connected')
    'mouse-buttons-left-out' = @('--sample-devices', 'mouse-buttons-left-out')
    'mouse-levels' = @('--sample-devices', 'mouse-levels')
    'mouse-memory' = @('--sample-devices', 'mouse-memory')
    several = @('--sample-devices', 'several')
    'no-devices' = @('--sample-devices', 'no-devices')
    'desk-2' = @('--sample-devices', 'bar-2', '--desk')
    'desk-3' = @('--sample-devices', 'several', '--desk')
    'desk-6' = @('--sample-devices', 'bar-6', '--desk')
    'desk-all-states' = @('--sample-devices', 'bar-all-states', '--desk')
    failure = @('--sample-devices', 'failure')
    'bar-10' = @('--sample-devices', 'bar-10')
    'bar-all-states' = @('--sample-devices', 'bar-all-states')
    'headset-sound' = @('--sample-devices', 'headset')
    'headset-microphone' = @('--sample-devices', 'headset', '--tab', '1')
    'headset-controls' = @('--sample-devices', 'headset', '--tab', '2')
    'headset-battery' = @('--sample-devices', 'headset', '--tab', '3')
    'headset-device' = @('--sample-devices', 'headset', '--tab', '4')
    'headset-attention' = @('--sample-devices', 'headset-attention')
    'headset-off' = @('--sample-devices', 'headset-off')
    'headset-simple-sound' = @('--sample-devices', 'headset-simple')
    'headset-simple-microphone' = @('--sample-devices', 'headset-simple', '--tab', '1')
    'headset-simple-device' = @('--sample-devices', 'headset-simple', '--tab', '3')
    'headset-simple-off' = @('--sample-devices', 'headset-simple-off')
    'headset-changed-preset' = @('--sample-devices', 'headset-changed-preset')
    settings = @('--settings')
    'settings-start-blocked' = @('--sample-devices', 'start-blocked')
    gallery = @('--gallery')
}
$failed = $false
foreach ($lang in 'en', 'pl') {
    foreach ($page in $pages.Keys) {
        $png = Join-Path $outDir "$page-$lang.png"
        Remove-Item $png -ErrorAction SilentlyContinue
        $arguments = @('--screenshot', $png, '--lang', $lang) + $pages[$page]
        # The release build is a GUI program: `&` would not wait for it and
        # would not get its exit code, Start-Process -Wait does both.
        $process = Start-Process -FilePath $exe -ArgumentList $arguments -Wait -PassThru -NoNewWindow
        if ($process.ExitCode -ne 0 -or -not (Test-Path $png)) {
            Write-Host "FAIL $png (exit code $($process.ExitCode))" -ForegroundColor Red
            $failed = $true
            continue
        }
        Write-Host "OK   $png"
    }
}
if ($failed) {
    exit 1
}
