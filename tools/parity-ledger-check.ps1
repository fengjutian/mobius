# Checks docs/parity/ledger.md (the one source of truth for parity work).
#
# The ledger is a markdown table under the <!-- ledger:work --> marker. A row
# is wrong when its status and its gaps disagree, when an id repeats, when a
# source document or the narrowest check names a file or a package that is not
# in the repository, or when the table is not the shape the other scripts read.
#
# Usage:
#
#   pwsh -File tools\parity-ledger-check.ps1
#   pwsh -File tools\parity-ledger-check.ps1 -LedgerPath <file> -Root <dir>
#
# Exit code: 0 the ledger agrees with itself, 1 it does not.

param(
    [string]$LedgerPath = '',
    [string]$Root = ''
)

$ErrorActionPreference = 'Stop'

if (-not $Root) { $Root = Split-Path -Parent $PSScriptRoot }
if (-not $LedgerPath) { $LedgerPath = Join-Path $Root 'docs\parity\ledger.md' }

$dash = [string][char]0x2014
$problems = New-Object System.Collections.Generic.List[string]
$ids = @{}

function Add-Problem {
    param([string]$Text)
    $problems.Add($Text)
}

function Get-CodeSpans {
    param([string]$Text)
    $values = @()
    foreach ($match in [regex]::Matches($Text, '`([^`]+)`')) {
        $values += $match.Groups[1].Value
    }
    return $values
}

function Get-WorkspaceInventories {
    param([string]$Repository)
    $tools = @{}
    $toolsDirectory = Join-Path $Repository 'tools'
    if (Test-Path -LiteralPath $toolsDirectory) {
        foreach ($file in Get-ChildItem -Path $toolsDirectory -Filter '*.ps1' -File) {
            $tools[$file.Name] = $true
        }
    }
    $packages = @{}
    $cratesDirectory = Join-Path $Repository 'crates'
    if (Test-Path -LiteralPath $cratesDirectory) {
        foreach ($crate in Get-ChildItem -Path $cratesDirectory -Directory) {
            $manifest = Join-Path $crate.FullName 'Cargo.toml'
            if (-not (Test-Path -LiteralPath $manifest)) { continue }
            $text = Get-Content -LiteralPath $manifest -Raw -Encoding UTF8
            foreach ($match in [regex]::Matches($text, '(?m)^name\s*=\s*"([^"]+)"')) {
                $packages[$match.Groups[1].Value] = $true
            }
        }
    }
    return @{ Tools = $tools; Packages = $packages }
}

function Test-Evidence {
    param([string]$Text, [hashtable]$Inventory, [string]$Where)
    foreach ($code in (Get-CodeSpans $Text)) {
        $trimmed = $code.Trim()
        if ($trimmed.StartsWith('pwsh -File ') -or $trimmed.StartsWith('powershell -File ')) {
            $file = ($trimmed -replace '^(pwsh|powershell)\s+-File\s+', '').Trim()
            if ($file -and -not $Inventory.Tools.ContainsKey((Split-Path -Leaf $file))) {
                Add-Problem ("$Where names a tool that is not under tools: $file")
            }
            continue
        }
        if ($trimmed -match '(?i)\bcargo\s+(test|bench|run|build|clippy)\b') {
            if ($trimmed -match '(?i)\s-p\s+([A-Za-z0-9_-]+)') {
                $package = $Matches[1]
                if (-not $Inventory.Packages.ContainsKey($package)) {
                    Add-Problem ("$Where names a package that is not a workspace crate: $package")
                }
            }
            continue
        }
    }
}

if (-not (Test-Path -LiteralPath $LedgerPath)) {
    Write-Output "The ledger is not there: $LedgerPath"
    exit 1
}

$inventory = Get-WorkspaceInventories $Root
$lines = Get-Content -LiteralPath $LedgerPath -Encoding UTF8
$inWork = $false
$header = $null
$rows = 0
$verifiedRows = 0
$lineNumber = 0

foreach ($line in $lines) {
    $lineNumber += 1
    if ($line.Trim() -eq '<!-- ledger:work -->') {
        $inWork = $true
        continue
    }
    if ($inWork -and $line -match '^##\s+') { break }
    if (-not $inWork) { continue }
    if (-not $line.Trim().StartsWith('|')) { continue }

    $cells = @($line.Trim().Trim('|').Split('|') | ForEach-Object { $_.Trim() })
    if ($null -eq $header) {
        if ($cells.Count -ne 6) {
            Add-Problem ("line ${lineNumber}: the table header has $($cells.Count) columns, expected 6")
        }
        $header = $cells
        continue
    }
    if ($cells.Count -gt 0 -and $cells[0] -match '^-+$') { continue }
    if ($cells.Count -ne 6) {
        Add-Problem ("line ${lineNumber}: the row has $($cells.Count) columns, expected 6")
        continue
    }
    $rows += 1
    $id = $cells[0]
    $area = $cells[1]
    $status = $cells[2]
    $gap = $cells[3]
    $check = $cells[4]
    $source = $cells[5]

    if ($id -notmatch '^PAR-\d{3}$') {
        Add-Problem ("line ${lineNumber}: the id '$id' is not PAR-000")
    } elseif ($ids.ContainsKey($id)) {
        Add-Problem ("line ${lineNumber}: the id '$id' is used more than once")
    } else {
        $ids[$id] = $true
    }
    if (-not $area) { Add-Problem ("${id}: the area is empty") }
    if ($status -notin @('verified', 'partial', 'open', 'deferred', 'n/a', 'removed')) {
        Add-Problem ("${id}: the status '$status' is not one of verified, partial, open, deferred, n/a, removed")
    }
    if ($status -eq 'verified') {
        $verifiedRows += 1
        if ($gap -ne $dash) { Add-Problem ("${id}: a verified row has no open gap, but the gap column says '$gap'") }
        if (-not $check -or $check -eq $dash) { Add-Problem ("${id}: a verified row needs the narrowest check") }
    } else {
        if (-not $gap -or $gap -eq $dash) { Add-Problem ("${id}: a '$status' row has no open gap") }
    }
    if (-not $source -or $source -eq $dash) {
        Add-Problem ("${id}: the source column is empty")
    }
    foreach ($code in (Get-CodeSpans $source)) {
        $path = $code.Trim()
        $full = Join-Path $Root $path
        if (-not (Test-Path -LiteralPath $full)) {
            Add-Problem ("${id}: the source does not exist: $path")
        }
    }
    Test-Evidence -Text $check -Inventory $inventory -Where $id
}

if (-not $inWork) {
    Add-Problem 'the ledger has no <!-- ledger:work --> marker'
} elseif ($rows -eq 0) {
    Add-Problem 'the work table has no rows'
}

if ($problems.Count -gt 0) {
    Write-Output ("{0} problem(s) in {1}:" -f $problems.Count, $LedgerPath)
    foreach ($problem in $problems) { Write-Output ("- {0}" -f $problem) }
    exit 1
}

Write-Output ("The ledger is consistent: {0} rows, {1} verified." -f $rows, $verifiedRows)
exit 0
