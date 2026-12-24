# Fails when a release executable needs the Visual C++ runtime
# (VCRUNTIME140.dll). A clean Windows does not have it, so MyGearPanel would
# not start there. .cargo/config.toml links the runtime statically, but a
# RUSTFLAGS environment variable silently replaces that setting. CI and the
# release workflow run this after the release build.
#
# The check looks for the name of the DLL in the file, in any case. The
# import table of an executable stores it as plain text.
#
# Usage (from PowerShell, in the repository):
#   cargo build --release --locked -p mygearpanel-app
#   .\scripts\runtime-check.ps1                 checks target/release/mygearpanel.exe
#   .\scripts\runtime-check.ps1 <path-to-exe>   checks another file
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$path = if ($args.Count -gt 0) { $args[0] } else { 'target/release/mygearpanel.exe' }
if (-not (Test-Path $path)) {
    [Console]::Error.WriteLine("$path not found. Build it first: cargo build --release --locked -p mygearpanel-app")
    exit 2
}

$bytes = [System.IO.File]::ReadAllBytes((Resolve-Path $path).ProviderPath)
$text = [System.Text.Encoding]::ASCII.GetString($bytes)
if ($text.IndexOf('VCRUNTIME140', [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
    Write-Host "FAIL $path needs the Visual C++ runtime (VCRUNTIME140)" -ForegroundColor Red
    exit 1
}
Write-Host "OK   $path does not need the Visual C++ runtime" -ForegroundColor Green
exit 0
