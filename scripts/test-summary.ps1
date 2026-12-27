# Turns the output of `cargo test` into Markdown for the summary of a CI job:
# the totals, the names of the tests that failed, and a closed table by crate.
# It only shows the results; the step that runs the tests fails by itself.
#
# Usage (from PowerShell 5.1 or 7, in the repository):
#   .\scripts\test-summary.ps1 -Log target\test.log -Title Windows
#
# The log needs stdout and stderr of `cargo test` in one stream, not `-q`: the
# lines "Running" and "Doc-tests" say which crate the next result belongs to.
#
# Exit code: 0, also when tests failed; 2 without the log.
param(
    [Parameter(Mandatory)][string]$Log,
    [Parameter(Mandatory)][string]$Title
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path $Log)) {
    [Console]::Error.WriteLine("$Log not found.")
    exit 2
}

$invariant = [Globalization.CultureInfo]::InvariantCulture
function Format-Count([int]$Number) { $Number.ToString('N0', $invariant).Replace(',', ' ') }

$green = [char]::ConvertFromUtf32(0x2705)
$red = [char]::ConvertFromUtf32(0x274C)
$skipped = [char]::ConvertFromUtf32(0x23ED) + [char]::ConvertFromUtf32(0xFE0F)

$crates = [ordered]@{}
$failures = @()
$unfinished = @()
$seconds = 0.0
$crate = $null
# Whether the test program of $crate has not told its result yet.
$waiting = $false
# Whether cargo says that a test program failed: one can also crash after its
# result.
$cargoError = $false
# The names after the last "failures:"; $null outside of such a list.
$names = $null

function Get-Crate([string]$Name) {
    if (-not $crates.Contains($Name)) {
        $crates[$Name] = [pscustomobject]@{ Name = $Name; Passed = 0; Failed = 0; Ignored = 0 }
    }
    $crates[$Name]
}

foreach ($line in [IO.File]::ReadAllLines((Resolve-Path $Log).ProviderPath)) {
    $line = $line -replace "$([char]27)\[[0-9;]*m", ''
    $next = $null
    if ($line -match '^\s+Running .*\((.+)\)$') {
        $path = $Matches[1]
        $next = if ($path -match '[\\/]build[\\/]([^\\/]+)[\\/]') {
            $Matches[1]
        } else {
            # Another layout of the target folder names only the program.
            ($path -split '[\\/]')[-1] -replace '(-[0-9a-f]{16})?(\.exe)?$', ''
        }
    } elseif ($line -match '^\s+Doc-tests (\S+)') {
        $next = $Matches[1].Replace('_', '-')
    }
    if ($next) {
        if ($waiting) { $unfinished += $crate }
        $crate = $next
        $waiting = $true
        $names = $null
    } elseif ($line -match '^test result: .*?(\d+) passed; (\d+) failed; (\d+) ignored;.*finished in ([\d.]+)s') {
        $row = Get-Crate $(if ($crate) { $crate } else { 'unknown' })
        $row.Passed += [int]$Matches[1]
        $row.Failed += [int]$Matches[2]
        $row.Ignored += [int]$Matches[3]
        $seconds += [double]::Parse($Matches[4], $invariant)
        if ($names) { $failures += $names }
        $names = $null
        $waiting = $false
    } elseif ($line -match '^error: (test failed|doctest failed|\d+ targets? failed)') {
        $cargoError = $true
    } elseif ($line -eq 'failures:') {
        $names = @()
    } elseif ($line.StartsWith('---- ')) {
        # The first list holds what the tests printed, not their names.
        $names = $null
    } elseif ($null -ne $names -and $line -match '^    (\S.*)$') {
        $names += $Matches[1]
    }
}
if ($waiting) { $unfinished += $crate }

if ($crates.Count -eq 0 -and -not $unfinished) {
    "### Tests on ${Title}: $red The tests did not run"
    ''
    'The log has no result, most likely because the code does not compile.'
    exit 0
}

$passed = ($crates.Values | Measure-Object Passed -Sum).Sum
$failed = ($crates.Values | Measure-Object Failed -Sum).Sum
$ignored = ($crates.Values | Measure-Object Ignored -Sum).Sum
$headline = if ($failed) {
    "$red $(Format-Count $failed) failed"
} elseif ($unfinished) {
    "$red not finished"
} elseif ($cargoError) {
    "$red cargo reported an error, see the step ``test``"
} else {
    "$green $(Format-Count $passed) passed"
}

"### Tests on ${Title}: $headline"
''
"| Passed | Failed | $skipped Ignored | Test time |"
'| ---: | ---: | ---: | ---: |'
"| $(Format-Count $passed) | $(Format-Count $failed) | $(Format-Count $ignored) | $($seconds.ToString('0.0', $invariant)) s |"
''
foreach ($name in $failures) { "- $red ``$name``" }
foreach ($name in $unfinished) { "- $red ``$name`` did not finish: a test program ended without a result" }
if ($failures -or $unfinished) { '' }
"<details><summary>By crate</summary>"
''
'| Crate | Passed | Failed | Ignored |'
'| --- | ---: | ---: | ---: |'
foreach ($row in $crates.Values | Sort-Object @{ Expression = { $_.Passed + $_.Failed }; Descending = $true }, Name) {
    "| ``$($row.Name)`` | $(Format-Count $row.Passed) | $(Format-Count $row.Failed) | $(Format-Count $row.Ignored) |"
}
''
'</details>'
exit 0
