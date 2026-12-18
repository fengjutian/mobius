# Writes the parity coverage block of README.md from docs/parity/ledger.md.
#
# The numbers in README.md are generated, never typed: the ledger is the one
# source of truth, and a README that disagrees with it is wrong. The shape of
# the block is the UTF-8 template at docs/parity/readme-block.template.md.
#
# Usage:
#
#   pwsh -File tools\parity-readme-coverage.ps1          # write the block
#   pwsh -File tools\parity-readme-coverage.ps1 -Check   # fail if it is stale
#
# The block sits between the markers <!-- parity:start --> and <!-- parity:end -->.
#
# Exit code: 0 the block is up to date (or was written), 1 the check is stale.

param(
    [string]$LedgerPath = '',
    [string]$ReadmePath = '',
    [string]$TemplatePath = '',
    [string]$Root = '',
    [switch]$Check
)

$ErrorActionPreference = 'Stop'

if (-not $Root) { $Root = Split-Path -Parent $PSScriptRoot }
if (-not $LedgerPath) { $LedgerPath = Join-Path $Root 'docs\parity\ledger.md' }
if (-not $ReadmePath) { $ReadmePath = Join-Path $Root 'README.md' }
if (-not $TemplatePath) { $TemplatePath = Join-Path $Root 'docs\parity\readme-block.template.md' }

$statuses = @('verified', 'partial', 'open', 'deferred', 'n/a', 'removed')

function Read-LedgerCounts {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) {
        throw "the ledger is not there: $Path"
    }
    $counts = @{}
    foreach ($status in $statuses) { $counts[$status] = 0 }
    $inWork = $false
    $header = $false
    $rows = 0
    foreach ($line in (Get-Content -LiteralPath $Path -Encoding UTF8)) {
        if ($line.Trim() -eq '<!-- ledger:work -->') { $inWork = $true; continue }
        if ($inWork -and $line -match '^##\s+') { break }
        if (-not $inWork) { continue }
        if (-not $line.Trim().StartsWith('|')) { continue }
        $cells = @($line.Trim().Trim('|').Split('|') | ForEach-Object { $_.Trim() })
        if (-not $header) { $header = $true; continue }
        if ($cells.Count -gt 0 -and $cells[0] -match '^-+$') { continue }
        if ($cells.Count -ne 6) { continue }
        $status = $cells[2]
        if ($counts.ContainsKey($status)) {
            $counts[$status] += 1
            $rows += 1
        }
    }
    return @{ Counts = $counts; Rows = $rows }
}

if (-not (Test-Path -LiteralPath $ReadmePath)) {
    Write-Output "README.md is not there: $ReadmePath"
    exit 1
}
if (-not (Test-Path -LiteralPath $TemplatePath)) {
    Write-Output "the block template is not there: $TemplatePath"
    exit 1
}

$ledger = Read-LedgerCounts -Path $LedgerPath
$text = Get-Content -LiteralPath $ReadmePath -Raw -Encoding UTF8
$template = Get-Content -LiteralPath $TemplatePath -Raw -Encoding UTF8
$block = $template
$block = $block.Replace('{{rows}}', [string]$ledger.Rows)
$block = $block.Replace('{{verified}}', [string]$ledger.Counts['verified'])
$block = $block.Replace('{{partial}}', [string]$ledger.Counts['partial'])
$block = $block.Replace('{{open}}', [string]$ledger.Counts['open'])
$block = $block.Replace('{{deferred}}', [string]$ledger.Counts['deferred'])
$block = $block.Replace('{{na}}', [string]$ledger.Counts['n/a'])
$block = $block.Replace('{{removed}}', [string]$ledger.Counts['removed'])
$newLine = if ($text.Contains("`r`n")) { "`r`n" } else { "`n" }
$block = $block.Replace("`r`n", "`n").Replace("`n", $newLine).TrimEnd("`r", "`n")

$start = $text.IndexOf('<!-- parity:start -->')
$end = $text.IndexOf('<!-- parity:end -->')
if ($start -lt 0 -or $end -lt 0 -or $end -lt $start) {
    Write-Output 'README.md has no <!-- parity:start --> ... <!-- parity:end --> block.'
    exit 1
}
$markerEnd = '<!-- parity:end -->'.Length
$current = $text.Substring($start, $end + $markerEnd - $start)
$updated = $text.Substring(0, $start) + $block + $text.Substring($end + $markerEnd)

if ($Check) {
    if ($current -eq $block) {
        Write-Output ("The README parity block is up to date: {0} rows, {1} verified." -f $ledger.Rows, $ledger.Counts['verified'])
        exit 0
    }
    Write-Output 'The README parity block is stale. Run tools\parity-readme-coverage.ps1.'
    exit 1
}

[System.IO.File]::WriteAllText($ReadmePath, $updated, (New-Object System.Text.UTF8Encoding($false)))
Write-Output ("Wrote the README parity block: {0} rows, {1} verified." -f $ledger.Rows, $ledger.Counts['verified'])
exit 0
