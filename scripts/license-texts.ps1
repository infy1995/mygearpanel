# Shared by licenses.ps1 and velopack-licenses.ps1, which load it with `.`.

# Collects the license files of crates and returns:
#   Count     how many crates of others there are
#   Sections  every different text once, below the names of all crates that use it
#
# `$Names` are "name vX.Y.Z", `$Packages` are the packages of `cargo metadata`.
# Files in subfolders count too: some crates contain code of other projects.
# A crate that ships no license file needs assets/licenses/<crate>.txt; the
# script fails without one.
function Get-LicenseSections([string[]]$Names, [object[]]$Packages) {
    $byName = @{}
    foreach ($package in $Packages) {
        $byName["$($package.name) v$($package.version)"] = $package
    }
    $texts = [ordered]@{}
    $missing = @()
    $count = 0
    foreach ($name in $Names) {
        $package = $byName[$name]
        if (-not $package) { throw "cargo metadata does not know $name" }
        # Crates of the workspace itself have no source.
        if (-not $package.source) { continue }
        $count++
        $root = Split-Path $package.manifest_path
        $files = @(Get-ChildItem $root -File |
                Where-Object Name -Match '^(LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE)')
        if ($files.Count -eq 0) {
            $own = "assets/licenses/$($package.name).txt"
            if (-not (Test-Path $own)) { $missing += $name; continue }
            $files = @(Get-Item $own)
        }
        $files += @(Get-ChildItem $root -Directory |
                Get-ChildItem -Recurse -File |
                Where-Object Name -Match '^(LICEN[CS]E|NOTICE)')
        foreach ($file in $files) {
            $text = ((Get-Content $file.FullName -Raw -Encoding utf8) -replace "`r`n", "`n").Trim()
            if (-not $texts.Contains($text)) { $texts[$text] = [System.Collections.Generic.List[string]]::new() }
            $label = if ($file.FullName.StartsWith($root)) {
                $file.FullName.Substring($root.Length + 1) -replace '\\', '/'
            } else {
                $file.Name
            }
            $texts[$text].Add("$name ($($package.license)), $label")
        }
    }
    if ($missing.Count -gt 0) {
        [Console]::Error.WriteLine("no license file in: $($missing -join ', '). Add assets/licenses/<crate>.txt with the text from the crate's repository.")
        exit 1
    }

    $line = '=' * 78
    $sections = foreach ($text in $texts.Keys) {
        "$line`n$($texts[$text] -join "`n")`n$line`n`n$text"
    }
    return @{ Count = $count; Sections = $sections }
}
