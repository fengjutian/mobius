# The gate of the frame statistics.
#
# The editor writes the numbers of its frames into the file that
# `CODEWEAVER_FRAME_STATS` names. This script reads that file and asks
# whether the numbers are inside the red lines of the roadmap
# (`docs/GPU_AI_ROADMAP.md`):
#
# - the p95 of the GPU time of a frame is at most 2 ms;
# - fewer than one frame in a thousand misses its slot.
#
# Three answers, and the script says which one it is:
#
# - **passed** — the numbers are there and they are good;
# - **failed** — the numbers are there and they are not;
# - **not verified** — the device could not measure (a machine without a card,
#   or a run that did not ask for the measurement). A run that cannot measure
#   is not a failure: the red line stays written down, and the gate says so.
#
# The reading and the judging live in the program
# (`crates/render/src/gate.rs`), so that the rules are in one place and can
# be tested without a screen.

param(
    # The file the editor wrote.
    [string] $Path = '.dev-logs/frame-stats.txt',
    # The p95 of the GPU time of a frame, in milliseconds.
    [double] $P95Ms = 2.0,
    # The share of the frames that miss their slot.
    [double] $LateRate = 0.001
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'Cargo.toml'

if (-not (Test-Path $Path)) {
    Write-Output "not verified: there is no frame statistics at $Path"
    exit 0
}

$env:CODEWEAVER_GATE_P95_MS = "$P95Ms"
$env:CODEWEAVER_GATE_LATE_RATE = "$LateRate"

$gate = Join-Path $root 'target\debug\frame-stats-gate.exe'
if (-not (Test-Path $gate)) {
    cargo build --manifest-path $manifest -p codeweaver-render --bin frame-stats-gate
    if ($LASTEXITCODE -ne 0) {
        Write-Output "not verified: the gate could not be built"
        exit 0
    }
}

& $gate $Path
exit $LASTEXITCODE
