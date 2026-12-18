# Plants a defect in every verification script and checks that it fails.
#
# A check that cannot fail is not a gate. Each case below builds a small
# fixture, plants one fault and expects the check to exit non-zero; the
# unmodified fixture has to pass. The same cases run in CI.
#
# Usage:
#
#   pwsh -File tools\check-selftest.ps1
#
# Exit code: 0 every planted fault was found, 1 one of them slipped through.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$ledgerCheck = Join-Path $PSScriptRoot 'parity-ledger-check.ps1'
$coverage = Join-Path $PSScriptRoot 'parity-readme-coverage.ps1'
$perfGate = Join-Path $PSScriptRoot 'perf-gate.ps1'
$budgets = Join-Path $root 'perf\budgets.toml'
$template = Join-Path $root 'docs\parity\readme-block.template.md'

$scratch = Join-Path ([System.IO.Path]::GetTempPath()) ("mobius-check-selftest-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $scratch | Out-Null

$failures = New-Object System.Collections.Generic.List[string]
$cases = 0

function Add-Case {
    param([string]$Name, [int]$Code, [bool]$ShouldPass)
    $script:cases += 1
    $ok = if ($ShouldPass) { $Code -eq 0 } else { $Code -ne 0 }
    if ($ok) {
        Write-Output ("ok   {0} (exit {1})" -f $Name, $Code)
    } else {
        $script:failures.Add(("{0}: exit {1}, expected {2}" -f $Name, $Code, $(if ($ShouldPass) { '0' } else { 'non-zero' })))
        Write-Output ("FAIL {0} (exit {1})" -f $Name, $Code)
    }
}

function Run-Script {
    param([string]$Path, [string[]]$Arguments)
    $output = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $Path @Arguments 2>&1
    return [pscustomobject]@{ Code = $LASTEXITCODE; Output = ($output -join "`n") }
}

function Write-Utf8 {
    param([string]$Path, [string]$Text)
    $directory = Split-Path -Parent $Path
    if (-not (Test-Path -LiteralPath $directory)) { New-Item -ItemType Directory -Force -Path $directory | Out-Null }
    [System.IO.File]::WriteAllText($Path, $Text, (New-Object System.Text.UTF8Encoding($false)))
}

try {
    $fixtureRoot = Join-Path $scratch 'repo'
    $docs = Join-Path $fixtureRoot 'docs'
    $parity = Join-Path $docs 'parity'
    New-Item -ItemType Directory -Force -Path $parity | Out-Null
    Write-Utf8 -Path (Join-Path $docs 'source.md') -Text "# source`n"
    Write-Utf8 -Path (Join-Path $fixtureRoot 'crates\mobius-editor-ui\Cargo.toml') -Text "[package]`nname = `"mobius-editor-ui`"`n"

    $dash = [string][char]0x2014
    $validLedger = @(
        '# fixture'
        ''
        '<!-- ledger:work -->'
        ''
        '| id | area | status | gap | check | source |'
        '|---|---|---|---|---|---|'
        ("| PAR-001 | area | verified | {0} | ``cargo test -p mobius-editor-ui the_layout_measures_only_the_visible_lines`` | ``docs/source.md`` |" -f $dash)
        ("| PAR-002 | area | open | a gap | {0} | ``docs/source.md`` |" -f $dash)
    ) -join "`n"
    $validLedgerPath = Join-Path $parity 'ledger.md'
    Write-Utf8 -Path $validLedgerPath -Text $validLedger

    $result = Run-Script -Path $ledgerCheck -Arguments @('-LedgerPath', $validLedgerPath, '-Root', $fixtureRoot)
    Add-Case 'the unmodified ledger passes' $result.Code $true

    $defects = @(
        @{ Name = 'a repeated id'; From = '| PAR-002 | area | open'; To = '| PAR-001 | area | open' },
        @{ Name = 'an unknown status'; From = '| PAR-002 | area | open'; To = '| PAR-002 | area | wip' },
        @{ Name = 'a verified row with a gap'; From = ("| verified | {0} |" -f $dash); To = '| verified | still open |' },
        @{ Name = 'a source that is missing'; From = '`docs/source.md`'; To = '`docs/missing.md`' },
        @{ Name = 'a package that is not a crate'; From = 'cargo test -p mobius-editor-ui'; To = 'cargo test -p mobius-nope' }
    )
    foreach ($defect in $defects) {
        $broken = $validLedger.Replace($defect.From, $defect.To)
        $path = Join-Path $parity 'broken.md'
        Write-Utf8 -Path $path -Text $broken
        $result = Run-Script -Path $ledgerCheck -Arguments @('-LedgerPath', $path, '-Root', $fixtureRoot)
        Add-Case ("ledger: " + $defect.Name) $result.Code $false
    }

    $readme = @(
        '# fixture'
        ''
        '<!-- parity:start -->'
        'stale'
        '<!-- parity:end -->'
    ) -join "`n"
    $readmePath = Join-Path $fixtureRoot 'README.md'
    Write-Utf8 -Path $readmePath -Text $readme
    $coverageArgs = @('-LedgerPath', $validLedgerPath, '-ReadmePath', $readmePath, '-TemplatePath', $template, '-Root', $fixtureRoot)
    $result = Run-Script -Path $coverage -Arguments ($coverageArgs + '-Check')
    Add-Case 'coverage: a stale README block is found' $result.Code $false
    $result = Run-Script -Path $coverage -Arguments $coverageArgs
    Add-Case 'coverage: the block is written' $result.Code $true
    $result = Run-Script -Path $coverage -Arguments ($coverageArgs + '-Check')
    Add-Case 'coverage: the written block is current' $result.Code $true

    $measurements = Join-Path $scratch 'measurements.txt'
    $passing = @(
        'text-open-100mb = 1000'
        'text-edit-100mb = 5'
        'syntax-highlights-10k-40 = 0.1'
        'platform-layout-warm-10k-40 = 0.1'
    ) -join "`n"
    Write-Utf8 -Path $measurements -Text $passing
    $result = Run-Script -Path $perfGate -Arguments @('-BudgetsPath', $budgets, '-Root', $root, '-MeasurementFile', $measurements)
    Add-Case 'perf: measurements inside their budgets pass' $result.Code $true

    $regressed = @(
        'text-open-100mb = 10000'
        'text-edit-100mb = 5'
        'syntax-highlights-10k-40 = 0.1'
        'platform-layout-warm-10k-40 = 0.1'
    ) -join "`n"
    Write-Utf8 -Path $measurements -Text $regressed
    $result = Run-Script -Path $perfGate -Arguments @('-BudgetsPath', $budgets, '-Root', $root, '-MeasurementFile', $measurements)
    Add-Case 'perf: a planted regression fails' $result.Code $false

    $missing = @('text-open-100mb = 10000') -join "`n"
    Write-Utf8 -Path $measurements -Text $missing
    $result = Run-Script -Path $perfGate -Arguments @('-BudgetsPath', $budgets, '-Root', $root, '-MeasurementFile', $measurements)
    Add-Case 'perf: a missing measurement fails' $result.Code $false
} finally {
    Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Output ''
if ($failures.Count -gt 0) {
    Write-Output ("{0} of {1} cases did not behave as expected:" -f $failures.Count, $cases)
    foreach ($failure in $failures) { Write-Output ("- {0}" -f $failure) }
    exit 1
}
Write-Output ("{0} cases behaved as expected." -f $cases)
exit 0
