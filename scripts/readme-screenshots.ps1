# Renders the pictures in README.md again, from sample devices (no hardware
# needed), to assets/screenshots. Run it when a page in them looks different,
# and look at the pictures before you commit them.
#
# Usage (from PowerShell, in the repository):
#   cargo build --release --locked -p mygearpanel-app
#   .\scripts\readme-screenshots.ps1
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$exe = 'target/release/mygearpanel.exe'
if (-not (Test-Path $exe)) {
    [Console]::Error.WriteLine("$exe not found. Build it first: cargo build --release --locked -p mygearpanel-app")
    exit 2
}

# `--window` cuts a long page off like a real window does, so the small pictures
# in the table are equally high.
$small = @('--size', '1100x800', '--window')
$pictures = [ordered]@{
    keyboard = @('--sample-devices', 'keyboard-blend', '--size', '1100x700', '--window')
    mouse = @('--sample-devices', 'connected') + $small
    headset = @('--sample-devices', 'headset') + $small
    macro = @('--sample-devices', 'keyboard-macro', '--tab', '1') + $small
    battery = @('--sample-devices', 'connected', '--tab', '1') + $small
}
foreach ($name in $pictures.Keys) {
    $png = "assets/screenshots/$name.png"
    Remove-Item $png -ErrorAction SilentlyContinue
    $arguments = @('--screenshot', $png, '--lang', 'en', '--scale', '150') + $pictures[$name]
    # The release build is a GUI program: `&` would not wait for it.
    $process = Start-Process -FilePath $exe -ArgumentList $arguments -Wait -PassThru -NoNewWindow
    if ($process.ExitCode -ne 0 -or -not (Test-Path $png)) {
        [Console]::Error.WriteLine("cannot render $png (exit code $($process.ExitCode))")
        exit 1
    }
    Write-Host "OK   $png"
}
