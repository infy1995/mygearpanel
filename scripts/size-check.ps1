# Prints the size of the release executable of the app, which the installer
# and every update download. It fails nothing: what counts is what the app
# uses while it runs (CONTRIBUTING.md, "Stay light"). CI runs this after the
# release build, so that a sudden jump can be seen.
#
# Usage (from PowerShell, in the repository):
#   cargo build --release --locked -p mygearpanel-app
#   .\scripts\size-check.ps1                 prints target/release/mygearpanel.exe
#   .\scripts\size-check.ps1 <path-to-exe>   prints another file
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$path = if ($args.Count -gt 0) { $args[0] } else { 'target/release/mygearpanel.exe' }
if (-not (Test-Path $path)) {
    [Console]::Error.WriteLine("$path not found. Build it first: cargo build --release --locked -p mygearpanel-app")
    exit 2
}

$size = (Get-Item $path).Length
Write-Host ('{0}: {1:N2} MiB ({2:N0} bytes)' -f $path, ($size / (1024 * 1024)), $size)
