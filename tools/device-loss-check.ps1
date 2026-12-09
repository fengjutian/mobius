# The window-level check of the device that is lost on purpose.
#
# The red line of the roadmap: a device that is lost on purpose has to be made
# again within two seconds, and the work that was not saved may not be lost
# with it.
#
# The fault is put in by the editor itself, through the environment:
#
# - CODEWEAVER_FAULT_DEVICE_LOSS names the file whose appearing sets the
#   fault off. The check writes that file when the editor is up.
# - CODEWEAVER_FAULT_REPORT names the file the editor writes what it found
#   into.
#
# What the check proves, in the window and not in a unit test:
#
# 1. The device of the window is really destroyed, and the editor says so.
# 2. Another device is made within two seconds.
# 3. The window is drawn again: the ground of the text is the ground of the
#    editor, not the white of a window that draws nothing.
# 4. The work that was not saved is still on the screen: the line of the
#    marker is on the screen after the loss, and the file on the disk does not
#    have it.
#
# The check does not type anything and does not click anything: it looks at
# the window and at the files. That is on purpose - the fault is set off by a
# file, and the recovery is measured by the editor itself.
#
# The script is written without a byte order mark on purpose: it has no
# Chinese in it, and a script with Chinese in it has to have one, or Windows
# PowerShell reads it as something else.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\debug\mobius-editor.exe'
$logs = Join-Path $root '.dev-logs'
$run = Join-Path $env:LOCALAPPDATA 'CodeWeaver\check'

# The places of the parts of the window are read from the file the editor
# writes them into: a number that is written down twice goes wrong.
. (Join-Path $PSScriptRoot 'window-layout.ps1')
$layoutFile = New-LayoutFile (Join-Path $run 'layout.json')
$env:CODEWEAVER_LAYOUT_FILE = $layoutFile

# The settings of the person who runs the check are not the ones of the
# check: the theme the editor is drawn with has to be the one the check
# decides, or its colours are the ones of another theme.
$appData = Join-Path $run ([System.IO.Path]::GetFileNameWithoutExtension($PSCommandPath))
$env:APPDATA = $appData
New-Item -ItemType Directory -Force -Path (Join-Path $appData 'CodeWeaver') | Out-Null

# The theme the check is drawn with.
[System.IO.File]::WriteAllText(
    (Join-Path $appData 'CodeWeaver\settings.json'),
    '{ "workbench.colorTheme": "CodeWeaver Dark" }',
    [Text.UTF8Encoding]::new($false))

# The fault: the file that sets it off, and the file the editor writes what
# it found into.
$trigger = Join-Path $run 'lose-the-device'
$faultReport = Join-Path $run 'fault-report.json'
$env:CODEWEAVER_FAULT_DEVICE_LOSS = $trigger
$env:CODEWEAVER_FAULT_REPORT = $faultReport

# The file of the check: one short line, so that the line of the marker that
# the fault puts there is easy to tell apart from it.
$project = Join-Path $run 'device-loss-project'
$source = Join-Path $project 'notes.txt'
$shotBefore = Join-Path $logs 'device-loss-before.png'
$shotAfter = Join-Path $logs 'device-loss-after.png'
$report = Join-Path $logs 'device-loss-check.json'

# The text the fault puts into the document. It is the same text the editor
# puts there, so that the check and the editor are talking about the same
# thing.
$MARKER = 'unsaved-marker-of-the-lost-device'

$sig = @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public class Win32 {
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc callback, IntPtr extra);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder text, int max);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int command);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
  [DllImport("user32.dll")] public static extern IntPtr GetThreadDpiAwarenessContext();

  public delegate bool EnumProc(IntPtr h, IntPtr extra);
  public struct RECT { public int Left, Top, Right, Bottom; }
  public struct POINT { public int X, Y; }

  public static IntPtr Find(uint wanted) {
    IntPtr found = IntPtr.Zero;
    EnumWindows(delegate(IntPtr h, IntPtr extra) {
      uint pid;
      GetWindowThreadProcessId(h, out pid);
      if (pid != wanted) return true;
      if (!IsWindowVisible(h)) return true;
      var text = new StringBuilder(256);
      GetWindowText(h, text, 256);
      // The title of the window says which file is on screen, so the
      // title ends with the name of the editor instead of being the
      // name of the editor alone.
      if (!text.ToString().EndsWith("M\u00f6bius Editor")) return true;
      RECT r;
      if (!GetClientRect(h, out r) || r.Right <= 0 || r.Bottom <= 0) return true;
      found = h;
      return false;
    }, IntPtr.Zero);
    return found;
  }
}
'@
Add-Type -TypeDefinition $sig
Add-Type -AssemblyName System.Drawing

[Win32]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null
$awareness = [Win32]::GetThreadDpiAwarenessContext()
$scriptIsAware = ($awareness -eq [IntPtr](-4)) -or ($awareness -eq [IntPtr](-3))
Write-Output "the script is scale aware: $scriptIsAware"

$TOPMOST = [IntPtr](-1)
$SWP_SHOWWINDOW = 0x0040

# The colours the check looks for. They are the colours of the theme the
# check writes into the settings of the editor.
$GROUND_RGB = @(3, 3, 4)       # the ground of the text, editor.background
$TEXT_RGB = @(224, 230, 240)   # the text of the document, editor.foreground

if (-not (Test-Path $exe)) {
    throw "the editor is not built; run 'cargo build -p mobius-editor' first"
}

# The check drives the editor that is on disk, so that one has to be the one
# the sources describe.
$editorCrates = @('app', 'platform', 'render', 'text', 'syntax', 'lsp', 'dap', 'ui', 'workspace', 'workbench', 'editor-core', 'agent-acp', 'agent-ui', 'diff')
$newest = $editorCrates | ForEach-Object {
    $crate = Join-Path $root "crates\$_"
    if (Test-Path $crate) {
        Get-ChildItem -Path (Join-Path $crate 'src') -Recurse -Include *.rs -ErrorAction SilentlyContinue
    }
} | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($newest -and (Get-Item $exe).LastWriteTime -lt $newest.LastWriteTime) {
    throw "the editor is older than its sources; run 'cargo build -p mobius-editor' first"
}

# The editor is started from a folder of its own, outside the workspace.
New-Item -ItemType Directory -Force -Path $run | Out-Null
$runExe = Join-Path $run 'mobius-editor.exe'
Copy-Item $exe $runExe -Force
Write-Output "the editor runs from $runExe"

New-Item -ItemType Directory -Force -Path $logs | Out-Null

# The files of the check: one file with one short line in it.
if (Test-Path $project) { Remove-Item -Recurse -Force $project }
New-Item -ItemType Directory -Force -Path $project | Out-Null
[System.IO.File]::WriteAllText(
    $source,
    "one",
    (New-Object System.Text.UTF8Encoding($false)))
Write-Output "the file of the check: $source"

# The fault has not gone off yet, and the report of the last run is not the
# report of this one.
if (Test-Path $trigger) { Remove-Item -Force $trigger }
if (Test-Path $faultReport) { Remove-Item -Force $faultReport }

$script:Factor = 1.0
$script:Scale = 1.0

# The scale of the window: the editor draws in the pixels of the screen, and
# its own places are given in the pixels of the window.
function To-Screen([double]$logical) {
    return [int]($logical * $script:Scale)
}

# The pixels of the screen, when the script is not aware of the scale.
function To-Physical([double]$value) {
    if ($scriptIsAware) { return $value }
    return $value * $script:Factor
}

function Save-Window([IntPtr]$handle, [string]$path) {
    $client = New-Object Win32+RECT
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        [Win32]::ShowWindow($handle, 9) | Out-Null
        Set-CheckWindow $handle 1201 751
        Start-Sleep -Seconds 2
        [Win32]::GetClientRect($handle, [ref]$client) | Out-Null
        if ($client.Right -gt 0 -and $client.Bottom -gt 0) { break }
        Write-Host "the window has no client area (attempt $($attempt + 1)), restoring it again"
    }
    if ($client.Right -le 0 -or $client.Bottom -le 0) {
        throw 'the editor window has no client area to capture'
    }

    $window = New-Object Win32+RECT
    [Win32]::GetWindowRect($handle, [ref]$window) | Out-Null
    $origin = New-Object Win32+POINT
    [Win32]::ClientToScreen($handle, [ref]$origin) | Out-Null

    $width = [int](To-Physical ($window.Right - $window.Left))
    $height = [int](To-Physical ($window.Bottom - $window.Top))
    $bitmap = New-Object System.Drawing.Bitmap $width, $height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $hdc = $graphics.GetHdc()
    $ok = [Win32]::PrintWindow($handle, $hdc, 2)
    $graphics.ReleaseHdc($hdc)
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose()
    return @{
        Bitmap = $bitmap
        Ok = $ok
        Left = $origin.X - $window.Left
        Top = $origin.Y - $window.Top
        Width = [int](To-Physical $client.Right)
        Height = [int](To-Physical $client.Bottom)
    }
}

# Counts the pixels of one colour in a rectangle of the picture.
function Count-Color($picture, [int]$left, [int]$top, [int]$width, [int]$height, [int[]]$rgb, [int]$tolerance) {
    $count = 0
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $picture.Height) { continue }
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            if ([Math]::Abs($pixel.R - $rgb[0]) -le $tolerance -and
                [Math]::Abs($pixel.G - $rgb[1]) -le $tolerance -and
                [Math]::Abs($pixel.B - $rgb[2]) -le $tolerance) {
                $count++
            }
        }
    }
    return $count
}

# Counts the pixels of one colour in a rectangle of the client area.
function Count-In($shot, [int]$left, [int]$top, [int]$width, [int]$height, [int[]]$rgb, [int]$tolerance) {
    return Count-Color $shot.Bitmap ($shot.Left + $left) ($shot.Top + $top) $width $height $rgb $tolerance
}

# The ground the text is drawn on: the most common colour of the area.
#
# The colour is not written down here on purpose: the editor may draw its
# ground in another colour tomorrow, and the check is about the text that is
# on the screen, not about the colour of the ground under it.
function Get-Ground($picture, [int]$left, [int]$top, [int]$width, [int]$height) {
    $counts = @{}
    for ($y = $top; $y -lt $top + $height; $y += 2) {
        for ($x = $left; $x -lt $left + $width; $x += 2) {
            $pixel = $picture.GetPixel($x, $y)
            $key = "$($pixel.R),$($pixel.G),$($pixel.B)"
            if ($counts.ContainsKey($key)) { $counts[$key] += 1 } else { $counts[$key] = 1 }
        }
    }
    $best = $null
    $most = 0
    foreach ($key in $counts.Keys) {
        if ($counts[$key] -gt $most) { $most = $counts[$key]; $best = $key }
    }
    if (-not $best) { return @(0, 0, 0) }
    $parts = $best.Split(',')
    return @([int]$parts[0], [int]$parts[1], [int]$parts[2])
}

# The rows of the text: every band of rows that has something on it that is
# not the ground.
function Get-Bands($picture, [int]$left, [int]$top, [int]$width, [int]$height, [int[]]$ground) {
    $bands = @()
    $open = $null
    for ($y = $top; $y -lt $top + $height; $y++) {
        $ink = 0
        for ($x = $left; $x -lt $left + $width; $x++) {
            $pixel = $picture.GetPixel($x, $y)
            if ([Math]::Abs($pixel.R - $ground[0]) -gt 6 -or
                [Math]::Abs($pixel.G - $ground[1]) -gt 6 -or
                [Math]::Abs($pixel.B - $ground[2]) -gt 6) {
                $ink++
                if ($ink -gt 3) { break }
            }
        }
        if ($ink -gt 3) {
            if ($null -eq $open) { $open = @{ Top = $y; Bottom = $y } }
            else { $open.Bottom = $y }
        }
        elseif ($null -ne $open) {
            $bands += $open
            $open = $null
        }
    }
    if ($null -ne $open) { $bands += $open }
    return $bands
}

# The bands of the text of the document, in the picture of the window.
function Measure-Text($shot, $places) {
    $textLeft = $shot.Left + (To-Screen $places.TextLeft)
    $textTop = $shot.Top + (To-Screen $places.TextTop)
    $textWidth = To-Screen $places.BodyWidth
    $textHeight = To-Screen ($places.StatusBarTop - $places.TextTop)
    $ground = Get-Ground $shot.Bitmap $textLeft $textTop $textWidth $textHeight
    return @{
        Ground = $ground
        Bands = @(Get-Bands $shot.Bitmap $textLeft $textTop $textWidth $textHeight $ground)
        Left = $textLeft
        Top = $textTop
        Width = $textWidth
        Height = $textHeight
    }
}

# The width of a band of text, in the pixels of the picture.
function Width-Of-Band($shot, $band, $text) {
    $last = $text.Left
    for ($x = $text.Left; $x -lt $text.Left + $text.Width; $x++) {
        $found = $false
        for ($y = $band.Top; $y -le $band.Bottom; $y++) {
            $pixel = $shot.Bitmap.GetPixel($x, $y)
            if ([Math]::Abs($pixel.R - $text.Ground[0]) -gt 6 -or
                [Math]::Abs($pixel.G - $text.Ground[1]) -gt 6 -or
                [Math]::Abs($pixel.B - $text.Ground[2]) -gt 6) {
                $found = $true
                break
            }
        }
        if ($found) { $last = $x }
    }
    return ($last - $text.Left)
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'device-loss-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'device-loss-app-err.log') -PassThru
    $handle = [IntPtr]::Zero
    for ($i = 0; $i -lt 60; $i++) {
        Start-Sleep -Milliseconds 250
        $process.Refresh()
        if (-not $process.HasExited) {
            $handle = [Win32]::Find([uint32]$process.Id)
            if ($handle -ne [IntPtr]::Zero) { break }
        }
    }
    if ($handle -eq [IntPtr]::Zero) { throw 'the editor window never appeared' }
    Start-Sleep -Seconds 3
    $script:Factor = [Win32]::GetDpiForWindow($handle) / 96.0
    $script:Scale = $script:Factor
    Set-CheckWindow $handle 1200 750
    Start-Sleep -Seconds 2
    return @{ Process = $process; Handle = $handle }
}

# Waits for the editor to write the report of the fault, and reads it.
function Wait-For-Fault([string]$path) {
    for ($attempt = 0; $attempt -lt 120; $attempt++) {
        if (Test-Path $path) {
            try {
                $text = Get-Content -Path $path -Raw -Encoding UTF8
                if ($text) { return ($text | ConvertFrom-Json) }
            } catch {
                # The file is half written: it is read again in a moment.
            }
        }
        Start-Sleep -Milliseconds 250
    }
    return $null
}

$script:checks = @()
function Check([string]$name, [bool]$ok, [string]$detail) {
    $script:checks += @{ name = $name; ok = $ok; detail = $detail }
    Write-Host ("{0}: {1} ({2})" -f $name, $(if ($ok) { 'passed' } else { 'FAILED' }), $detail)
}

try {
    $editor = Start-Editor @($source)
    $handle = $editor.Handle
    try {
        Write-Host "editor window: $handle, scale $($script:Factor)"

        # The window is drawn before the fault: the ground of the text is the
        # ground of the editor, and there is one line of text on the screen.
        $beforeShot = Save-Window $handle $shotBefore
        Write-Host "saved $shotBefore"
        $layout = Get-LayoutOf $layoutFile ($beforeShot.Height / $script:Scale)
        $places = Get-Places $layout
        $beforeText = Measure-Text $beforeShot $places
        Write-Host "the text of the document before the fault: $($beforeText.Bands.Count) bands of text"
        Check 'the window is drawn before the device is lost' `
            ($beforeText.Bands.Count -ge 1) "$($beforeText.Bands.Count) bands of text on the screen"

        # The fault goes off: the file that sets it off appears, and the
        # editor destroys its own device.
        [System.IO.File]::WriteAllText($trigger, 'go')
        Write-Host "the fault is set off: $trigger"

        # The editor notices, makes another device, and writes down what
        # happened.
        $fault = Wait-For-Fault $faultReport
        if ($null -eq $fault) {
            Check 'the editor wrote the report of the fault' $false "there is no report in $faultReport"
            $passed = @($script:checks | Where-Object { $_.ok }).Count
            $failed = @($script:checks | Where-Object { -not $_.ok }).Count
            @{ checks = $script:checks; passed = $passed; failed = $failed } |
                ConvertTo-Json -Depth 4 | Set-Content -Path $report -Encoding UTF8
            Write-Host "the report is in $report"
            exit 1
        }
        Write-Host "the editor says: $($fault.line)"

        Check 'the device of the window was really lost' `
            ([bool]$fault.lost) "the device said: $($fault.reason)"
        Check 'the editor made another device' `
            ([bool]$fault.recovered) "the report says: $($fault.line)"
        Check 'the device came back within two seconds' `
            ([double]$fault.recoveryMs -le [double]$fault.limitMs) `
            "$([double]$fault.recoveryMs) ms of the $([double]$fault.limitMs) ms of the red line"
        Check 'the work that was not saved is still there' `
            ([bool]$fault.textKept -and [bool]$fault.dirtyKept) `
            "the text is the same: $($fault.textKept), and it is still not saved: $($fault.dirtyKept)"

        # The file on the disk does not have the marker in it: the work of the
        # person really was not saved, and the device did not save it either.
        $onDisk = Get-Content -Path $source -Raw -Encoding UTF8
        Check 'the work of the person was not saved to the disk' `
            (-not $onDisk.Contains($MARKER)) "the file on the disk says: $onDisk"

        # The window is drawn again, and the marker is on the screen.
        $afterShot = Save-Window $handle $shotAfter
        Write-Host "saved $shotAfter"
        $afterText = Measure-Text $afterShot $places
        $ground = Count-In $afterShot (To-Screen $places.TextLeft) (To-Screen $places.TextTop) `
            (To-Screen $places.BodyWidth) (To-Screen ($places.StatusBarTop - $places.TextTop)) `
            $GROUND_RGB 2
        $area = [Math]::Max(1, (To-Screen $places.BodyWidth) * (To-Screen ($places.StatusBarTop - $places.TextTop)))
        Write-Host "pixels of the ground of the text: $ground of $area"
        Check 'the window is drawn again after the device came back' `
            ($ground -gt ($area / 2)) "$ground pixels of the ground of the editor of $area"

        Write-Host "the text of the document after the fault: $($afterText.Bands.Count) bands of text"
        Check 'the text of the document is on the screen again' `
            ($afterText.Bands.Count -ge 2) "$($afterText.Bands.Count) bands of text on the screen"

        if ($afterText.Bands.Count -ge 2) {
            $first = Width-Of-Band $afterShot $afterText.Bands[0] $afterText
            $second = Width-Of-Band $afterShot $afterText.Bands[1] $afterText
            Write-Host "the width of the first line: $first, of the second: $second"
            # The first line is the file of the check ("one"), and the second
            # is the marker the fault put there. The marker is much longer.
            Check 'the work that was not saved is still on the screen' `
                (($first -gt 0) -and ($second -gt ($first * 4))) `
                "the line of the file is $first pixels wide, the line of the marker is $second"
        }

        $passed = @($script:checks | Where-Object { $_.ok }).Count
        $failed = @($script:checks | Where-Object { -not $_.ok }).Count
        @{ checks = $script:checks; passed = $passed; failed = $failed } |
            ConvertTo-Json -Depth 4 | Set-Content -Path $report -Encoding UTF8
        Write-Host "the report is in $report"
        Write-Host "passed: $passed, failed: $failed"
        if ($failed -gt 0) { exit 1 }
    }
    finally {
        Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    }
}
catch {
    Write-Host "the check failed: $_"
    exit 1
}
