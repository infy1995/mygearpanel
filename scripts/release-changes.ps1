# Prints what comes below the changelog section in the text of a normal
# release: the new contributors (everyone whose first pull request was merged
# since the last normal release, without the owner of the repository), all
# contributors, all merged pull requests with their authors, folded up, and a
# link to all commits. Bots are named only next to their pull requests. GitHub finds them (it generates its own release notes); this script
# only arranges them. It leaves out a part that is empty, and changes nothing on
# GitHub.
#
# The release workflow adds the output to the text of the release. The tag
# does not have to exist yet, so the same command shows a preview.
#
# Usage (from PowerShell, needs gh with write access to the repository):
#   .\scripts\release-changes.ps1 v0.2.0 infy1995/mygearpanel
$ErrorActionPreference = 'Stop'

if ($args.Count -ne 2 -or $args[0] -notmatch '^v\d+\.\d+\.\d+$' -or $args[1] -notmatch '^[\w.-]+/[\w.-]+$') {
    [Console]::Error.WriteLine('Usage: .\scripts\release-changes.ps1 <tag> <owner/repository>, e.g. v0.2.0 infy1995/mygearpanel (normal releases only).')
    exit 2
}
$tag, $repository = $args
$owner = $repository.Split('/')[0]

# The start is named here, because GitHub would also count from a test
# release and leave out everyone who came before it.
$tags = gh api --paginate "repos/$repository/releases?per_page=100" --jq '.[] | select((.draft or .prerelease) | not) | .tag_name'
if ($LASTEXITCODE -ne 0) {
    [Console]::Error.WriteLine("cannot list the releases of $repository (gh exit code $LASTEXITCODE)")
    exit 1
}
$previous = $tags |
    Where-Object { $_ -match '^v\d+\.\d+\.\d+$' -and [version]$_.Substring(1) -lt [version]$tag.Substring(1) } |
    Sort-Object { [version]$_.Substring(1) } |
    Select-Object -Last 1

# GitHub ignores target_commitish when the tag exists. Without a previous tag
# it counts from the start of the project, if there are no test releases.
$options = @('--raw-field', "tag_name=$tag", '--raw-field', 'target_commitish=main')
if ($previous) { $options += '--raw-field', "previous_tag_name=$previous" }
$notes = gh api --method POST "repos/$repository/releases/generate-notes" @options --jq .body
if ($LASTEXITCODE -ne 0) {
    [Console]::Error.WriteLine("GitHub did not generate the notes of $tag (gh exit code $LASTEXITCODE)")
    exit 1
}

$people = [System.Collections.Generic.List[string]]::new()
$authors = [System.Collections.Generic.List[string]]::new()
$changes = [System.Collections.Generic.List[string]]::new()
$commits = ''
$section = ''
foreach ($line in $notes) {
    if ($line.StartsWith('## ')) {
        $section = $line.Substring(3).Trim()
    } elseif ($line.StartsWith('**Full Changelog**')) {
        $commits = $line.Trim()
    } elseif ($section -eq "What's Changed" -and $line.StartsWith('* ')) {
        $changes.Add($line.Trim())
        if ($line -match ' by @(\S+) in \S+$' -and -not $Matches[1].EndsWith('[bot]') -and -not $authors.Contains("@$($Matches[1])")) {
            $authors.Add("@$($Matches[1])")
        }
    } elseif ($section -eq 'New Contributors' -and $line -match '^\* @(\S+) ' -and $Matches[1] -ne $owner -and -not $Matches[1].EndsWith('[bot]')) {
        $people.Add('- ' + $line.Substring(2).Trim())
    }
}
if ($people.Count -gt 0) {
    '### New contributors'
    ''
    $people
    ''
}
if ($authors.Count -gt 0) {
    '### Contributors'
    ''
    $authors -join ', '
    ''
}
if ($changes.Count -gt 0) {
    '<details>'
    "<summary>What's Changed</summary>"
    ''
    $changes
    ''
    '</details>'
    ''
}
if ($commits) {
    $commits
}
exit 0
