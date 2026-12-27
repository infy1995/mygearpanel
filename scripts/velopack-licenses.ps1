# Writes assets/licenses/velopack-programs.txt: the notices of the libraries
# in Setup.exe and Update.exe. These programs come ready-made with Velopack,
# so our own dependencies do not list what is in them; Velopack's source does.
#
# Run it whenever the `velopack` crate changes (docs/RELEASING.md, "Updating
# Velopack"). It needs git and a network connection: it reads the source of
# the version in Cargo.lock from GitHub, into target/velopack-<version>.
#
# Usage (from PowerShell, in the repository):
#   .\scripts\velopack-licenses.ps1
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot -Parent)
. ./scripts/license-texts.ps1

$target = 'x86_64-pc-windows-msvc'
$own = cargo metadata --format-version 1 --locked --filter-platform $target | ConvertFrom-Json
$version = ($own.packages | Where-Object name -eq 'velopack').version
$source = "target/velopack-$version"
if (-not (Test-Path $source)) {
    git -c advice.detachedHead=false clone --quiet --depth 1 --branch $version https://github.com/velopack/velopack $source
}

$manifest = "$source/Cargo.toml"
$metadata = cargo metadata --manifest-path $manifest --format-version 1 --locked --filter-platform $target | ConvertFrom-Json
# The feature `windows` and the package are the ones Velopack builds its
# Windows programs with. No build or macro crates: they are not in the programs.
$shipped = cargo tree --manifest-path $manifest -p velopack_bins --features windows --target $target -e 'normal,no-proc-macro' --prefix none --format '{p}' --locked |
    ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } |
    Sort-Object -Unique

$licenses = Get-LicenseSections $shipped $metadata.packages
$parts = @(
    "Velopack $version`n`n" +
    "The installer and the updater (Setup.exe, Update.exe) are programs of Velopack.`n" +
    'They contain the third-party software listed here.'
) + $licenses.Sections
$file = 'assets/licenses/velopack-programs.txt'
# LF on every system, like the texts themselves.
Set-Content $file (($parts -join "`n`n") + "`n") -Encoding utf8NoBOM -NoNewline
Write-Host "$file`: notices of $($licenses.Count) crates, $($licenses.Sections.Count) different texts"
