# Checks the scripts that write the summaries of CI (test-summary.ps1) with
# short sample logs. Prints each case that fails and exits with 1 if any does.
#
# Usage (from PowerShell 5.1 or 7, in the repository):
#   .\scripts\summaries-check.ps1
$ErrorActionPreference = 'Stop'

$script:failed = 0
$script:folder = Join-Path ([IO.Path]::GetTempPath()) "mygearpanel-summaries-$PID"
[void](New-Item -ItemType Directory -Force $script:folder)

function Get-Sign([int]$Code) { [char]::ConvertFromUtf32($Code) }
$green = Get-Sign 0x2705
$red = Get-Sign 0x274C

# Runs `Body` and reports the parts that `Has` lists and it lacks, and those of
# `Lacks` that it has. `Order` are parts that must follow each other.
function Test-Summary([string]$Name, [scriptblock]$Body, [string[]]$Has = @(), [string[]]$Lacks = @(), [string[]]$Order = @()) {
    $problems = @()
    try {
        $text = (& $Body) -join "`n"
        $problems += $Has | Where-Object { -not $text.Contains($_) } | ForEach-Object { "lacks: $_" }
        $problems += $Lacks | Where-Object { $text.Contains($_) } | ForEach-Object { "must not have: $_" }
        $last = -1
        foreach ($part in $Order) {
            $at = $text.IndexOf($part)
            if ($at -le $last) { $problems += "missing or too early: $part" }
            $last = $at
        }
    } catch {
        $problems += "$_"
    }
    if ($problems) {
        $script:failed++
        Write-Host "FAIL $Name" -ForegroundColor Red
        $problems | ForEach-Object { Write-Host "     $_" }
    }
}

function Use-Culture([string]$Name, [scriptblock]$Body) {
    $before = [Threading.Thread]::CurrentThread.CurrentCulture
    try {
        [Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::GetCultureInfo($Name)
        & $Body
    } finally {
        [Threading.Thread]::CurrentThread.CurrentCulture = $before
    }
}

function Get-TestSummary([string]$Log) {
    $path = Join-Path $script:folder 'test.log'
    [IO.File]::WriteAllText($path, $Log)
    & (Join-Path $PSScriptRoot 'test-summary.ps1') -Log $path -Title 'Windows'
}

try {
    # cargo colors its own lines in CI.
    $esc = [char]27
    $running = "$esc[1m$esc[92m     Running$esc[0m"
    $docs = "$esc[1m$esc[92m   Doc-tests$esc[0m"
    $end = '0 measured; 0 filtered out; finished in'
    $windowsLog = @"
$running unittests src\lib.rs (target\debug\build\mygearpanel-core/95a6471669e00b68\out\mygearpanel_core-95a6471669e00b68.exe)
running 40 tests
test result: ok. 40 passed; 0 failed; 1 ignored; $end 0.50s
$running tests\driver.rs (target\debug\build\mygearpanel-core/8a2c25bac8f33d38\out\driver-8a2c25bac8f33d38.exe)
test result: ok. 2 passed; 0 failed; 0 ignored; $end 0.25s
$running unittests src\lib.rs (target\debug\build\mygearpanel-app/93c307dbe1ded118\out\mygearpanel_app-93c307dbe1ded118.exe)
test result: ok. 1200 passed; 0 failed; 1 ignored; $end 11.00s
$docs mygearpanel_core
test result: ok. 3 passed; 0 failed; 0 ignored; $end 0.00s
"@
    $good = @{
        Has = "$green 1 245 passed", '| 1 245 | 0 | 2 | 11.8 s |', '| `mygearpanel-core` | 45 | 0 | 1 |', '| `mygearpanel-app` | 1 200 | 0 | 1 |'
        Lacks = @($red, 'mygearpanel_core', 'driver')
        Order = '<details>', '`mygearpanel-app`', '`mygearpanel-core`', '</details>'
    }
    Test-Summary 'tests: Windows paths' { Get-TestSummary $windowsLog } @good
    Test-Summary 'tests: Linux paths' { Get-TestSummary $windowsLog.Replace('\', '/').Replace('.exe', '') } @good
    Test-Summary 'tests: Polish numbers' { Use-Culture 'pl-PL' { Get-TestSummary $windowsLog } } @good

    $failedLog = @"
$running unittests src\lib.rs (target\debug\build\mygearpanel-core/95a6471669e00b68\out\mygearpanel_core-95a6471669e00b68.exe)
test dpi::tests::rejects_zero ... FAILED

failures:

---- dpi::tests::rejects_zero stdout ----
    an indented line of the test

failures:
    dpi::tests::rejects_zero

test result: FAILED. 4 passed; 1 failed; 0 ignored; $end 0.10s
"@
    Test-Summary 'tests: a failed test' { Get-TestSummary $failedLog } `
        -Has '| 4 | 1 | 0 | 0.1 s |' -Lacks $green, 'an indented line' `
        -Order $red, '`dpi::tests::rejects_zero`', '<details>'

    Test-Summary 'tests: the code does not compile' { Get-TestSummary "error[E0425]: cannot find value`nerror: could not compile" } `
        -Has $red, 'The tests did not run' -Lacks $green

    $crashedLog = @"
$running unittests src\lib.rs (target\debug\build\mygearpanel-win/e7b1a8e528f110f4\out\mygearpanel_win-e7b1a8e528f110f4.exe)
running 180 tests
error: test failed, to rerun pass
$docs mygearpanel_core
test result: ok. 3 passed; 0 failed; 0 ignored; $end 0.00s
"@
    Test-Summary 'tests: a crashed test program' { Get-TestSummary $crashedLog } `
        -Has $red, '`mygearpanel-win` did not finish' -Lacks $green
} finally {
    Remove-Item $script:folder -Recurse -Force
}

if ($script:failed) {
    Write-Host "$script:failed case(s) failed" -ForegroundColor Red
    exit 1
}
Write-Host 'The summaries are right.'
exit 0
