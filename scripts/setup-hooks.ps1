# Enables the repository's git hooks (.githooks/): commit-msg checks the
# commit message, pre-commit runs scripts/check.ps1 --quick, pre-push runs
# scripts/check.ps1. Run once after cloning.
#
# Usage (from PowerShell, in the repository):
#   .\scripts\setup-hooks.ps1
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

git config core.hooksPath .githooks
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}
Write-Host 'Hooks enabled: core.hooksPath = .githooks' -ForegroundColor Green
