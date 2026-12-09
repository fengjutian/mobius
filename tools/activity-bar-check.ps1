# The window-level check of the activity bar, the line numbers and the status
# bar: the bar with the activities is on the left of the window, clicking an
# activity picks the section of the side bar, picking the same one again hides
# the side bar, the line numbers are on the left of the text, and the status
# bar is at the bottom of the window.
#
# The project is a folder of its own, outside the workspace, so the check does
# not touch the code of the editor.
#
# What the check proves, in the window and not in a unit test:
#
# 1. The bar with the activities is drawn on the left of the window.
# 2. The activity that is on screen is marked with a bar of colour.
# 3. Clicking another activity picks it: the mark moves to it.
# 4. Clicking the same activity again hides the side bar.
# 5. Ctrl+B shows the side bar again.
# 6. The line numbers are drawn on the left of the text.
# 7. The status bar is at the bottom of the window, and it says something.
#
# The keys are injected into the system, the way a keyboard would, because the
# window reads the state of the modifiers from the keyboard itself.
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

# The theme the check is drawn with. The colours the check looks for are the
# colours of this theme, and the screen shows them as they are.
[System.IO.File]::WriteAllText(
    (Join-Path $appData 'CodeWeaver\settings.json'),
    '{ "workbench.colorTheme": "CodeWeaver Dark" }',
    [Text.UTF8Encoding]::new($false))

$project = Join-Path $run 'activity-project'
$source = Join-Path $project 'notes.txt'
$shotStart = Join-Path $logs 'activity-bar-start.png'
$shotPicked = Join-Path $logs 'activity-bar-picked.png'
$shotHidden = Join-Path $logs 'activity-bar-hidden.png'
$shotShown = Join-Path $logs 'activity-bar-shown.png'
$report = Join-Path $logs 'activity-bar-check.json'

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

# The keys the check presses.
$VK_SHIFT = 0x10
$VK_CONTROL = 0x11
$VK_B = 0x42

# The flags of the mouse of Windows.
$MOUSEEVENTF_LEFTDOWN = 0x0002
$MOUSEEVENTF_LEFTUP = 0x0004


# The colours the check looks for.
#
# The screen shows the colours of the theme as they are: what the theme says
# is what is on the screen, and the numbers below are the numbers of that
# colour. The theme is the one the check writes into the settings of the
# editor, so the colours do not depend on the theme of the person who runs
# the check.
$BAR_RGB = @(4, 4, 5)                # the ground of the bar with the activities, activityBar.background
$SIDEBAR_RGB = @(5, 5, 6)            # the ground of the side bar, sideBar.background
$EDITOR_RGB = @(3, 3, 4)             # the ground of the text, editor.background
$MARK_RGB = @(77, 148, 245)          # the bar that marks the activity that is on screen, activityBar.activeBorder
$STATUS_TEXT_RGB = @(158, 168, 189)  # the text on the right of the status bar, statusBarItem.foreground

# The places of the parts of the window are in the file the editor writes
# them into, and not in this script: the bar with the activities, the side
# bar, the line numbers and the bar at the bottom all move when the window
# does, and a number that is written down twice goes wrong.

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

# The file that is opened. The check needs a document with a few lines in it.
if (Test-Path $project) { Remove-Item -Recurse -Force $project }
New-Item -ItemType Directory -Force -Path $project | Out-Null
[System.IO.File]::WriteAllText(
    $source,
    "the notes of the check`nthe second line of the notes`nthe third line of the notes`n",
    (New-Object System.Text.UTF8Encoding($false)))
Write-Output "the file that is opened: $source"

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

# Presses a key with modifiers.
function Send-Chord([int[]]$modifiers, [int]$virtualKey) {
    $sequence = @()
    foreach ($modifier in $modifiers) {
        $sequence += ,@($modifier, $false)
    }
    $sequence += ,@($virtualKey, $false)
    $sequence += ,@($virtualKey, $true)
    for ($i = $modifiers.Length - 1; $i -ge 0; $i--) {
        $sequence += ,@($modifiers[$i], $true)
    }
    foreach ($step in $sequence) {
        $flags = if ($step[1]) { 2 } else { 0 }
        [Win32]::keybd_event([byte]$step[0], 0, [uint32]$flags, [UIntPtr]::Zero)
        Start-Sleep -Milliseconds 60
    }
}

# Clicks on a place of the window.
#
# The place is in the pixels of the window, the way the editor counts them.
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
    Start-Sleep -Milliseconds 800
    [Win32]::SetCursorPos(10, 10) | Out-Null
    Start-Sleep -Milliseconds 300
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

# Counts the pixels that are brighter than the ground of the editor.
function Count-Bright-In($shot, [int]$left, [int]$top, [int]$width, [int]$height, [int]$level) {
    $count = 0
    for ($y = $shot.Top + $top; $y -lt $shot.Top + $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $shot.Bitmap.Height) { continue }
        for ($x = $shot.Left + $left; $x -lt $shot.Left + $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $shot.Bitmap.Width) { continue }
            $pixel = $shot.Bitmap.GetPixel($x, $y)
            if ($pixel.R -ge $level -and $pixel.G -ge $level -and $pixel.B -ge $level) { $count++ }
        }
    }
    return $count
}

# Where the parts of the window are, in the pixels of the window.
#
# The places come from the file the editor wrote them into: the bar with the
# activities, the side bar, the line numbers and the bar at the bottom all
# move when the window does.
function Get-WindowPlaces($layout, $shot) {
    # The places of the first column: the line numbers are in it.
    if (-not $layout.columns -or @($layout.columns).Count -eq 0) {
        throw 'the layout on the disk does not say where the columns are; the editor is older than the checks'
    }
    $first = @($layout.columns)[0]
    $gutterLeft = Get-Number $first.gutter 'x'
    return @{
        LogicalHeight = $shot.Height / $script:Scale
        # The bar with the activities is on the left, under the menu.
        ActivityRight = Get-Number $layout 'activityBarWidth'
        ActivityTop = Get-Number $layout.activityBar 'y'
        ActivityItemHeight = Get-Number $layout 'activityItemHeight'
        # The side bar is next to it.
        SideBarLeft = Get-Number $layout.sidebar 'x'
        SideBarWidth = Get-Number $layout 'sidebarWidth'
        # The line numbers are on the left of the text, below the row that
        # says where the file is.
        GutterLeft = $gutterLeft
        GutterRight = $gutterLeft + (Get-Number $layout 'gutterWidth')
        GutterTop = Get-Number $first.gutter 'y'
        # The status bar is at the bottom of the window.
        StatusTop = Get-Number $layout 'statusBarTop'
        StatusHeight = Get-Number $layout 'statusBarHeight'
        # The width of the client area: the text of the bar at the bottom is
        # measured over the whole of it.
        ClientWidth = Get-Number $layout 'clientWidth'
    }
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'activity-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'activity-app-err.log') -PassThru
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

    $window = New-Object Win32+RECT
    [Win32]::GetWindowRect($handle, [ref]$window) | Out-Null
    $where = New-Object Win32+POINT
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        [Win32]::SetCursorPos(10, 10) | Out-Null
        Start-Sleep -Milliseconds 300
        [Win32]::GetCursorPos([ref]$where) | Out-Null
        if ($where.X -ge $window.Left -and $where.X -lt $window.Right -and
            $where.Y -ge $window.Top -and $where.Y -lt $window.Bottom) {
            Write-Host "the cursor is still over the editor window ($($where.X),$($where.Y)), moving it again"
            continue
        }
        break
    }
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
    try {
        Write-Host "editor window: $handle, scale $($script:Factor)"
        Focus-Editor $handle
        Start-Sleep -Seconds 2

        $startShot = Save-Window $handle $shotStart
        Write-Host "saved $shotStart"
        $layout = Get-LayoutOf $layoutFile ($startShot.Height / $script:Scale)
        $places = Get-WindowPlaces $layout $startShot
        Write-Host "the bar with the activities starts at $($places.ActivityTop), the line numbers at $($places.GutterTop)"

        # 1. The bar with the activities is on the left of the window.
        $barPixels = Count-In $startShot 0 0 (To-Screen $places.ActivityRight) (To-Screen ($places.LogicalHeight - $places.StatusHeight)) $BAR_RGB 6
        $barArea = (To-Screen $places.ActivityRight) * (To-Screen ($places.LogicalHeight - $places.StatusHeight))
        $barShare = $barPixels / $barArea
        Write-Host "pixels of the ground of the bar with the activities: $barPixels of $barArea"
        Check 'the bar with the activities is on the left' ($barShare -gt 0.60) ("{0:N2} of the strip is the ground of the bar" -f $barShare)

        # 2. The activity that is on screen is marked with a bar of colour.
        $markFirst = Count-In $startShot 0 (To-Screen $places.ActivityTop) (To-Screen 4.0) (To-Screen $places.ActivityItemHeight) $MARK_RGB 10
        $markSecond = Count-In $startShot 0 (To-Screen ($places.ActivityTop + $places.ActivityItemHeight)) (To-Screen 4.0) (To-Screen $places.ActivityItemHeight) $MARK_RGB 10
        Write-Host "pixels of the mark: $markFirst on the first activity, $markSecond on the second"
        Check 'the activity that is on screen is marked' (($markFirst -gt 20) -and ($markSecond -lt 5)) "$markFirst pixels of the mark on the first activity"

        # 6. The line numbers are on the left of the text.
        $numbers = Count-Bright-In $startShot (To-Screen $places.GutterLeft) (To-Screen $places.GutterTop) (To-Screen ($places.GutterRight - $places.GutterLeft)) (To-Screen 80.0) 60
        Write-Host "pixels of the line numbers: $numbers"
        Check 'the line numbers are drawn' ($numbers -gt 10) "$numbers pixels of the numbers of the lines"

        # 7. The status bar is at the bottom of the window, and it says something.
        #
        # The text of the bar is on its right: the line, the column, the
        # language, the encoding and the size. The left of the bar says
        # something only when there is something to say, so the whole width
        # of the bar is measured and the text that is always there is looked
        # for. The text is drawn with edges that are blended with the ground
        # under it, so only the pixels that are whole count.
        $statusText = Count-In $startShot 0 (To-Screen $places.StatusTop) (To-Screen $places.ClientWidth) (To-Screen $places.StatusHeight) $STATUS_TEXT_RGB 14
        Write-Host "pixels of the text of the status bar: $statusText"
        Check 'the status bar is at the bottom' ($statusText -gt 30) "$statusText pixels of the text of the status bar"

        # 3. Clicking the second activity picks it: the mark moves to it.
        #
        # The second activity stands under the first one, and the bar of
        # activities starts under the menu: the click has to be in the middle
        # of the second one, and not in the first one that is already picked.
        $secondActivityY = $places.ActivityTop + $places.ActivityItemHeight + ($places.ActivityItemHeight / 2.0)
        Focus-Editor $handle
        Click-At $handle ($places.ActivityRight / 2.0) $secondActivityY
        $pickedShot = Save-Window $handle $shotPicked
        Write-Host "saved $shotPicked"
        $markFirstAfter = Count-In $pickedShot 0 (To-Screen $places.ActivityTop) (To-Screen 4.0) (To-Screen $places.ActivityItemHeight) $MARK_RGB 10
        $markSecondAfter = Count-In $pickedShot 0 (To-Screen ($places.ActivityTop + $places.ActivityItemHeight)) (To-Screen 4.0) (To-Screen $places.ActivityItemHeight) $MARK_RGB 10
        Write-Host "pixels of the mark after the click: $markFirstAfter on the first activity, $markSecondAfter on the second"
        Check 'clicking another activity picks it' (($markSecondAfter -gt 20) -and ($markFirstAfter -lt 5)) "$markSecondAfter pixels of the mark on the second activity"

        # 4. Clicking the same activity again hides the side bar.
        # The ground of the side bar is told apart from the ground of the
        # editor next to it: the two are two apart, so the tolerance is one.
        # A tolerance of six would count the ground of the editor as the
        # ground of the side bar, and the side bar would never be gone.
        #
        # The ground of the side bar alone does not say that the side bar is
        # gone. The edge of the bar of the activities and the blended edges
        # of the text of the editor are of the same colour, and they are
        # there when the side bar is gone. What says that the side bar is
        # gone is that the text of the editor stands where the side bar was.
        $sideBarBefore = Count-In $pickedShot (To-Screen $places.SideBarLeft) (To-Screen 100.0) (To-Screen $places.SideBarWidth) (To-Screen 100.0) $SIDEBAR_RGB 1
        $editorBefore = Count-In $pickedShot (To-Screen $places.SideBarLeft) (To-Screen 100.0) (To-Screen $places.SideBarWidth) (To-Screen 100.0) $EDITOR_RGB 1
        Focus-Editor $handle
        Click-At $handle ($places.ActivityRight / 2.0) $secondActivityY
        $hiddenShot = Save-Window $handle $shotHidden
        Write-Host "saved $shotHidden"
        $sideBarAfter = Count-In $hiddenShot (To-Screen $places.SideBarLeft) (To-Screen 100.0) (To-Screen $places.SideBarWidth) (To-Screen 100.0) $SIDEBAR_RGB 1
        $editorAfter = Count-In $hiddenShot (To-Screen $places.SideBarLeft) (To-Screen 100.0) (To-Screen $places.SideBarWidth) (To-Screen 100.0) $EDITOR_RGB 1
        Write-Host "pixels of the ground of the side bar: $sideBarBefore before, $sideBarAfter after"
        Write-Host "pixels of the ground of the editor in that place: $editorBefore before, $editorAfter after"
        Check 'picking the same activity again hides the side bar' `
            (($sideBarBefore -gt 1000) -and ($sideBarAfter -lt 5000) -and
             ($editorBefore -lt 1000) -and ($editorAfter -gt 1000)) `
            "the ground of the side bar went from $sideBarBefore pixels to $sideBarAfter pixels, the ground of the editor from $editorBefore to $editorAfter"

        # 5. Ctrl+B shows the side bar again.
        Focus-Editor $handle
        Send-Chord @($VK_CONTROL) $VK_B
        Start-Sleep -Seconds 2
        $shownShot = Save-Window $handle $shotShown
        Write-Host "saved $shotShown"
        $sideBarShown = Count-In $shownShot (To-Screen $places.SideBarLeft) (To-Screen 100.0) (To-Screen $places.SideBarWidth) (To-Screen 100.0) $SIDEBAR_RGB 1
        $editorShown = Count-In $shownShot (To-Screen $places.SideBarLeft) (To-Screen 100.0) (To-Screen $places.SideBarWidth) (To-Screen 100.0) $EDITOR_RGB 1
        Write-Host "pixels of the ground of the side bar after Ctrl+B: $sideBarShown"
        Check 'Ctrl+B shows the side bar again' `
            (($sideBarShown -gt 5000) -and ($editorShown -lt 1000)) `
            "$sideBarShown pixels of the ground of the side bar, $editorShown pixels of the ground of the editor"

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
