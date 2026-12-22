# Adds the section of a new release to CHANGELOG.md, generated with git-cliff
# from the commits since the last normal release (test releases do not count,
# see cliff.toml). Read and edit it afterwards (docs/RELEASING.md); this script
# changes nothing else.
#
# Usage (from PowerShell, in the repository):
#   .\scripts\changelog.ps1 0.2.0
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

if ($args.Count -ne 1 -or $args[0] -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$') {
    [Console]::Error.WriteLine('Usage: .\scripts\changelog.ps1 <version>, e.g. 0.2.0 (without "v").')
    exit 2
}
if (-not (Get-Command git-cliff -ErrorAction SilentlyContinue)) {
    [Console]::Error.WriteLine('git-cliff not found. Install it with: cargo install --locked git-cliff')
    exit 1
}

git cliff --unreleased --tag "v$($args[0])" --prepend CHANGELOG.md
exit $LASTEXITCODE
