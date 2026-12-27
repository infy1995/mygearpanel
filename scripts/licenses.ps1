# Collects the license texts that must go with mygearpanel.exe: the license
# of MyGearPanel and the notices of everything built into the executable. The
# release workflow puts them next to the app, so the installer, the updates
# and the portable zip carry them. CI runs it, too, so that a new dependency
# without a license file is noticed before a release.
#
# Writes to the folder:
#   LICENSE.txt               the license of MyGearPanel
#   THIRD-PARTY-NOTICES.txt   every crate in the executable, with its texts
#   VELOPACK-NOTICES.txt      Velopack's installer and updater, a copy of
#                             assets/licenses/velopack-programs.txt
#   RUST-LIBRARY-NOTICES.html the Rust standard library, from the toolchain
#
# A crate that ships no license file needs its text in assets/licenses/<crate>.txt,
# taken from its repository; without one the script fails.
#
# Usage (from PowerShell, in the repository):
#   .\scripts\licenses.ps1            writes to target/licenses
#   .\scripts\licenses.ps1 <folder>   writes to another folder
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Split-Path $PSScriptRoot -Parent)
. ./scripts/license-texts.ps1

$target = 'x86_64-pc-windows-msvc'
$folder = if ($args.Count -gt 0) { $args[0] } else { 'target/licenses' }
New-Item -ItemType Directory -Force $folder | Out-Null

$metadata = cargo metadata --format-version 1 --locked --filter-platform $target | ConvertFrom-Json

# Only what ends up in the executable: no build, test or macro crates.
$shipped = cargo tree -p mygearpanel-app --target $target -e 'normal,no-proc-macro' --prefix none --format '{p}' --locked |
    ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } |
    Sort-Object -Unique

$licenses = Get-LicenseSections $shipped $metadata.packages
$parts = @(
    "MyGearPanel contains the third-party software listed here. The installer and the`n" +
    "updater (Setup.exe, Update.exe) are part of Velopack, see `"velopack`" below and`n" +
    "VELOPACK-NOTICES.txt.`n" +
    'The notices of the Rust standard library are in RUST-LIBRARY-NOTICES.html.'
) + $licenses.Sections
Set-Content "$folder/THIRD-PARTY-NOTICES.txt" ($parts -join "`n`n") -Encoding utf8NoBOM
Copy-Item LICENSE "$folder/LICENSE.txt"
Copy-Item assets/licenses/velopack-programs.txt "$folder/VELOPACK-NOTICES.txt"
Copy-Item (Join-Path (rustc --print sysroot) 'share/doc/rust/COPYRIGHT-library.html') "$folder/RUST-LIBRARY-NOTICES.html"
Write-Host "$folder`: notices of $($licenses.Count) crates, $($licenses.Sections.Count) different texts"
