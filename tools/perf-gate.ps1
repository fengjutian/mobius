# Runs the performance gates of perf/budgets.toml.
#
# A timing gate runs the benchmark or example named in the file, reads one
# row of its printed table and compares the number with the budget, allowing
# the noise margin written next to it. A test gate runs a cargo test and takes
# its exit code; those tests count work instead of timing it, so their verdict
# does not depend on the speed of the machine.
#
# Usage:
#
#   pwsh -File tools\perf-gate.ps1                 # every gate (timing gates are slow)
#   pwsh -File tools\perf-gate.ps1 -Ci             # only the deterministic gates
#   pwsh -File tools\perf-gate.ps1 -Gate <id>      # one gate
#   pwsh -File tools\perf-gate.ps1 -MeasurementFile <file>   # no benchmark, read numbers
#
# The measurement file has one line per timing gate: `id = value_ms`.
#
# Exit code: 0 every selected gate passed, 1 one failed or was not measured.

param(
    [string]$BudgetsPath = '',
    [string]$Root = '',
    [switch]$Ci,
    [string]$Gate = '',
    [string]$MeasurementFile = ''
)

$ErrorActionPreference = 'Stop'

if (-not $Root) { $Root = Split-Path -Parent $PSScriptRoot }
if (-not $BudgetsPath) { $BudgetsPath = Join-Path $Root 'perf\budgets.toml' }

function ConvertFrom-GateValue {
    param([string]$Text)
    $value = $Text.Trim()
    if ($value.StartsWith('"')) {
        $match = [regex]::Match($value, '^"((?:[^"\\]|\\.)*)"')
        if ($match.Success) { return ($match.Groups[1].Value -replace '\\"', '"' -replace '\\\\', '\') }
    }
    if ($value -eq 'true') { return $true }
    if ($value -eq 'false') { return $false }
    return $value
}

function Read-Budgets {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { throw "the budget file is not there: $Path" }
    $gates = @()
    $current = $null
    foreach ($line in (Get-Content -LiteralPath $Path -Encoding UTF8)) {
        $trimmed = $line.Trim()
        if ($trimmed -eq '' -or $trimmed.StartsWith('#')) { continue }
        if ($trimmed -eq '[[gate]]') {
            if ($null -ne $current) { $gates += $current }
            $current = @{}
            continue
        }
        if ($null -eq $current) { continue }
        $match = [regex]::Match($trimmed, '^([A-Za-z_][A-Za-z0-9_]*)\s*=\s*(.+)$')
        if (-not $match.Success) { continue }
        $current[$match.Groups[1].Value] = ConvertFrom-GateValue $match.Groups[2].Value
    }
    if ($null -ne $current) { $gates += $current }
    return $gates
}

$gates = @(Read-Budgets -Path $BudgetsPath)
if ($gates.Count -eq 0) {
    Write-Output "No gate in $BudgetsPath."
    exit 1
}

$selected = @($gates)
if ($Ci) { $selected = @($selected | Where-Object { $_.deterministic -eq $true }) }
if ($Gate) { $selected = @($selected | Where-Object { $_.id -eq $Gate }) }
if ($selected.Count -eq 0) {
    Write-Output 'No gate was selected.'
    exit 1
}

$measurements = @{}
if ($MeasurementFile) {
    if (-not (Test-Path -LiteralPath $MeasurementFile)) {
        Write-Output "The measurement file is not there: $MeasurementFile"
        exit 1
    }
    foreach ($line in (Get-Content -LiteralPath $MeasurementFile -Encoding UTF8)) {
        if ($line -match '^\s*([^=\s]+)\s*=\s*([0-9]+(?:\.[0-9]+)?)\s*$') {
            $measurements[$Matches[1]] = [double]$Matches[2]
        }
    }
}

function Get-Measurement {
    param([hashtable]$Value, [string]$Output)
    foreach ($line in ($Output -split "`r?`n")) {
        if ($line -notmatch '^\s*(\S+)\s+(.*)$') { continue }
        if ($Matches[1] -ne $Value.case) { continue }
        $numbers = @()
        foreach ($match in [regex]::Matches($Matches[2], '([0-9]+(?:\.[0-9]+)?)\s*ms')) {
            $numbers += [double]$match.Groups[1].Value
        }
        if ($numbers.Count -eq 0) { continue }
        $index = switch ($Value.statistic) {
            'measured' { 0 }
            'median' { 0 }
            'p95' { 1 }
            'mean' { 2 }
            default { 0 }
        }
        if ($index -lt $numbers.Count) { return $numbers[$index] }
    }
    return $null
}

$problems = New-Object System.Collections.Generic.List[string]
$passed = 0
Push-Location $Root
try {
foreach ($value in $selected) {
    $id = [string]$value.id
    Write-Output ("--- {0}" -f $id)
    if ($value.kind -eq 'test') {
        if ($MeasurementFile) {
            Write-Output '    skipped: a test gate is not read from a measurement file'
            $passed += 1
            continue
        }
        $output = & cmd.exe /c "$($value.command) 2>&1"
        $code = $LASTEXITCODE
        if ($code -ne 0) {
            $problems.Add(("{0}: the test left with the code {1}" -f $id, $code))
            Write-Output ("    FAILED (exit {0})" -f $code)
        } else {
            $passed += 1
            Write-Output '    passed'
        }
        continue
    }

    if ($MeasurementFile) {
        if (-not $measurements.ContainsKey($id)) {
            $problems.Add(("{0}: not measured" -f $id))
            Write-Output '    FAILED: not measured'
            continue
        }
        $measured = [double]$measurements[$id]
    } else {
        $output = & cmd.exe /c "$($value.command) 2>&1"
        if ($LASTEXITCODE -ne 0) {
            $problems.Add(("{0}: the command left with the code {1}" -f $id, $LASTEXITCODE))
            Write-Output ("    FAILED: the command left with the code {0}" -f $LASTEXITCODE)
            continue
        }
        $measured = Get-Measurement -Value $value -Output ($output -join "`n")
        if ($null -eq $measured) {
            $problems.Add(("{0}: the row '{1}' was not in the output of the command" -f $id, $value.case))
            Write-Output '    FAILED: not measured'
            continue
        }
    }

    $budget = [double]$value.budget_ms
    $margin = if ($value.ContainsKey('margin')) { [double]$value.margin } else { 0.0 }
    $limit = $budget * (1.0 + $margin)
    if ($measured -gt $limit) {
        $problems.Add(("{0}: {1:N3} ms is over the {2:N3} ms budget (limit {3:N3} ms)" -f $id, $measured, $budget, $limit))
        Write-Output ("    FAILED: {0:N3} ms > {1:N3} ms" -f $measured, $limit)
    } else {
        $passed += 1
        Write-Output ("    passed: {0:N3} ms <= {1:N3} ms" -f $measured, $limit)
    }
}
} finally {
    Pop-Location
}

Write-Output ''
if ($problems.Count -gt 0) {
    Write-Output ("{0} gate(s) failed:" -f $problems.Count)
    foreach ($problem in $problems) { Write-Output ("- {0}" -f $problem) }
    exit 1
}
Write-Output ("{0} gate(s) passed." -f $passed)
exit 0
