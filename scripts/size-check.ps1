# Fails when the release executable of the app is larger than the size
# budget. The installer and every update download it, so it must not grow
# by accident. CI runs this after the release build.
#
# The budget lives only here ($BudgetMiB). Raising it is a deliberate
# decision: its own commit, with the reason in the message
# (CONTRIBUTING.md, "Guardrails").
#
# Usage (from PowerShell, in the repository):
#   cargo build --release --locked -p mygearpanel-app
#   .\scripts\size-check.ps1                 checks target/release/mygearpanel.exe
#   .\scripts\size-check.ps1 <path-to-exe>   checks another file
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$BudgetMiB = 3.75

$path = if ($args.Count -gt 0) { $args[0] } else { 'target/release/mygearpanel.exe' }
if (-not (Test-Path $path)) {
    [Console]::Error.WriteLine("$path not found. Build it first: cargo build --release --locked -p mygearpanel-app")
    exit 2
}

$MiB = 1024 * 1024
$size = (Get-Item $path).Length
$limit = [long]($BudgetMiB * $MiB)
$headroom = $limit - $size
Write-Host ('{0}: {1:N2} MiB ({2:N0} bytes), budget {3:N2} MiB, headroom {4:N2} MiB ({5:P0})' -f
    $path, ($size / $MiB), $size, $BudgetMiB, ($headroom / $MiB), ($headroom / $limit))
if ($size -gt $limit) {
    Write-Host 'FAIL size budget exceeded' -ForegroundColor Red
    exit 1
}
Write-Host 'OK   size budget' -ForegroundColor Green
