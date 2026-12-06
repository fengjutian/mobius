# The drill of the faults.
#
# The red lines of the roadmap (`docs/GPU_AI_ROADMAP.md`, section 2) are about
# what the editor does when the device is under pressure: the memory of the
# device may be full without the editor crashing, a device that is lost has to
# be made again, and the background layer must not make the frame late.
#
# The drill runs those faults on purpose. It is headless: it needs neither a
# window nor a screen, so it runs everywhere, CI included. The device is
# really destroyed in the third drill, and another one is really made.
#
# The program is `crates/render/src/bin/fault-drill.rs`; the rules live in the
# render crate, so they are in one place and can be tested without a screen.
#
# Two answers:
#
# - **passed** - every drill held;
# - **failed** - a drill did not hold, and the line says why.
#
# A drill that could not measure (a machine without a device) says so and does
# not fail: the red line stays written down.

param(
    # The file the drill writes its report into.
    [string] $Report = '.dev-logs/fault-drill.txt'
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'Cargo.toml'

$drill = Join-Path $root 'target\debug\fault-drill.exe'
if (-not (Test-Path $drill)) {
    cargo build --manifest-path $manifest -p codeweaver-render --bin fault-drill
    if ($LASTEXITCODE -ne 0) {
        Write-Output 'failed: the drill could not be built'
        exit 1
    }
}

& $drill --report $Report
exit $LASTEXITCODE
