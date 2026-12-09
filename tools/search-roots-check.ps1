# The window-level check of the search in a workspace: a workspace can name
# more than one folder, and the search has to look in all of them.
#
# The project is a folder of its own, outside the workspace, so the check does
# not touch the code of the editor.
#
# What the check proves, in the window and not in a unit test:
#
# 1. Ctrl+Shift+F opens the panel of the search over the workspace.
# 2. The word that is typed goes into the box of the panel.
# 3. The places of the word in **both** folders of the workspace are listed:
#    one row for the place in the first folder, one row for the place in the
#    second one.
#
# The places of the panel are the places the editor draws them at: the box is
# at 16, the list of the places is under the line that says what the search
# found, at 90, and one row is 22 high.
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

$project = Join-Path $run 'search-roots-project'
$workspaceFile = Join-Path $project 'roots.code-workspace'
$shotPanel = Join-Path $logs 'search-roots-panel.png'
$shotFound = Join-Path $logs 'search-roots-found.png'
$report = Join-Path $logs 'search-roots-check.json'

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
$VK_RETURN = 0x0D
$VK_F = 0x46

# The colours the check looks for.
#
# The screen shows the colours of the theme as they are: what the theme says
# is what is on the screen, and the numbers below are the numbers of that
# colour. The theme is the one the check writes into the settings of the
# editor, so the colours do not depend on the theme of the person who runs
# the check.
#
# The tolerance of a colour is small: the panel, the window, the map of the
# file and the box of a text are all within six of each other, and a colour
# that is looked for with a big tolerance is found in all of them.
$SIDEBAR_RGB = @(5, 5, 6)         # the ground of the side bar, sideBar.background
$MIDDLE_RGB = @(115, 125, 145)   # the text in the middle of the status bar, codeweaver.text.faint

# The places of the parts of the window, in the pixels of the window.
#
# The search lives in the side bar, not over the window: the side bar is on
# the left, under the bar of activities, and the title of the section is at
# the top of it.
$SIDEBAR_TITLE = 28
# The height of one row of the side bar.
$ROW_HEIGHT = 22
# The height of the box of the search. It is not in the layout the editor
# writes out: the box belongs to the search, and the search is in the side
# bar. The number is the one of the search itself
# (`crates/platform/src/ui/search.rs`).
$SEARCH_BOX_HEIGHT = 40
# The middle of the status bar, where the editor says what it is doing
# inside.
$STATUS_LEFT = 36
$STATUS_WIDTH = 664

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

# The editor runs from a folder of its own, outside the workspace: the copy
# runs with the rights a program normally has.
New-Item -ItemType Directory -Force -Path $run | Out-Null
$runExe = Join-Path $run 'mobius-editor.exe'
Copy-Item $exe $runExe -Force
Write-Output "the editor runs from $runExe"

New-Item -ItemType Directory -Force -Path $logs | Out-Null

# The files of the check: two folders, a file in each of them with the word in
# it, and the workspace file that names the two folders.
if (Test-Path $project) { Remove-Item -Recurse -Force $project }
New-Item -ItemType Directory -Force -Path (Join-Path $project 'alpha') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $project 'beta') | Out-Null
$utf8 = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText((Join-Path $project 'alpha\one.txt'), "the needle is here`n", $utf8)
[System.IO.File]::WriteAllText((Join-Path $project 'beta\two.txt'), "the needle is there`n", $utf8)
[System.IO.File]::WriteAllText(
    $workspaceFile,
    "{`n  `"folders`": [`n    { `"path`": `"alpha`" },`n    { `"path`": `"beta`" }`n  ]`n}`n",
    $utf8)
Write-Output "the workspace file: $workspaceFile"

$script:Factor = 1.0
$script:Scale = 1.0
function To-Physical([double]$value) {
    if ($scriptIsAware) { return $value }
    return $value * $script:Factor
}

# The scale of the window: the editor draws in the pixels of the screen, and
# its own places are given in the pixels of the window.
function To-Screen([double]$logical) {
    return [int]($logical * $script:Scale)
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

# Presses a key that has no modifier.
function Send-Key([int]$virtualKey) {
    [Win32]::keybd_event([byte]$virtualKey, 0, [uint32]0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
    [Win32]::keybd_event([byte]$virtualKey, 0, [uint32]2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
}

# The key of one character.
#
# The code of a letter is not the key of the letter: the letters are in the
# row of the letters of the keyboard, and the numbers of the code of a
# letter are the keys of the small keyboard. A word that is typed with the
# codes of its letters goes into the small keyboard, and the word never
# reaches the box of the search.
function Get-VirtualKey([char]$character) {
    if ($character -eq ' ') { return 0x20 }
    $code = [int][char]$character
    if ($code -ge 97 -and $code -le 122) { return 0x41 + ($code - 97) }
    if ($code -ge 65 -and $code -le 90) { return 0x41 + ($code - 65) }
    if ($code -ge 48 -and $code -le 57) { return 0x30 + ($code - 48) }
    throw "the check cannot press the key $character"
}

# Types a word, one letter at a time.
function Send-Word([string]$word) {
    foreach ($letter in $word.ToCharArray()) {
        Send-Key (Get-VirtualKey $letter)
    }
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

# The pixels of an area that are not the ground of the area: the ink of the
# text.
function Count-Ink($picture, [int]$left, [int]$top, [int]$width, [int]$height, [int[]]$ground, [int]$tolerance) {
    $count = 0
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $picture.Height) { continue }
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            if ([Math]::Abs($pixel.R - $ground[0]) -gt $tolerance -or
                [Math]::Abs($pixel.G - $ground[1]) -gt $tolerance -or
                [Math]::Abs($pixel.B - $ground[2]) -gt $tolerance) {
                $count++
            }
        }
    }
    return $count
}

# The number of rows of text in an area: how many lines are written in it.
#
# A row is a band of pixels that are not the ground of the area. The rows of
# the side bar are twenty-two high and the text of a row is eighteen, so the
# rows are told apart by the ground between them.
function Count-InkRows($picture, [int]$left, [int]$top, [int]$width, [int]$height, [int[]]$ground, [int]$tolerance) {
    $rows = 0
    $inRow = $false
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $picture.Height) { continue }
        $ink = $false
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            if ([Math]::Abs($pixel.R - $ground[0]) -gt $tolerance -or
                [Math]::Abs($pixel.G - $ground[1]) -gt $tolerance -or
                [Math]::Abs($pixel.B - $ground[2]) -gt $tolerance) {
                $ink = $true
                break
            }
        }
        if ($ink -and -not $inRow) { $rows++; $inRow = $true }
        if (-not $ink) { $inRow = $false }
    }
    return $rows
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'search-roots-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'search-roots-app-err.log') -PassThru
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

    # The real cursor must not be over the editor: its own messages arrive
    # after the posted ones, and the editor would follow the real cursor
    # instead of the message.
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

    # The editor is started with the workspace file: the workspace is open.
    $editor = Start-Editor @($workspaceFile)
    $handle = $editor.Handle
    try {
        Write-Host "editor window: $handle, scale $($script:Factor)"

        # The places of the parts of the window are the ones the editor says
        # they are.
        $layout = Get-WindowLayout $layoutFile
        $places = Get-Places $layout

        # The search lives in the side bar: it is under the bar of
        # activities, and the title of the section is at the top of it.
        $sideLeft = To-Screen ($places.SidebarLeft + 2)
        $sideTop = To-Screen ($places.MenuBarHeight + $SIDEBAR_TITLE)
        $sideWidth = To-Screen ($places.SidebarWidth - 4)
        $sideHeight = To-Screen ($places.ClientHeight - $places.MenuBarHeight - $SIDEBAR_TITLE - $places.StatusBarHeight)
        # The middle of the status bar, where the editor says what it is
        # doing inside: the search says there how many folders it looks in.
        $statusLeft = To-Screen $STATUS_LEFT
        $statusTop = To-Screen $places.StatusBarTop
        $statusWidth = To-Screen $STATUS_WIDTH
        $statusHeight = To-Screen $places.StatusBarHeight

        Focus-Editor $handle
        Start-Sleep -Seconds 2

        # Ctrl+Shift+F opens the search in the side bar.
        Focus-Editor $handle
        Send-Chord @($VK_CONTROL, $VK_SHIFT) $VK_F
        Start-Sleep -Seconds 3

        $panel = Save-Window $handle $shotPanel
        Write-Host "saved $shotPanel"

        $rows = Count-InkRows $panel.Bitmap ($panel.Left + $sideLeft) ($panel.Top + $sideTop) $sideWidth $sideHeight $SIDEBAR_RGB 2
        $said = Count-In $panel $statusLeft $statusTop $statusWidth $statusHeight $MIDDLE_RGB 8
        Write-Host "rows of text in the side bar: $rows"
        Write-Host "pixels of the middle of the status bar: $said"
        Check 'the search opens in the side bar and says where it looks' `
            ($rows -ge 1 -and $said -gt 15) `
            "$rows rows of text in the side bar, $said pixels of the middle of the status bar"

        # The word is typed into the box of the search.
        Focus-Editor $handle
        Send-Word 'needle'
        Start-Sleep -Seconds 2

        $typedShot = Save-Window $handle $shotPanel
        $typed = Count-Difference $panel.Bitmap $typedShot.Bitmap `
            ($panel.Left + $sideLeft) ($panel.Top + $sideTop) $sideWidth (To-Screen $ROW_HEIGHT)
        Write-Host "pixels of the first row of the side bar that changed: $typed"
        Check 'the word goes into the box of the search' ($typed -gt 20) `
            "$typed pixels of the first row of the side bar changed"

        # The enter key starts the search.
        Focus-Editor $handle
        Send-Key $VK_RETURN
        Start-Sleep -Seconds 4

        $found = Save-Window $handle $shotFound
        Write-Host "saved $shotFound"

        # The results are in the side bar, one row for every file and one
        # for every place in it. The files are told apart by the row of the
        # file that holds them.
        #
        # The rows under the box of the search are: the title of the search,
        # then the name of the first file and its place, then the name of
        # the second file and its place. So the name of the first file is
        # the second row under the box, and the name of the second file is
        # the fourth.
        $foundRows = Count-InkRows $found.Bitmap ($found.Left + $sideLeft) ($found.Top + $sideTop) $sideWidth $sideHeight $SIDEBAR_RGB 2
        Write-Host "rows of text in the side bar: $foundRows"

        $firstTop = $found.Top + $sideTop + (To-Screen ($SEARCH_BOX_HEIGHT + $ROW_HEIGHT * 1))
        $first = Count-Ink $found.Bitmap ($found.Left + $sideLeft) $firstTop $sideWidth (To-Screen $ROW_HEIGHT) $SIDEBAR_RGB 2
        $secondTop = $found.Top + $sideTop + (To-Screen ($SEARCH_BOX_HEIGHT + $ROW_HEIGHT * 3))
        $second = Count-Ink $found.Bitmap ($found.Left + $sideLeft) $secondTop $sideWidth (To-Screen $ROW_HEIGHT) $SIDEBAR_RGB 2
        Write-Host "pixels of the places: $first in the first file, $second in the second file"

        Check 'the place in the first folder of the workspace is listed' `
            ($first -gt 5) `
            "$first pixels of the first file of the workspace"

        Check 'the place in the second folder of the workspace is listed too' `
            ($second -gt 5) `
            "$second pixels of the second file of the workspace"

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
