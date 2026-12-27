# Turns the values of usage-check.ps1 (-Json) into Markdown for the summary of a
# CI job: memory and wakeups of this build next to those of `main`. It only
# shows them; the limits are those of usage-check.ps1.
#
# Usage (from PowerShell 5.1 or 7, in the repository):
#   .\scripts\usage-summary.ps1 -Current target\usage.json
#   .\scripts\usage-summary.ps1 -Current target\usage.json -Main main\usage.json
#
# Without the values of `main`, or with a file that cannot be read, their column
# shows "-". Exit code: always 0.
param(
    [Parameter(Mandatory)][string]$Current,
    [string]$Main
)
$ErrorActionPreference = 'Stop'

$invariant = [Globalization.CultureInfo]::InvariantCulture
# The same build differs by up to this much: medians, and the one run with 20
# rounds.
$NoiseMiB = 0.5
$NoiseOneRunMiB = 1.0
$BarLength = 30

function Read-Values([string]$Path) {
    if (-not $Path -or -not (Test-Path $Path)) { return $null }
    try {
        $values = Get-Content $Path -Raw | ConvertFrom-Json
    } catch {
        return $null
    }
    if ($values.hidden.mib) { $values } else { $null }
}

function Format-Number([double]$Value, [string]$Format = '0.0') { $Value.ToString($Format, $invariant) }

function Format-Change([double]$Now, [double]$Before, [double]$Noise, [string]$Format) {
    $change = $Now - $Before
    if ([Math]::Abs($change) -lt $Noise) { return '0' }
    if ($change -gt 0) {
        "$([char]::ConvertFromUtf32(0x1F53A)) +$(Format-Number $change $Format)"
    } else {
        "$([char]::ConvertFromUtf32(0x1F53B)) $(Format-Number $change $Format)"
    }
}

'### What the app uses'
''
$now = Read-Values $Current
if (-not $now) {
    'Not measured: see the step ``measure``.'
    exit 0
}
$before = Read-Values $Main

$states = @(
    @('Hidden since the start', 'hidden'),
    @('Open', 'open'),
    @('Hidden again', 'hiddenAgain'),
    @('Hidden after 20 rounds', 'after20Rounds')
) | ForEach-Object {
    $value = $now.($_[1])
    if ($value) { [pscustomobject]@{ Name = $_[0]; Now = $value; Before = $before.($_[1]); OneRun = $_[1] -eq 'after20Rounds' } }
}

'| Window | Memory | `main` | Change | Wakeups per second |'
'| --- | ---: | ---: | ---: | ---: |'
foreach ($state in $states) {
    $old, $change = '-', '-'
    if ($state.Before) {
        $old = "$(Format-Number $state.Before.mib) MiB"
        $noise = if ($state.OneRun) { $NoiseOneRunMiB } else { $NoiseMiB }
        $change = Format-Change $state.Now.mib $state.Before.mib $noise '0.0'
    }
    "| $($state.Name) | $(Format-Number $state.Now.mib) MiB | $old | $change | $(Format-Number $state.Now.switches) |"
}
''
$size = "Size of ``mygearpanel.exe``: $(Format-Number ($now.exeBytes / 1MB) '0.00') MiB"
if ($before.exeBytes) {
    $size += ", change: $(Format-Change ($now.exeBytes / 1MB) ($before.exeBytes / 1MB) 0.01 '0.00')"
}
$size
''
$most = ($states | ForEach-Object { $_.Now.mib; if ($_.Before) { $_.Before.mib } } | Measure-Object -Maximum).Maximum
function Get-Bar([string]$Name, [string]$Build, [double]$MiB) {
    $length = [Math]::Max(1, [int][Math]::Round($MiB / $most * $BarLength))
    "$($Name.PadRight(23)) $($Build.PadRight(5)) $(([string][char]0x2588) * $length) $(Format-Number $MiB)"
}
'```text'
foreach ($state in $states) {
    Get-Bar $state.Name 'this' $state.Now.mib
    if ($state.Before) { Get-Bar '' 'main' $state.Before.mib }
}
'```'
''
"Median of $($now.runs) run(s), the last row of one. Measured without a graphics card: what its driver costs is not in here (``scripts/usage-check.ps1`` on a computer with one)."
exit 0
