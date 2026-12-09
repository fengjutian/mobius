# The unit checks of the problems filter and the git gutter, run from outside
# the workspace.
#
# The binary of the checks is built inside the workspace, and the workspace
# carries a low integrity label: a low integrity process cannot start the
# `git` of the machine, which runs at the ordinary level. The checks would
# therefore be skipped there, and a check that did not run is not a check
# that passed. The copy of the binary outside the workspace runs at the
# ordinary level, so the checks of git really run.
#
# What the check proves:
#
# 1. The filter of the problems panel narrows the list down: a filter that
#    matches a message keeps that diagnostic and drops the others, and a
#    filter that matches nothing says so instead of showing an empty list.
# 2. The marks of git are worked out from the words of git: the lines that
#    changed are the lines of the pieces of the change, and a file that git
#    knows nothing about has no marks.
# 3. The gutter draws the band of a changed line beside the line numbers.
#
# The script is written without a byte order mark on purpose: it has no
# Chinese in it, and a script with Chinese in it has to have one, or Windows
# PowerShell reads it as something else.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'Cargo.toml'
$deps = Join-Path $root 'target\debug\deps'
$run = Join-Path $env:LOCALAPPDATA 'CodeWeaver\check'
# The settings of the person who runs the check are not the ones of the
# check: the theme the editor is drawn with has to be the one the check
# decides, or its colours are the ones of another theme.
$appData = Join-Path $run ([System.IO.Path]::GetFileNameWithoutExtension($PSCommandPath))
$env:APPDATA = $appData
New-Item -ItemType Directory -Force -Path (Join-Path $appData 'CodeWeaver') | Out-Null

[System.IO.File]::WriteAllText(
    (Join-Path $appData 'CodeWeaver\settings.json'),
    '{ "workbench.colorTheme": "CodeWeaver Dark" }',
    [Text.UTF8Encoding]::new($false))

$logs = Join-Path $root '.dev-logs'
$report = Join-Path $logs 'problem-filter-git-unit-check.json'

# The checks are built, but not run: cargo runs them where they are built,
# and that is the place where git cannot be started.
Write-Host 'building the checks of the platform'
cargo test --no-run --manifest-path $manifest -p mobius-platform
if ($LASTEXITCODE -ne 0) { throw 'the checks of the platform did not build' }

$binary = Get-ChildItem -Path $deps -Filter 'mobius_platform-*.exe' -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $binary) { throw 'the binary of the checks is not there' }
Write-Host "the checks are in $($binary.FullName)"

# The copy runs outside the workspace, and therefore at the ordinary level.
New-Item -ItemType Directory -Force -Path $run | Out-Null
$copy = Join-Path $run 'mobius-platform-problem-filter-checks.exe'
Copy-Item $binary.FullName $copy -Force
Write-Host "the checks run from $copy"

New-Item -ItemType Directory -Force -Path $logs | Out-Null
$log = Join-Path $logs 'problem-filter-git-unit-check.log'

# The checks of the filter and of the marks of git are run. The filter of the
# problems panel is `problem_filter`, and the marks of git are `git`.
$output = & $copy 'problem_filter' '--nocapture' '--test-threads' '1' 2>&1
$filterCode = $LASTEXITCODE
$output | ForEach-Object { Write-Host $_ }
$gitOutput = & $copy 'git' '--nocapture' '--test-threads' '1' 2>&1
$gitCode = $LASTEXITCODE
$gitOutput | ForEach-Object { Write-Host $_ }
$all = @($output) + @($gitOutput)
$code = if ($filterCode -ne 0) { $filterCode } else { $gitCode }
[System.IO.File]::WriteAllText($log, ($all | Out-String), (New-Object System.Text.UTF8Encoding($false)))
Write-Host "saved $log"

$summary = @($all | Where-Object { $_ -match 'test result:' })
$blocked = @($all | Where-Object { $_ -match 'BLOCKED' })

$result = @{
    exitCode = $code
    summary = $summary
    blocked = $blocked.Count
    binary = $binary.FullName
    copy = $copy
    log = $log
}
[System.IO.File]::WriteAllText($report, ($result | ConvertTo-Json -Depth 4), (New-Object System.Text.UTF8Encoding($false)))
Write-Host "saved $report"

if ($blocked.Count -gt 0) {
    Write-Host "the checks were not run at all: $($blocked[0])"
    exit 1
}
if ($code -ne 0) {
    Write-Host 'the checks did not pass'
    exit 1
}
Write-Host 'the checks of the problems filter and of the git gutter passed'
