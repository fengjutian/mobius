# The window-level regression, run one script after another.
#
# The editor has thirty-six checks under this folder. Each one of them opens
# the editor, does one thing in the window, and says whether it worked. Run
# them one by one, and the result is a picture of what the window really does.
#
# Why a runner:
#
# 1. The checks take the desktop over: they open windows, move the mouse and
#    type keys. Running them all at once makes them fight each other, so the
#    runner runs them one after another and waits for each one to finish.
# 2. A check that hangs would keep the machine busy forever, so every check
#    has a time limit and the runner kills it when the limit is reached.
# 3. A check that leaves the editor running would make the next one find the
#    wrong window, so the runner closes what the check left behind.
# 4. The result has to be written down: the report says which check passed,
#    which one failed and how long each one took.
#
# Two groups of checks:
#
# - window: the checks that need the desktop. They open the editor and drive
#   it with the mouse and the keyboard.
# - external: the checks that need a real program instead of the desktop
#   (a real language server, a real debugger, a real extension host, a real
#   git). They do not take the desktop over, so they are safe to run while
#   somebody is working.
#
# Usage:
#
#   pwsh -File tools\run-window-regression.ps1                 # the window group
#   pwsh -File tools\run-window-regression.ps1 -Group external # no desktop
#   pwsh -File tools\run-window-regression.ps1 -Filter 'git*'  # only some
#
# The runner never runs a check on its own: it runs them in the order of
# their names and writes the report to .dev-logs\regression.

param(
    # Which checks to run.
    [ValidateSet('window', 'external', 'all')]
    [string]$Group = 'window',

    # Only the checks whose file name matches this pattern.
    [string]$Filter = '*',

    # How long one check may take, in seconds.
    [int]$TimeoutSeconds = 300,

    # Where the report and the logs of the checks are written.
    [string]$ReportDirectory = '',

    # Do not build the editor before the checks.
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$reportDir = if ($ReportDirectory) {
    $ReportDirectory
} else {
    Join-Path $root '.dev-logs\regression'
}
New-Item -ItemType Directory -Force -Path $reportDir | Out-Null
# The checks that drive the window are the ones that look for a window whose
# title ends with the name of the editor. The rest need a real program.
$windowChecks = @()
$externalChecks = @()
foreach ($file in Get-ChildItem -Path $PSScriptRoot -Filter '*-check.ps1' -File | Sort-Object Name) {
    $text = Get-Content -Path $file.FullName -Raw
    if ($text -like '*EndsWith("M\u00f6bius Editor")*') {
        $windowChecks += $file
    } else {
        $externalChecks += $file
    }
}

$selected = switch ($Group) {
    'window' { $windowChecks }
    'external' { $externalChecks }
    'all' { $windowChecks + $externalChecks }
}
$selected = @($selected | Where-Object { $_.Name -like $Filter })
if ($selected.Count -eq 0) {
    Write-Output "No check matches '$Filter' in the group '$Group'."
    exit 2
}

Write-Output ("Checks to run: {0} ({1})" -f $selected.Count, $Group)

# The checks open the editor, so it has to be built. The build is skipped when
# the binary is already there and the caller says so.
$exe = Join-Path $root 'target\debug\mobius-editor.exe'
if (-not $SkipBuild) {
    Write-Output 'Building the editor...'
    $env:TEMP = Join-Path $root '.tmp-tests\regression'
    $env:TMP = $env:TEMP
    New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null
    Push-Location $root
    try {
        & cargo build -p mobius-editor
        if ($LASTEXITCODE -ne 0) {
            Write-Output 'The editor did not build, so no check can run.'
            exit 3
        }
    } finally {
        Pop-Location
    }
} elseif (-not (Test-Path $exe)) {
    Write-Output "The editor is not built yet ($exe). Run without -SkipBuild."
    exit 3
}

# Closes the editor a check left behind, so the next check does not find the
# window of the check before it.
function Stop-StrayEditor {
    Get-Process -Name 'mobius-editor' -ErrorAction SilentlyContinue |
        ForEach-Object {
            try { $_.Kill() } catch { }
        }
    Start-Sleep -Milliseconds 300
}

# Asks the machine whether the mouse and the keyboard reach its windows.
#
# A machine whose agent runs as a service (a CI runner) has no desktop that
# somebody is sitting at, and the clicks land nowhere. A check that fails
# there is not a fault of the editor. The probe answers the question with
# evidence, so that the report can say "not verified here" instead of
# guessing.
$probe = @{ ran = $false; interactive = $null; inFront = $null; mouse = $null; keyboard = $null; note = '' }
if ($Group -ne 'external') {
    $probeScript = Join-Path $PSScriptRoot 'probe-desktop-input.ps1'
    if (Test-Path $probeScript) {
        $probeOut = Join-Path $reportDir 'desktop-input.out.log'
        $probeErr = Join-Path $reportDir 'desktop-input.err.log'
        Write-Output '--- asking the machine whether the mouse and the keyboard reach its windows'
        $probeProcess = Start-Process -FilePath 'powershell.exe' `
            -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$probeScript`"") `
            -PassThru -NoNewWindow -RedirectStandardOutput $probeOut -RedirectStandardError $probeErr
        # The handle of the process is taken while it is still running: without
        # it, the exit code of a process that is gone is empty.
        $null = $probeProcess.Handle
        $probeProcess.WaitForExit(120 * 1000) | Out-Null
        $probeProcess.WaitForExit()
        $probeAnswer = Join-Path $root '.dev-logs\desktop-input.json'
        if (Test-Path $probeAnswer) {
            try {
                $found = Get-Content -Path $probeAnswer -Raw -Encoding UTF8 | ConvertFrom-Json
                $probe.ran = $true
                $probe.interactive = [bool]$found.interactive
                $probe.inFront = [bool]$found.inFront
                $probe.mouse = [bool]$found.mouse
                $probe.keyboard = [bool]$found.keyboard
            } catch {
                $probe.note = 'the answer of the probe could not be read'
            }
        } else {
            $probe.note = 'the probe did not answer'
        }
        Write-Output ("    the mouse reaches the windows: {0}; the keyboard reaches them: {1}" -f $probe.mouse, $probe.keyboard)
    } else {
        $probe.note = 'the probe is not there'
    }
}

$results = @()
foreach ($check in $selected) {
    $name = $check.BaseName
    $stdout = Join-Path $reportDir "$name.out.log"
    $stderr = Join-Path $reportDir "$name.err.log"
    Write-Output "--- $name"
    Stop-StrayEditor

    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process -FilePath 'powershell.exe' `
        -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$($check.FullName)`"") `
        -PassThru -NoNewWindow -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    # The handle of the process is taken while it is still running. Without
    # it, the exit code of a process that is gone is empty — and a check that
    # passed would be judged as failed. Windows PowerShell reads the exit
    # code only when the handle is there; PowerShell 7 does it either way.
    $null = $process.Handle
    $finished = $process.WaitForExit($TimeoutSeconds * 1000)
    if (-not $finished) {
        try { $process.Kill() } catch { }
        $watch.Stop()
        $results += [pscustomobject]@{
            name = $name; group = $Group; result = 'timeout'
            seconds = [int]$watch.Elapsed.TotalSeconds; exit = -1; log = $stdout
            assertions = @(); note = ''; why = ''
        }
        Write-Output ("    timed out after {0}s" -f $TimeoutSeconds)
        continue
    }
    $watch.Stop()
    # The exit code is only there once the process is really done.
    $process.WaitForExit()
    $code = $process.ExitCode
    if ($null -eq $code) { $code = -1 }
    $verdict = if ($code -eq 0) { 'passed' } elseif ($code -eq 2) { 'not verified' } else { 'failed' }

    # The check writes down what it found, one line per thing it looked at.
    # The exit code says only that something went wrong; the lines say what,
    # and that is what a reader of the report needs.
    $assertions = @()
    $note = ''
    $own = Join-Path $root ".dev-logs\$name.json"
    if (Test-Path $own) {
        try {
            $found = Get-Content -Path $own -Raw -Encoding UTF8 | ConvertFrom-Json
            if ($null -eq $found.checks) {
                # The report of the check has another shape: it says something
                # else about the run. The exit code is the verdict then.
                $note = 'the report of the check has another shape'
            } else {
                foreach ($one in @($found.checks)) {
                    $assertions += [pscustomobject]@{
                        name = $one.name; ok = [bool]$one.ok; detail = [string]$one.detail
                    }
                }
                $note = ("{0} of {1} things it looked at" -f $found.passed, ($found.passed + $found.failed))
                # The things the check looked at decide the verdict, not only the
                # exit code: a check that says "this one is wrong" and still
                # leaves with the code 0 must not be counted as a pass.
                if ($verdict -eq 'passed' -and [int]$found.failed -gt 0) {
                    $verdict = 'failed'
                    $note = ("{0} (the check said so, even though it left with the code 0)" -f $note)
                }
                # A check that says why it could not be judged says it in the
                # report: the reason is what a reader of the report needs.
                if ($found.note) { $note = [string]$found.note }
            }
        } catch {
            $note = 'the report of the check could not be read'
        }
    } elseif ($verdict -ne 'passed') {
        # The report is not where the runner looks for it. That is not the
        # same as "the script crashed": some checks write their report under
        # another name, and some never write one at all. Say what is known.
        $note = "the check left with the code $code and wrote no report at $own"
    }

    # A check that drives a device this machine does not have cannot be
    # judged here: it is "not verified", not "failed". The device the check
    # uses is read out of the check itself, so the answer follows what the
    # check really does.
    $why = ''
    if ($verdict -ne 'passed' -and $probe.ran) {
        $text = Get-Content -Path $check.FullName -Raw
        $usesMouse = ($text -match 'mouse_event') -or ($text -match 'Click-At')
        $usesKeys = ($text -match 'keybd_event') -or ($text -match 'Send-Chord')
        if ($usesMouse -and -not $probe.mouse) {
            $verdict = 'not verified'
            $why = 'the mouse does not reach the windows of this machine'
        } elseif ($usesKeys -and -not $probe.keyboard) {
            $verdict = 'not verified'
            $why = 'the keyboard does not reach the windows of this machine'
        }
    }

    $results += [pscustomobject]@{
        name = $name; group = $Group; result = $verdict
        seconds = [int]$watch.Elapsed.TotalSeconds; exit = $code; log = $stdout
        assertions = $assertions; note = $note; why = $why
    }
    Write-Output ("    {0} ({1}s, exit {2}) {3} {4}" -f $verdict, [int]$watch.Elapsed.TotalSeconds, $code, $note, $why)
}
Stop-StrayEditor

$failed = @($results | Where-Object { $_.result -eq 'failed' -or $_.result -eq 'timeout' })
$stamp = Get-Date -Format 'yyyy-MM-dd HH:mm:ss'

# How many things the checks looked at, and how many of them went wrong.
$looked = 0
$lookedBad = 0
foreach ($result in $results) {
    foreach ($one in @($result.assertions)) {
        $looked += 1
        if (-not $one.ok) { $lookedBad += 1 }
    }
}

$report = Join-Path $reportDir 'report.md'
# The report of the group is written next to the report of the run: two
# groups do not overwrite each other's evidence.
$groupReport = Join-Path $reportDir "report-$Group.md"
$notVerified = @($results | Where-Object { $_.result -eq 'not verified' })
$passedCount = $results.Count - $failed.Count - $notVerified.Count
$lines = @()
$lines += '# The window-level regression'
$lines += ''
$lines += ("Run at {0}. Group: {1}. {2} checks: {3} passed, {4} failed, {5} could not be verified on this machine." -f $stamp, $Group, $results.Count, $passedCount, $failed.Count, $notVerified.Count)
$lines += ''
$lines += ("Of the things the checks looked at, {0} went wrong." -f $lookedBad)
$lines += ''
$lines += '## The machine'
$lines += ''
# The session is not a desktop that somebody is sitting at when the runner
# runs the agent as a service. The checks that click with the mouse need
# one, and a check that fails only there is not proof of a fault.
$lines += ('- the session is interactive: {0}' -f [Environment]::UserInteractive)
$lines += ('- the system: {0}' -f [System.Environment]::OSVersion.VersionString)
if ($probe.ran) {
    $lines += ('- the probe window came to the front: {0}' -f $probe.inFront)
    $lines += ('- the mouse reaches the windows: {0}' -f $probe.mouse)
    $lines += ('- the keyboard reaches the windows: {0}' -f $probe.keyboard)
} elseif ($Group -eq 'external') {
    # The group that needs a real program and not the desktop does not need
    # to know what the mouse and the keyboard can do.
    $lines += '- the mouse and the keyboard were not asked about: this group does not take the desktop over'
} else {
    $lines += ('- the mouse and the keyboard were not asked about: {0}' -f $probe.note)
}
$lines += ''
$lines += '| check | result | seconds | exit | log |'
$lines += '|---|---|---:|---:|---|'
foreach ($result in $results) {
    $lines += ('| {0} | {1} | {2} | {3} | `{4}` |' -f $result.name, $result.result, $result.seconds, $result.exit, (Split-Path -Leaf $result.log))
}
$lines += ''
if ($notVerified.Count -gt 0) {
    $lines += '## What could not be verified here'
    $lines += ''
    $lines += 'These checks could not be judged on this machine: what they need is not here. They are not proof of a fault: run them on a machine that has it.'
    $lines += ''
    foreach ($result in $notVerified) {
        $lines += ('- {0}: {1}' -f $result.name, $(if ($result.why) { $result.why } else { $result.note }))
    }
    $lines += ''
}
if ($failed.Count -gt 0) {
    $lines += '## What failed'
    $lines += ''
    foreach ($result in $failed) {
        $lines += ("### {0} ({1})" -f $result.name, $result.result)
        $lines += ''
        if ($result.note) {
            $lines += $result.note
            $lines += ''
        }
        $bad = @($result.assertions | Where-Object { -not $_.ok })
        if ($bad.Count -gt 0) {
            $lines += '| what it looked at | result | what it saw |'
            $lines += '|---|---|---|'
            foreach ($one in $bad) {
                $lines += ('| {0} | FAILED | {1} |' -f $one.name, $one.detail)
            }
            $lines += ''
        }
        $lines += ('The error output of the check is in `{0}`.' -f (Split-Path -Leaf $result.log))
        $lines += ''
    }
}
[System.IO.File]::WriteAllLines($report, $lines, (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllLines($groupReport, $lines, (New-Object System.Text.UTF8Encoding($false)))

$json = Join-Path $reportDir 'report.json'
[System.IO.File]::WriteAllText($json, ($results | ConvertTo-Json -Depth 4), (New-Object System.Text.UTF8Encoding($false)))

# The verdict is written down as well: the workflow that runs this has to be
# able to tell "a check failed" from "a check could not be judged here", and
# the exit code of a script is not enough to say which one it was.
$verdict = if ($failed.Count -gt 0) {
    'failed'
} elseif ($notVerified.Count -gt 0) {
    'not verified'
} else {
    'passed'
}
[System.IO.File]::WriteAllText(
    (Join-Path $reportDir 'verdict.txt'), $verdict, (New-Object System.Text.UTF8Encoding($false)))

Write-Output ''
Write-Output ("Report: {0}" -f $report)
Write-Output ("{0} passed, {1} failed, {2} could not be verified on this machine." -f $passedCount, $failed.Count, $notVerified.Count)
if ($failed.Count -gt 0) {
    exit 1
}
if ($notVerified.Count -gt 0) {
    # Nothing failed that this machine can see, but some of the checks could
    # not be judged here. That is not a pass, and it is not a fail either.
    exit 2
}
exit 0
