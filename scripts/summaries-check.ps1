# Checks the scripts that write the summaries of CI (test-summary.ps1, usage-summary.ps1)
# with short sample logs. Prints each case that fails and exits with 1 if any does.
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

    $lateCrashLog = @"
$running unittests src\lib.rs (target\debug\build\mygearpanel-win/e7b1a8e528f110f4\out\mygearpanel_win-e7b1a8e528f110f4.exe)
test result: ok. 5 passed; 0 failed; 0 ignored; $end 0.00s
$esc[1m$esc[91merror$esc[0m$esc[1m:$esc[0m test failed, to rerun pass ``-p mygearpanel-win --lib``
"@
    Test-Summary 'tests: a crash after the result' { Get-TestSummary $lateCrashLog } `
        -Has $red, 'cargo reported an error' -Lacks $green

    function Get-UsageSummary([string]$MainText) {
        $now = Join-Path $script:folder 'usage.json'
        $old = Join-Path $script:folder 'main.json'
        [IO.File]::WriteAllText($now, '{"runs":7,"exeBytes":4194304,"hidden":{"mib":4.4,"switches":0.0},"open":{"mib":15.2,"switches":0.8},"hiddenAgain":{"mib":5.0,"switches":0.0},"after20Rounds":{"mib":7.9,"switches":0.0}}')
        [IO.File]::WriteAllText($old, $MainText)
        & (Join-Path $PSScriptRoot 'usage-summary.ps1') -Current $now -Main $old
    }
    $mainValues = '{"runs":7,"exeBytes":3145728,"hidden":{"mib":4.0,"switches":0.0},"open":{"mib":13.2,"switches":0.0},"hiddenAgain":{"mib":6.0,"switches":0.0},"after20Rounds":{"mib":7.3,"switches":0.0}}'
    $bar = [string][char]0x2588
    $compared = @{
        Has = '| Hidden since the start | 4.4 MiB | 4.0 MiB | 0 | 0.0 |',
            "| Open | 15.2 MiB | 13.2 MiB | $(Get-Sign 0x1F53A) +2.0 | 0.8 |",
            "| Hidden again | 5.0 MiB | 6.0 MiB | $(Get-Sign 0x1F53B) -1.0 | 0.0 |",
            '| Hidden after 20 rounds | 7.9 MiB | 7.3 MiB | 0 | 0.0 |',
            "4.00 MiB, change: $(Get-Sign 0x1F53A) +1.00",
            "this  $($bar * 30) 15.2", "main  $($bar * 26) 13.2", 'Median of 7'
    }
    Test-Summary 'usage: next to main' { Get-UsageSummary $mainValues } @compared
    Test-Summary 'usage: Polish numbers' { Use-Culture 'pl-PL' { Get-UsageSummary $mainValues } } @compared
    foreach ($broken in '', 'not JSON', '{}') {
        Test-Summary "usage: values of main are '$broken'" { Get-UsageSummary $broken } `
            -Has '| Open | 15.2 MiB | - | - | 0.8 |', 'this  ' -Lacks 'main  ', 'change:'
    }
    Test-Summary 'usage: not measured' {
        & (Join-Path $PSScriptRoot 'usage-summary.ps1') -Current (Join-Path $script:folder 'none.json')
    } -Has 'Not measured' -Lacks '| Open'
} finally {
    Remove-Item $script:folder -Recurse -Force
}

if ($script:failed) {
    Write-Host "$script:failed case(s) failed" -ForegroundColor Red
    exit 1
}
Write-Host 'The summaries are right.'
exit 0
