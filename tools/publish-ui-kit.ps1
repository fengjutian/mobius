param(
    [string]$RemoteName = "mobius-ui",
    [string]$RemoteUrl = "https://github.com/fengjutian/mobius-ui.git",
    [string]$Branch = "main"
)

$ErrorActionPreference = "Stop"
$prefix = "crates/ui-kit"

if (git status --porcelain -- $prefix) {
    throw "$prefix has uncommitted changes. Commit them before publishing."
}

$remoteExists = (git remote) -contains $RemoteName
if (-not $remoteExists) {
    git remote add $RemoteName $RemoteUrl
} else {
    $existingUrl = git remote get-url $RemoteName
    if ($existingUrl -ne $RemoteUrl) {
        throw "Remote '$RemoteName' points to '$existingUrl', expected '$RemoteUrl'."
    }
}

git fetch --no-tags $RemoteName $Branch
if ($LASTEXITCODE -ne 0) {
    throw "Could not fetch $RemoteName/$Branch."
}

$splitCommit = git subtree split --prefix=$prefix HEAD
if ($LASTEXITCODE -ne 0) {
    throw "Could not split $prefix from HEAD."
}

$remoteCommit = git rev-parse "refs/remotes/$RemoteName/$Branch"
$publishCommit = $splitCommit

git merge-base --is-ancestor $splitCommit $remoteCommit
if ($LASTEXITCODE -eq 0) {
    Write-Host "$RemoteName/$Branch already contains $splitCommit."
    exit 0
}

git merge-base --is-ancestor $remoteCommit $splitCommit
if ($LASTEXITCODE -ne 0) {
    $tree = git rev-parse "$splitCommit^{tree}"
    $message = "Sync $prefix from mobius`n`nSource commit: $(git rev-parse HEAD)"
    $publishCommit = $message | git commit-tree $tree -p $remoteCommit -p $splitCommit
    if ($LASTEXITCODE -ne 0) {
        throw "Could not create the history-preserving sync commit."
    }
}

git push $RemoteName "${publishCommit}:refs/heads/$Branch"
if ($LASTEXITCODE -ne 0) {
    throw "Could not publish $prefix to $RemoteName/$Branch."
}

Write-Host "Published $prefix at $splitCommit to $RemoteName/$Branch."
