# Runs every check on Windows, natively: fmt, clippy, test, doc, summaries.
# Linux has the same steps in scripts/check.sh (CI runs both), but for
# `summaries`: a Linux machine may have no PowerShell.
#
# Usage (from PowerShell, in the repository):
#   .\scripts\check.ps1          run all checks (the pre-push hook does)
#   .\scripts\check.ps1 --quick  fmt and clippy only (the pre-commit hook does)
#   .\scripts\check.ps1 --fix    format the code in place
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

if ($args -contains '--fix') {
    cargo fmt --all
    exit $LASTEXITCODE
}
$quick = $args.Count -eq 1 -and $args[0] -eq '--quick'
if ($args.Count -gt 0 -and -not $quick) {
    [Console]::Error.WriteLine("Unknown argument(s): $args. Use --quick, --fix or nothing.")
    exit 2
}

# Each step: name and the command to run. Warnings count as errors.
$env:RUSTDOCFLAGS = '-D warnings'
$steps = [ordered]@{
    fmt    = { cargo fmt --all --check }
    clippy = { cargo clippy --workspace --all-targets --locked -q -- -D warnings }
    test   = { cargo test --workspace --locked -q }
    doc    = { cargo doc --workspace --no-deps --locked -q }
    # Markdown links and docs/DEVICES.md (already part of `test`; named here so
    # a broken link is easy to spot).
    docs   = { cargo test --locked -q -p mygearpanel-core --test markdown_links -p mygearpanel-logitech --test devices_doc -p mygearpanel-steelseries --test devices_doc -p mygearpanel-turtlebeach --test devices_doc }
    summaries = { & (Join-Path $PSScriptRoot 'summaries-check.ps1') }
}

$names = if ($quick) { 'fmt', 'clippy' } else { $steps.Keys }
foreach ($name in $names) {
    Write-Host "==> $name"
    & $steps[$name]
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAIL $name" -ForegroundColor Red
        exit 1
    }
    Write-Host "OK   $name" -ForegroundColor Green
}
Write-Host 'ALL CHECKS PASSED' -ForegroundColor Green
