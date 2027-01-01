# Read-only check of the working tree. Fetches a stable tag into a private tracking ref.
[CmdletBinding()]
param([string]$GitHubCli = 'gh')

$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    function Invoke-CheckedGit {
        $out = git @args
        if ($LASTEXITCODE -ne 0) { throw "Git failed during $($args[0])" }
        $out
    }

    if ((Invoke-CheckedGit remote get-url upstream) -cne 'https://github.com/AliSharjeell/BUADive.git') {
        throw 'Unexpected upstream URL'
    }
    $tag = & $GitHubCli api repos/AliSharjeell/BUADive/releases/latest --jq '.tag_name'
    if ($LASTEXITCODE -ne 0 -or $tag -notmatch '^v\d+\.\d+\.\d+$') { throw 'Could not verify a stable upstream release' }
    $ref = "refs/deep-dive/releases/$tag"
    Invoke-CheckedGit fetch --no-tags --no-recurse-submodules upstream "refs/tags/$($tag):$ref"
    $release = Invoke-CheckedGit rev-parse --verify "$ref^{commit}"
    $main = Invoke-CheckedGit rev-parse --verify refs/heads/main
    $base = Invoke-CheckedGit merge-base $main $release
    if ($base -eq $release) {
        [pscustomobject]@{Status='Current'; Release=$tag; Commit=$release; Main=$main}
        return
    }
    $local = @(Invoke-CheckedGit diff --name-only $base $main)
    $incoming = @(Invoke-CheckedGit diff --name-only $base $release)
    $overlap = @($incoming | Where-Object { $local -contains $_ })
    $preview = @(git merge-tree --write-tree --name-only --no-messages $main $release)
    $status = $LASTEXITCODE
    if ($status -notin @(0,1)) { throw 'Could not preview the merge' }
    [pscustomobject]@{
        Status = if ($status) { 'Conflicts' } elseif ($overlap.Count) { 'Overlap' } else { 'Review' }
        Release = $tag
        Commit = $release
        Main = $main
        ChangedFiles = $incoming.Count
        Overlap = $overlap
        Conflicts = @($preview | Select-Object -Skip 1)
    }
} finally {
    Pop-Location
}
