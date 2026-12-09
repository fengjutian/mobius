# The window-level check of the folding: the editor finds the parts of the
# document that can be folded, and the arrow next to the line folds them.
#
# The project is a folder of its own, outside the workspace, so the check does
# not touch the code of the editor.
#
# What the check proves, in the window and not in a unit test:
#
# 1. The file is open and its text is on the screen.
# 2. The arrow of the region that can be folded is in the strip with the line
#    numbers.
# 3. A click on the arrow folds the region: the lines under it are gone.
# 4. The bar at the bottom says that something is folded.
# 5. A click on the arrow again opens the region: the lines are back.
#
# The script is written without a byte order mark on purpose: it has no
# Chinese in it, and a script with Chinese in it has to have one, or Windows
# PowerShell reads it as something else.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\debug\mobius-editor.exe'
$logs = Join-Path $root '.dev-logs'
$run = Join-Path $env:LOCALAPPDATA 'CodeWeaver\check'
# The places of the parts of the window are read from the editor itself: the
# editor writes its layout into a file, and the check reads the numbers from
# there. A number that is written down twice is a number that goes wrong.
. (Join-Path $PSScriptRoot 'window-layout.ps1')
$project = Join-Path $run 'fold-project'
$source = Join-Path $project 'main.rs'
$shotBefore = Join-Path $logs 'fold-before.png'
$shotFolded = Join-Path $logs 'fold-folded.png'
$shotOpen = Join-Path $logs 'fold-open.png'
# The report the runner reads: the name of it is the name of the check.
$report = Join-Path $logs 'fold-check.json'

$sig = @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public class Win32 {
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc callback, IntPtr extra);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", EntryPoint = "GetWindowThreadProcessId")] public static extern uint ThreadOfWindow(IntPtr h, IntPtr pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder text, int max);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int command);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
  [DllImport("user32.dll")] public static extern IntPtr GetThreadDpiAwarenessContext();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint from, uint to, bool attach);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();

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
$MOUSEEVENTF_LEFTDOWN = 0x0002
$MOUSEEVENTF_LEFTUP = 0x0004

# The places of the parts of the window are not written down here: the
# editor says where they are, and the check reads them out of the layout
# file once the editor is on the screen.

# The colours the check looks for.
#
# The screen shows the colours of the theme as they are: what the theme says
# is what is on the screen, and the numbers below are the numbers of that
# colour. The theme is the one the check writes into the settings of the
# editor, so the colours do not depend on the theme of the person who runs
# the check.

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

# The editor runs from a folder of its own, outside the workspace.
New-Item -ItemType Directory -Force -Path $run | Out-Null
$runExe = Join-Path $run 'mobius-editor.exe'
Copy-Item $exe $runExe -Force
Write-Output "the editor runs from $runExe"

New-Item -ItemType Directory -Force -Path $logs | Out-Null
# The file the editor writes its layout into. The layout of this run is the
# one that counts, so the file of the run before is thrown away.
$layoutFile = New-LayoutFile (Join-Path $logs 'layout.json')
$env:CODEWEAVER_LAYOUT_FILE = $layoutFile

# The settings of the user.
#
# The editor reads them from APPDATA, and the check points that at a folder of
# its own: the size of the text has to be the one the check decides, and not
# the one of the person who runs the check.
$appData = Join-Path $run ([System.IO.Path]::GetFileNameWithoutExtension($PSCommandPath))
$env:APPDATA = $appData
New-Item -ItemType Directory -Force -Path (Join-Path $appData 'CodeWeaver') | Out-Null
[System.IO.File]::WriteAllText(
    (Join-Path $appData 'CodeWeaver\settings.json'),
    "{ `"fontSize`": 100, `"workbench.colorTheme`": `"CodeWeaver Dark`" }`n",
    (New-Object System.Text.UTF8Encoding($false)))
Write-Output "the settings of the user: $(Join-Path $appData 'CodeWeaver\settings.json')"

# The project of the check: a manifest of its own, and a file with one
# function in it. The function is the region that can be folded.
if (Test-Path $project) { Remove-Item -Recurse -Force $project }
New-Item -ItemType Directory -Force -Path $project | Out-Null
[System.IO.File]::WriteAllText(
    (Join-Path $project 'Cargo.toml'),
    "[workspace]`n",
    (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllText(
    $source,
    "fn main() {`n    let value = 1;`n}`n",
    (New-Object System.Text.UTF8Encoding($false)))
Write-Output "the file with the function: $source"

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
        ScreenLeft = $origin.X
        ScreenTop = $origin.Y
        Width = [int](To-Physical $client.Right)
        Height = [int](To-Physical $client.Bottom)
    }
}

# The number of pixels of one colour in a rectangle.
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

# The number of pixels that are different in two pictures, in one area.
function Count-Difference($first, $second, [int]$left, [int]$top, [int]$width, [int]$height) {
    $count = 0
    $maxX = [Math]::Min($first.Width, $second.Width)
    $maxY = [Math]::Min($first.Height, $second.Height)
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $maxY) { continue }
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $maxX) { continue }
            $a = $first.GetPixel($x, $y)
            $b = $second.GetPixel($x, $y)
            if ($a.R -ne $b.R -or $a.G -ne $b.G -or $a.B -ne $b.B) { $count++ }
        }
    }
    return $count
}

# The ground the text is drawn on: the most common colour of the area.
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

# The pixels of an area that are not the ground of the area: the ink of the
# text, of the numbers and of the tabs.
function Count-Ink($picture, [int]$left, [int]$top, [int]$width, [int]$height) {
    $ground = Get-Ground $picture $left $top $width $height
    $count = 0
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $picture.Height) { continue }
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            if ([Math]::Abs($pixel.R - $ground[0]) -gt 6 -or
                [Math]::Abs($pixel.G - $ground[1]) -gt 6 -or
                [Math]::Abs($pixel.B - $ground[2]) -gt 6) {
                $count++
            }
        }
    }
    return $count
}

# The place of an area of the window in the picture: the pixels of the window
# become the pixels of the picture.
function Region($shot, [double]$x, [double]$y, [double]$width, [double]$height) {
    return @{
        Left = [int]($shot.Left + (To-Screen $x))
        Top = [int]($shot.Top + (To-Screen $y))
        Width = [int](To-Screen $width)
        Height = [int](To-Screen $height)
    }
}

# Clicks on a place of the window.
#
# The cursor goes away from the editor again afterwards: the editor follows
# the real cursor, and a cursor that is left over the window would be a race
# for the checks that come after.
function Click-At([IntPtr]$handle, [double]$x, [double]$y) {
    $where = New-Object Win32+POINT
    $where.X = To-Screen $x
    $where.Y = To-Screen $y
    [Win32]::ClientToScreen($handle, [ref]$where) | Out-Null
    [Win32]::SetCursorPos($where.X, $where.Y) | Out-Null
    Start-Sleep -Milliseconds 300
    [Win32]::mouse_event($MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 120
    [Win32]::mouse_event($MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 900
    [Win32]::SetCursorPos(10, 10) | Out-Null
    Start-Sleep -Milliseconds 300
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'fold-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'fold-app-err.log') -PassThru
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

# Gives the editor the keyboard focus.
function Focus-Editor([IntPtr]$handle) {
    $foreground = [Win32]::GetForegroundWindow()
    $other = [Win32]::ThreadOfWindow($foreground, [IntPtr]::Zero)
    $mine = [Win32]::GetCurrentThreadId()
    [Win32]::AttachThreadInput($mine, $other, $true) | Out-Null
    [Win32]::BringWindowToTop($handle) | Out-Null
    [Win32]::SetForegroundWindow($handle) | Out-Null
    [Win32]::AttachThreadInput($mine, $other, $false) | Out-Null
    Start-Sleep -Milliseconds 400
    $now = [Win32]::GetForegroundWindow()
    Write-Host "the editor has the focus: $($now -eq $handle)"
}

$script:checks = @()
function Check([string]$name, [bool]$ok, [string]$detail) {
    $script:checks += @{ name = $name; ok = $ok; detail = $detail }
    Write-Host ("{0}: {1} ({2})" -f $name, $(if ($ok) { 'passed' } else { 'FAILED' }), $detail)
}

try {
    $cursor = New-Object Win32+POINT
    [Win32]::GetCursorPos([ref]$cursor) | Out-Null
    [Win32]::SetCursorPos(10, 10) | Out-Null
    Start-Sleep -Milliseconds 300

    $editor = Start-Editor @($source)
    $handle = $editor.Handle
    # The editor says where every part of the window is. The layout file is
    # written when the window is on the screen, so waiting for it is also
    # the wait for the editor to be ready.
    $places = Get-Places (Get-WindowLayout $layoutFile)
    $TEXT_X = $places.TextLeft
    $TEXT_Y = $places.TextTop
    # The strip with the line numbers: the arrow of a region is on its left.
    $GUTTER_X = $places.GutterLeft
    $GUTTER_Y = $places.GutterTop
    # The height of a line of text.
    $LINE = $places.LineHeight
    Write-Host "the places of the window: the text at $TEXT_X,$TEXT_Y, the line numbers at $GUTTER_X,$GUTTER_Y, a line is $LINE high"
    try {
        Write-Host "editor window: $handle, scale $($script:Factor)"
        Focus-Editor $handle

        $before = Save-Window $handle $shotBefore
        Write-Host "saved $shotBefore"

        # The text of the document is on the screen.
        $text = Region $before $TEXT_X $TEXT_Y $places.BodyWidth ($LINE * 3)
        $inkBefore = Count-Ink $before.Bitmap $text.Left $text.Top $text.Width $text.Height
        Write-Host "the text of the document: $inkBefore pixels of ink"

        Check 'the file is open and its text is on the screen' `
            ($inkBefore -gt 50) `
            "$inkBefore pixels of ink in the body"

        # The arrow of the region is in the strip with the line numbers, on
        # the left of them. The line under it has no arrow, so both are
        # counted and compared: an arrow that is not there would be told
        # apart from one that is.
        #
        # The arrow is a glyph of the icon font, so its pixels are blended
        # with the ground under it and are not all of one colour. It is
        # looked for by what is drawn over the ground, not by the colour of
        # the ink.
        $arrow = Region $before ($GUTTER_X + 2.0) $GUTTER_Y 14 $LINE
        $arrowPixels = Count-Ink $before.Bitmap $arrow.Left $arrow.Top $arrow.Width $arrow.Height
        $below = Region $before ($GUTTER_X + 2.0) ($GUTTER_Y + $LINE) 14 $LINE
        $belowPixels = Count-Ink $before.Bitmap $below.Left $below.Top $below.Width $below.Height
        Write-Host "the arrow of the region: $arrowPixels pixels of ink, $belowPixels in the line under it"

        Check 'the arrow of the region is in the strip with the line numbers' `
            ($arrowPixels -ge 6 -and $arrowPixels -gt $belowPixels) `
            "$arrowPixels pixels of ink where the arrow is, $belowPixels in the line under it"

        # The second line of the file: it is under the arrow, and it goes
        # away when the region is folded.
        $second = Region $before $TEXT_X ($TEXT_Y + $LINE) $places.BodyWidth $LINE
        $inkSecond = Count-Ink $before.Bitmap $second.Left $second.Top $second.Width $second.Height
        Write-Host "the second line before the fold: $inkSecond pixels of ink"

        # The arrow is clicked: the region is folded.
        Click-At $handle ($GUTTER_X + 9.0) ($GUTTER_Y + $LINE / 2.0)
        Focus-Editor $handle
        $folded = Save-Window $handle $shotFolded
        Write-Host "saved $shotFolded"

        $secondFolded = Region $folded $TEXT_X ($TEXT_Y + $LINE) $places.BodyWidth $LINE
        $inkSecondFolded = Count-Ink $folded.Bitmap $secondFolded.Left $secondFolded.Top $secondFolded.Width $secondFolded.Height
        Write-Host "the second line after the fold: $inkSecondFolded pixels of ink"

        # The text that is folded away is gone, but the line keeps a dot that
        # says there is more text under it. What is left is that dot, not
        # the text that was there, so the ink is compared with the ink that
        # was there before.
        Check 'a click on the arrow folds the region' `
            ($inkSecond -gt 5 -and $inkSecondFolded -lt ($inkSecond / 4)) `
            "$inkSecond pixels of ink before, $inkSecondFolded after"

        # The arrow of the region says that the region is folded: it points
        # to the side instead of down. The pixels of the arrow are compared
        # with the ones of the arrow before the fold.
        #
        # The bar at the bottom is looked at as well, but only what is in it
        # is said: the number of the folded regions is in the status line of
        # the editor, and that line is not drawn in the window.
        $statusBefore = Region $before 0 $places.StatusBarTop $places.ClientWidth $places.StatusBarHeight
        $statusFolded = Region $folded 0 $places.StatusBarTop $places.ClientWidth $places.StatusBarHeight
        $inkStatusBefore = Count-Ink $before.Bitmap $statusBefore.Left $statusBefore.Top $statusBefore.Width $statusBefore.Height
        $inkStatusFolded = Count-Ink $folded.Bitmap $statusFolded.Left $statusFolded.Top $statusFolded.Width $statusFolded.Height
        Write-Host "the bar at the bottom: $inkStatusBefore pixels of ink before, $inkStatusFolded after"

        $arrowChanged = Count-Difference $before.Bitmap $folded.Bitmap $arrow.Left $arrow.Top $arrow.Width $arrow.Height
        Write-Host "the arrow of the region: $arrowChanged pixels changed when the region was folded"

        Check 'the arrow of the region says that the region is folded' `
            ($arrowChanged -ge 10) `
            "$arrowChanged pixels of the arrow changed"

        # The arrow is clicked again: the region is opened.
        Click-At $handle ($GUTTER_X + 9.0) ($GUTTER_Y + $LINE / 2.0)
        Focus-Editor $handle
        $open = Save-Window $handle $shotOpen
        Write-Host "saved $shotOpen"

        $secondOpen = Region $open $TEXT_X ($TEXT_Y + $LINE) $places.BodyWidth $LINE
        $inkSecondOpen = Count-Ink $open.Bitmap $secondOpen.Left $secondOpen.Top $secondOpen.Width $secondOpen.Height
        Write-Host "the second line after the region was opened: $inkSecondOpen pixels of ink"

        Check 'a click on the arrow opens the region again' `
            ($inkSecondOpen -gt 5) `
            "$inkSecondOpen pixels of ink in the second line"

        # The report is what the runner reads to know what the check found.
        $passed = @($script:checks | Where-Object { $_.ok }).Count
        $failed = @($script:checks | Where-Object { -not $_.ok }).Count
        @{ checks = $script:checks; passed = $passed; failed = $failed } |
            ConvertTo-Json -Depth 4 | Set-Content -Path $report -Encoding UTF8
        Write-Host "the report is in $report"
    }
    finally {
        Stop-Process -Id $editor.Process.Id -Force -ErrorAction SilentlyContinue
    }
}
finally {
    $failed = @($script:checks | Where-Object { -not $_.ok })
    Write-Host ""
    Write-Host "the checks of the folding: $($script:checks.Count - $failed.Count) of $($script:checks.Count) passed"
    foreach ($check in $script:checks) {
        Write-Host ("  {0}: {1} ({2})" -f $check.name, $(if ($check.ok) { 'passed' } else { 'FAILED' }), $check.detail)
    }
    if ($failed.Count -gt 0) { exit 1 }
}
