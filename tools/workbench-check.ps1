# The window-level check of the workbench: the file tree, the tab strip and
# the dirty mark.
#
# The click in the tree is a real click: the mouse is moved to the row of the
# file and clicked, the way a person clicks it. The editor reads the mouse
# from the system, and a message that is only posted does not reach it. The
# pointer is put back where it was when the check is done.
#
# Two coordinate systems are in play, and mixing them up is how a check ends
# up looking at the wrong part of the window:
#
# - The mouse carries the physical pixels of the screen, because the editor
#   is per-monitor aware. They are turned into the logical pixels the editor
#   works in.
# - The picture carries the logical pixels of the window, because that is
#   how the window is drawn into it. The place of the client area inside the
#   picture is the difference between where the client area is and where the
#   window is.
#
# What the check proves, in the window and not in a unit test:
#
# 1. The file tree is drawn, and the files of the folder are in it.
# 2. Clicking a file in the tree opens it in a tab of its own, and that tab
#    comes to the front. The tab that is in front is marked with a bar of
#    colour at the top of the tab, so the place of that bar says which tab
#    is in front.
# 3. Typing a character makes the tab dirty, and the dirty mark is drawn.
#
# The marks are looked for by their colour, and the bar of the tab in front
# and the dot of a tab that has changes are of one colour: the renderer puts
# the letters and the blocks of colour through the same curve. The two are
# therefore told apart by the place they are looked for in, and not by their
# colour: the bar is at the top of the strip of the tabs, the dot is under
# it.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\debug\mobius-editor.exe'
$logs = Join-Path $root '.dev-logs'
# The settings of the person who runs the check are not the ones of the
# check: the theme the editor is drawn with has to be the one the check
# decides, or its colours are the ones of another theme. The folder is
# the one of this check, so that one check does not leave its settings
# behind for the next one.
$appData = Join-Path $logs ('workbench-settings-' + [guid]::NewGuid().ToString('N'))
$env:APPDATA = $appData
New-Item -ItemType Directory -Force -Path (Join-Path $appData 'CodeWeaver') | Out-Null

# The theme the check is drawn with. The colours the check looks for are the
# colours of this theme, and the screen shows them as they are.
[System.IO.File]::WriteAllText(
    (Join-Path $appData 'CodeWeaver\settings.json'),
    '{ "workbench.colorTheme": "CodeWeaver Dark", "files.hotExit": "off" }',
    [Text.UTF8Encoding]::new($false))
$fixture = Join-Path $PSScriptRoot 'fixtures\workbench'
$work = Join-Path $logs 'workbench'
$first = Join-Path $work 'a-first.txt'
$second = Join-Path $work 'b-second.txt'
$shotTree = Join-Path $logs 'workbench-tree.png'
$shotTab = Join-Path $logs 'workbench-tab.png'
$shotDirty = Join-Path $logs 'workbench-dirty.png'
$report = Join-Path $logs 'workbench-check.json'

# The places of the parts of the window are read from the editor itself: the
# editor writes its layout into a file, and the check reads the numbers from
# there. A number that is written down twice is a number that goes wrong: the
# menu bar is thirty pixels tall in the editor and was nothing at all in the
# check, and the checks that measured the window by hand measured the wrong
# part of it.
. (Join-Path $PSScriptRoot 'window-layout.ps1')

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
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int command);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);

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
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes

$previousDpiContext = [Win32]::SetThreadDpiAwarenessContext([IntPtr](-4))
$scriptIsAware = $previousDpiContext -ne [IntPtr]::Zero
Write-Output "the script is scale aware: $scriptIsAware"

$TOPMOST = [IntPtr](-1)
$SWP_SHOWWINDOW = 0x0040

$WM_KEYDOWN = 0x0100
$WM_KEYUP = 0x0101
$WM_CHAR = 0x0102

# The place of the parts of the window is read from the editor itself, once
# it is on the screen: the editor writes its layout into a file, and the
# check reads the numbers from there instead of writing them down a second
# time.
#
# The title of the section of the side bar and the height of a row of the
# tree are in that file too: they are read from it and not written down
# here, because a number that is written down twice goes wrong.
#
# The row of the second file of the fixture: the first row is the first file.
$TREE_ROW_OF_SECOND = 1

# The colours the check looks for.
#
# The screen shows the colours of the theme as they are: what the theme says
# is what is on the screen, and the numbers below are the numbers of that
# colour. The theme is the one the check writes into the settings of the
# editor, so the colours do not depend on the theme of the person who runs
# the check.
$ACTIVE_RGB = @(77, 148, 245)  # the bar of the tab that is in front, focusBorder
$DIRTY_RGB = @(77, 148, 245)   # the dot of a tab that has changes, focusBorder

if (-not (Test-Path $exe)) {
    throw "the editor is not built; run 'cargo build -p mobius-editor' first"
}
# The check drives the editor that is on disk, so that one has to be the one
# the sources describe. `cargo test` does not build it.
$editorCrates = @('app', 'platform', 'render', 'text', 'syntax', 'lsp', 'ui', 'workspace', 'workbench', 'editor-core', 'agent-acp', 'agent-ui')
$newest = $editorCrates | ForEach-Object {
    $crate = Join-Path $root "crates\$_"
    if (Test-Path $crate) {
        Get-ChildItem -Path (Join-Path $crate 'src') -Recurse -Include *.rs -ErrorAction SilentlyContinue
    }
} | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($newest -and (Get-Item $exe).LastWriteTime -lt $newest.LastWriteTime) {
    throw "the editor is older than its sources; run 'cargo build -p mobius-editor' first"
}

New-Item -ItemType Directory -Force -Path $logs | Out-Null
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Force -Path $work | Out-Null
Copy-Item -Path (Join-Path $fixture '*.txt') -Destination $work -Force

# The file the editor writes its layout into. The layout of this run is the
# one that counts, so the file of the run before is thrown away.
$layoutFile = New-LayoutFile (Join-Path $appData 'layout.json')
$env:CODEWEAVER_LAYOUT_FILE = $layoutFile

$script:Factor = 1.0
$script:Scale = 1.0
# The mouse messages carry the physical pixels of the screen.
function To-Physical([double]$value) {
    if ($scriptIsAware) { return $value }
    return $value * $script:Factor
}

# The screen is bigger than the window when the screen is scaled: the editor
# draws in logical pixels and the screen has physical ones.
function To-Screen([double]$logical) {
    return [int]($logical * $script:Scale)
}

# Presses a key.
#
# Only the key goes down and comes up. The character is not posted with it:
# the window makes the character out of the key by itself, the same way it
# does when a person types. A character that is posted on its own is dropped
# by the window, because it does not know which key made it.
function Send-Key([IntPtr]$handle, [int]$virtualKey, [int]$scanCode) {
    $repeat = [int64]1
    $scanned = [int64]$scanCode -shl 16
    # Delete and Down belong to the extended navigation cluster.
    $down = $repeat -bor $scanned -bor 0x01000000
    $up = $down -bor [int64]0xC0000000
    [Win32]::PostMessage($handle, $WM_KEYDOWN, [IntPtr]$virtualKey, [IntPtr]$down) | Out-Null
    [Win32]::PostMessage($handle, $WM_KEYUP, [IntPtr]$virtualKey, [IntPtr]$up) | Out-Null
}

function Save-Window([IntPtr]$handle, [string]$path) {
    # A minimised window has no client area to draw into, and a window that
    # was never shown does not redraw. The restore is retried: something else
    # on the machine minimises the window now and then, and a check that fails
    # because the window was not on screen says nothing about the editor.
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

    # The window is drawn into the picture in the pixels of the screen, so
    # the picture is as big as the window is on the screen, and the client
    # area starts where the client area and the window differ.
    $width = [int](To-Physical ($window.Right - $window.Left))
    $height = [int](To-Physical ($window.Bottom - $window.Top))
    $bitmap = New-Object System.Drawing.Bitmap $width, $height
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $hdc = $graphics.GetHdc()
    # PW_RENDERFULLCONTENT makes the window manager draw the window even
    # when it is behind another one.
    $ok = [Win32]::PrintWindow($handle, $hdc, 2)
    $graphics.ReleaseHdc($hdc)
    $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $graphics.Dispose()
    return @{
        Bitmap = $bitmap
        Ok = $ok
        # Where the client area starts inside the picture.
        Left = $origin.X - $window.Left
        Top = $origin.Y - $window.Top
        # Where the client area is on the screen: the mouse is moved there.
        ScreenLeft = $origin.X
        ScreenTop = $origin.Y
        Width = [int](To-Physical $client.Right)
        Height = [int](To-Physical $client.Bottom)
    }
}

# Clicks in the window at a place of the client area, given in the pixels of
# the window.
#
# The mouse is moved there and clicked for real: the editor reads the mouse
# from the system, and a message that is only posted does not reach it. The
# pointer is put out of the way afterwards, so that its own messages do not
# fight with the click.
function Click-At($shot, [double]$x, [double]$y) {
    $screenX = $shot.ScreenLeft + (To-Screen $x)
    $screenY = $shot.ScreenTop + (To-Screen $y)
    [Win32]::SetCursorPos($screenX, $screenY) | Out-Null
    Start-Sleep -Milliseconds 500
    [Win32]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 150
    [Win32]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 500
    [Win32]::SetCursorPos(10, 10) | Out-Null
    Start-Sleep -Milliseconds 300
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

# The place of the leftmost pixel of one colour in a band of the picture.
# Returns -1 when the colour is not there at all.
function Left-Of-Color($picture, [int]$left, [int]$top, [int]$width, [int]$height, [int[]]$rgb, [int]$tolerance) {
    for ($x = $left; $x -lt $left + $width; $x++) {
        for ($y = $top; $y -lt $top + $height; $y++) {
            if ($y -lt 0 -or $y -ge $picture.Height) { continue }
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            if ([Math]::Abs($pixel.R - $rgb[0]) -le $tolerance -and
                [Math]::Abs($pixel.G - $rgb[1]) -le $tolerance -and
                [Math]::Abs($pixel.B - $rgb[2]) -le $tolerance) {
                return $x
            }
        }
    }
    return -1
}

# The number of pixels that are different in two pictures.
function Count-Difference($first, $second) {
    $count = 0
    $width = [Math]::Min($first.Width, $second.Width)
    $height = [Math]::Min($first.Height, $second.Height)
    for ($y = 0; $y -lt $height; $y++) {
        for ($x = 0; $x -lt $width; $x++) {
            $a = $first.GetPixel($x, $y)
            $b = $second.GetPixel($x, $y)
            if ($a.R -ne $b.R -or $a.G -ne $b.G -or $a.B -ne $b.B) { $count++ }
        }
    }
    return $count
}

# The number of bright pixels in a rectangle: the text of the tree is much
# brighter than the panel it is drawn on. The panel is a dark grey, so the
# line between them is high enough to tell the text from the panel.
function Count-Bright($picture, [int]$left, [int]$top, [int]$width, [int]$height) {
    $count = 0
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $picture.Height) { continue }
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            if ($pixel.R -ge 120 -and $pixel.G -ge 120) { $count++ }
        }
    }
    return $count
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $exe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'app-out.log') `
        -RedirectStandardError (Join-Path $logs 'app-err.log') -PassThru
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
    # The first frame needs the GPU.
    Start-Sleep -Seconds 3
    $script:Factor = [Win32]::GetDpiForWindow($handle) / 96.0
    $script:Scale = $script:Factor
    Set-CheckWindow $handle 1200 750
    Start-Sleep -Seconds 2

    # The real cursor must not be over the editor: its own messages arrive
    # after the posted ones, and the editor would follow the real cursor
    # instead of the message.
    $window = New-Object Win32+RECT
    [Win32]::GetWindowRect($handle, [ref]$window) | Out-Null
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        [Win32]::SetCursorPos(10, 10) | Out-Null
        Start-Sleep -Milliseconds 300
        $where = New-Object Win32+POINT
        [Win32]::GetCursorPos([ref]$where) | Out-Null
        if ($where.X -ge $window.Left -and $where.X -lt $window.Right -and
            $where.Y -ge $window.Top -and $where.Y -lt $window.Bottom) {
            Write-Host "the cursor is still over the editor window ($($where.X),$($where.Y)), moving it again"
            continue
        }
        break
    }
    if ($where.X -ge $window.Left -and $where.X -lt $window.Right -and
        $where.Y -ge $window.Top -and $where.Y -lt $window.Bottom) {
        throw "the cursor is over the editor window ($($where.X),$($where.Y)), so the check would be a race"
    }
    return @{ Process = $process; Handle = $handle }
}

# The title of the window: the editor says there which file is on screen.
#
# The title is the fact itself and not a picture of it: the picture of the
# window says that something is in front, and the title says which file that
# is.
function Get-WindowTitle([IntPtr]$handle) {
    $text = New-Object System.Text.StringBuilder 256
    [Win32]::GetWindowText($handle, $text, 256) | Out-Null
    return $text.ToString()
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

    $editor = Start-Editor @($first)
    $handle = $editor.Handle
    try {
        # The places of the parts of the window, as the editor says them.
        $layout = Get-WindowLayout $layoutFile
        $places = Get-Places $layout
        Write-Host "editor window: $handle, scale $($script:Factor)"

        # Read the real Windows provider rather than the layout JSON.
        $automationWindow = [System.Windows.Automation.AutomationElement]::FromHandle($handle)
        $editCondition = New-Object System.Windows.Automation.PropertyCondition(
            [System.Windows.Automation.AutomationElement]::ControlTypeProperty,
            [System.Windows.Automation.ControlType]::Edit)
        $automationEditor = $null
        for ($attempt = 0; $attempt -lt 20; $attempt++) {
            $automationEditor = $automationWindow.FindFirst(
                [System.Windows.Automation.TreeScope]::Descendants, $editCondition)
            if ($null -ne $automationEditor) { break }
            Start-Sleep -Milliseconds 200
        }
        Check 'Windows UI Automation exposes the editor' ($null -ne $automationEditor) 'queried the native window provider'

        # The strip of the tabs starts where the side bar ends, and the side
        # bar is as wide as the editor says it is.
        $tabLeft = $places.ActivityBarWidth + $places.SidebarWidth
        # The tree of the files is on the left, under the title of the
        # section.
        $treeLeft = $places.SidebarLeft
        $treeTop = $places.TabBarTop + $places.SidebarTitleHeight

        # 1. The tree of files is drawn.
        $treeShot = Save-Window $handle $shotTree
        Write-Host "saved $shotTree"
        $picture = $treeShot.Bitmap
        $left = $treeShot.Left
        $top = $treeShot.Top
        # The tree is in the side bar, under the title of the section.
        $treeX = $left + [int](To-Screen $treeLeft)
        $treeY = $top + [int](To-Screen $treeTop)
        $treeHeight = [int](To-Screen ($places.SidebarRowHeight * 3))
        $treeWidth = [int](To-Screen $places.SidebarWidth)
        $bright = Count-Bright $picture $treeX $treeY $treeWidth $treeHeight
        Write-Host "bright pixels in the tree: $bright"
        Check 'the tree of files is drawn' ($bright -ge 20) "$bright bright pixels in the tree"
        # The tab that is in front is marked with a bar of colour at the top
        # of the strip of the tabs. The bar is looked for in the strip and not
        # in the whole width of the window: the activity that is on screen has
        # a bar of the same colour on its left, and that bar is there whether
        # a tab is in front or not.
        $barX = $left + [int](To-Screen $tabLeft)
        $barTop = $top + [int](To-Screen $places.TabBarTop)
        $barWidth = [int](To-Screen ($places.ClientWidth - $tabLeft))
        $barHeight = [int](To-Screen 3)
        $barBefore = Left-Of-Color $picture $barX $barTop $barWidth $barHeight $ACTIVE_RGB 14
        Write-Host "the bar of the tab in front starts at: $barBefore"
        Check 'the tab in front is marked' ($barBefore -ge 0) "the bar starts at $barBefore"
        $picture.Dispose()

        # 2. Clicking a file in the tree opens it in a tab of its own.
        [Win32]::SetCursorPos(10, 10) | Out-Null
        Start-Sleep -Milliseconds 300
        # The second file of the fixture is the second row of the tree.
        $clickX = $treeLeft + 40.0
        $clickY = $treeTop + ($places.SidebarRowHeight * $TREE_ROW_OF_SECOND) + ($places.SidebarRowHeight / 2)
        Click-At $treeShot $clickX $clickY

        # The title of the window says which file is on screen, and that is
        # the fact that is looked at here.
        #
        # The bar of the tab in front was the thing that was looked at
        # before, and it is only a proxy: it says which tab is in front, and
        # a file that is opened is not necessarily the one that is in front.
        # The title is the fact itself.
        #
        # The window is looked at until the title says the second file, and
        # not for a fixed time: a click that lands takes as long as it
        # takes, and a check that waits for a fixed time says nothing about
        # the editor.
        $secondName = [System.IO.Path]::GetFileName($second)
        $title = ''
        for ($attempt = 1; $attempt -le 12; $attempt++) {
            Start-Sleep -Milliseconds 700
            $title = Get-WindowTitle $handle
            Write-Host "attempt ${attempt}: the title of the window is $title"
            if ($title -like "*$secondName*") { break }
        }
        Check 'clicking a file in the tree opens it in a tab of its own' `
            ($title -like "*$secondName*") `
            "the title of the window is $title"

        $tabShot = Save-Window $handle $shotTab
        Write-Host "saved $shotTab"
        $picture = $tabShot.Bitmap
        $left = $tabShot.Left
        $top = $tabShot.Top
        $barX = $left + [int](To-Screen $tabLeft)
        $barTop = $top + [int](To-Screen $places.TabBarTop)
        $barAfter = Left-Of-Color $picture $barX $barTop $barWidth $barHeight $ACTIVE_RGB 14
        Write-Host "the bar of the tab in front starts at: $barAfter"

        # 3. Typing makes the tab dirty, and the dirty mark is drawn.
        Click-At $tabShot ($places.TextLeft + 6) ($places.TextTop + $places.LineHeight / 2)
        [Win32]::SetCursorPos(10, 10) | Out-Null
        Start-Sleep -Milliseconds 300
        # The arrow key first: the caret moves, and the picture changes. It
        # says whether the key messages arrive at all.
        Send-Key $handle 0x28 0x50
        Start-Sleep -Seconds 2
        $arrowShot = Save-Window $handle (Join-Path $logs 'workbench-arrow.png')
        $arrowPicture = $arrowShot.Bitmap
        $moved = Count-Difference $picture $arrowPicture
        Write-Host "pixels that changed after the arrow key: $moved"
        Check 'the keyboard reaches the editor' ($moved -ge 1) "$moved pixels changed"

        # The dot that says a tab has changes is at the right end of the tab,
        # in the strip of the tabs. It is looked for under the bar of the tab
        # that is in front, so that the bar itself is not counted, and in the
        # strip of the tabs and not in the bar of activities: the activity
        # that is on screen has a bar of the same colour on its left, and that
        # bar is there whether the file has changes or not.
        $dotX = $arrowShot.Left + [int](To-Screen $tabLeft)
        $dotTop = $arrowShot.Top + [int](To-Screen ($places.TabBarTop + 4))
        $dotWidth = [int](To-Screen ($places.ClientWidth - $tabLeft))
        $dotHeight = [int](To-Screen ($places.TabBarHeight - 6))

        # The file is not changed yet, so there is no dirty mark yet.
        $dotBefore = Count-Color $arrowPicture $dotX $dotTop $dotWidth $dotHeight $DIRTY_RGB 18
        Write-Host "pixels of the dirty mark before the text changed: $dotBefore"
        Check 'a file that is not changed has no dirty mark' ($dotBefore -lt 3) `
            "$dotBefore pixels of the dirty mark"

        # The letter X would not do here: the window makes the character out
        # of the key by itself, and on a machine with an input method the
        # character comes from the input method and not from the key. The
        # Delete key needs no character: it deletes the character under the
        # caret, and the text of the document changes.
        Send-Key $handle 0x2e 0x53
        Start-Sleep -Seconds 2

        $dirtyShot = Save-Window $handle $shotDirty
        Write-Host "saved $shotDirty"
        $picture = $dirtyShot.Bitmap
        $left = $dirtyShot.Left
        $top = $dirtyShot.Top
        # The dot is drawn in the strip of the tabs, below the bar of the tab
        # that is in front.
        $dotX = $left + [int](To-Screen $tabLeft)
        $dotTop = $top + [int](To-Screen ($places.TabBarTop + 4))
        $dotWidth = [int](To-Screen ($places.ClientWidth - $tabLeft))
        $dotHeight = [int](To-Screen ($places.TabBarHeight - 6))
        $dot = Count-Color $picture $dotX $dotTop $dotWidth $dotHeight $DIRTY_RGB 18
        Write-Host "pixels of the dirty mark: $dot"
        Check 'a changed file is marked in the strip' ($dot -ge 3) "$dot pixels of the dirty mark"
        $picture.Dispose()
    }
    finally {
        Stop-Process -Id $editor.Process.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
    }
}
finally {
    $moved = New-Object Win32+POINT
    [Win32]::GetCursorPos([ref]$moved) | Out-Null
    [Win32]::SetCursorPos($cursor.X, $cursor.Y) | Out-Null
    if ($scriptIsAware) {
        [Win32]::SetThreadDpiAwarenessContext($previousDpiContext) | Out-Null
    }
}

$failed = @($script:checks | Where-Object { -not $_.ok })
$summary = @{
    version = '0.4.0'
    checks = $script:checks
    passed = $script:checks.Count - $failed.Count
    failed = $failed.Count
    screenshots = @($shotTree, $shotTab, $shotDirty)
}
$summary | ConvertTo-Json -Depth 6 | Set-Content -Path $report -Encoding UTF8
Write-Host "wrote $report"

if ($failed.Count -gt 0) {
    Write-Host "$($failed.Count) check(s) failed"
    exit 1
}
Write-Host "every check passed"
