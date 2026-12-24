# Collects the license texts that must go with mygearpanel.exe: the license
# of MyGearPanel and the notices of everything built into the executable. The
# release workflow puts them next to the app, so the installer, the updates
# and the portable zip carry them. CI runs it, too, so that a new dependency
# without a license file is noticed before a release.
#
# Writes to the folder:
#   LICENSE.txt               the license of MyGearPanel
#   THIRD-PARTY-NOTICES.txt   every crate in the executable, with its texts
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

$target = 'x86_64-pc-windows-msvc'
$folder = if ($args.Count -gt 0) { $args[0] } else { 'target/licenses' }
New-Item -ItemType Directory -Force $folder | Out-Null

$metadata = cargo metadata --format-version 1 --locked --filter-platform $target | ConvertFrom-Json
$packages = @{}
foreach ($package in $metadata.packages) {
    $packages["$($package.name) v$($package.version)"] = $package
}

# Only what ends up in the executable: no build, test or macro crates.
$shipped = cargo tree -p mygearpanel-app --target $target -e 'normal,no-proc-macro' --prefix none --format '{p}' --locked |
    ForEach-Object { ($_ -split ' ')[0..1] -join ' ' } |
    Sort-Object -Unique

# Many crates carry the same text: print each text once, below the names of
# all crates that use it.
$texts = [ordered]@{}
$missing = @()
$count = 0
foreach ($name in $shipped) {
    $package = $packages[$name]
    if (-not $package) { throw "cargo metadata does not know $name" }
    # Our own crates have no source; LICENSE.txt covers them.
    if (-not $package.source) { continue }
    $count++
    $files = @(Get-ChildItem (Split-Path $package.manifest_path) -File |
            Where-Object Name -Match '^(LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE)')
    if ($files.Count -eq 0) {
        $own = "assets/licenses/$($package.name).txt"
        if (-not (Test-Path $own)) { $missing += $name; continue }
        $files = @(Get-Item $own)
    }
    foreach ($file in $files) {
        $text = ((Get-Content $file.FullName -Raw -Encoding utf8) -replace "`r`n", "`n").Trim()
        if (-not $texts.Contains($text)) { $texts[$text] = [System.Collections.Generic.List[string]]::new() }
        $texts[$text].Add("$name ($($package.license)), $($file.Name)")
    }
}
if ($missing.Count -gt 0) {
    [Console]::Error.WriteLine("no license file in: $($missing -join ', '). Add assets/licenses/<crate>.txt with the text from the crate's repository.")
    exit 1
}

$line = '=' * 78
$parts = @(
    "MyGearPanel contains the third-party software listed here. The installer and the`n" +
    "updater (Setup.exe, Update.exe) are part of Velopack, see `"velopack`" below.`n" +
    'The notices of the Rust standard library are in RUST-LIBRARY-NOTICES.html.'
)
foreach ($text in $texts.Keys) {
    $parts += "$line`n$($texts[$text] -join "`n")`n$line`n`n$text"
}
Set-Content "$folder/THIRD-PARTY-NOTICES.txt" ($parts -join "`n`n") -Encoding utf8NoBOM
Copy-Item LICENSE "$folder/LICENSE.txt"
Copy-Item (Join-Path (rustc --print sysroot) 'share/doc/rust/COPYRIGHT-library.html') "$folder/RUST-LIBRARY-NOTICES.html"
Write-Host "$folder`: notices of $count crates, $($texts.Count) different texts"
