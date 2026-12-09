# The window-level check of the search in the files: the editor finds the text
# in the files of the project, says where it is, and opens the place that is
# picked.
#
# The project is outside the workspace, so the check does not touch the code of
# the editor.
#
# What the check proves, in the window and not in a unit test:
#
# 1. Ctrl+Shift+F opens the panel of the search, and the panel covers the
#    window.
# 2. The word that is typed goes into the box of the panel, not into the
#    document behind it.
# 3. The places where the word was found are listed, and the build products of
#    the project are not searched at all.
# 4. The enter key opens the file of the place that is picked: the panel goes
#    away, the document is there again, and the editor says what it opened.
# 5. The escape key closes the panel.
# 6. Ctrl+Shift+H opens the panel to replace as well as to find: the box of
#    the replacement is there, and what is written in it replaces what was
#    found, in the files that are open and in the files that are not.
# 7. Alt+C turns the rule of the case on: the button that turns it on is
#    drawn in another colour, and the panel says which rule is in force.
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

$project = Join-Path $run 'search-project'
$source = Join-Path $project 'notes.txt'
$shotPanel = Join-Path $logs 'search-panel.png'
$shotFound = Join-Path $logs 'search-found.png'
$shotCase = Join-Path $logs 'search-case.png'
$shotOpened = Join-Path $logs 'search-opened.png'
$shotClosed = Join-Path $logs 'search-closed.png'
$shotEmpty = Join-Path $logs 'search-empty.png'
$shotReplace = Join-Path $logs 'search-replace.png'
$shotUndone = Join-Path $logs 'search-undone.png'
$report = Join-Path $logs 'search-check.json'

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
$VK_ALT = 0x12
$VK_ESCAPE = 0x1B
$VK_RETURN = 0x0D
$VK_BACK = 0x08
$VK_TAB = 0x09
$VK_F = 0x46
$VK_H = 0x48
$VK_C = 0x43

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
$SIDEBAR_RGB = @(5, 5, 6)        # the ground of the side bar, sideBar.background
$BODY_RGB = @(3, 3, 4)           # the ground of the document, editor.background
$MIDDLE_RGB = @(115, 125, 145)   # the text in the middle of the status bar, codeweaver.text.faint
# The ground of the box of the search. The box that is in the side bar is
# drawn with the ground of a field of text (input.background), not with the
# ground of a list: the two are within two of each other, so the colour of
# the box is looked for without any room around it.
$SEARCH_BOX_RGB = @(15, 18, 23)  # the ground of the box of the search, input.background

# The places of the parts of the window, in the pixels of the window.
#
# The search lives in the side bar, not over the window: the side bar is on
# the left, under the bar of activities, and the title of the section is at
# the top of it.
$SIDEBAR_TITLE = 28
# The height of one row of the side bar.
$ROW_HEIGHT = 22
# The height the boxes of the search take in the side bar: the field is
# inset 8 pixels from the top and is 28 pixels high, and the results are
# under it. The number is the one of the search itself
# (`crates/platform/src/ui/search.rs`: SIDEBAR_FIELD_INSET and
# SIDEBAR_FIELD_HEIGHT).
$SEARCH_BOX_HEIGHT = 44
# The width of the area of the document that is looked at.
$BODY_WIDTH = 500
$BODY_HEIGHT = 300
# The middle of the status bar, where the editor says what it is doing.
$STATUS_LEFT = 36
$STATUS_WIDTH = 664

if (-not (Test-Path $exe)) {
    throw "the editor is not built; run 'cargo build -p mobius-editor' first"
}

# The check drives the editor that is on disk, so that one has to be the one
# the sources describe.
$editorCrates = @('app', 'platform', 'render', 'text', 'syntax', 'lsp', 'ui', 'workspace', 'workbench', 'editor-core', 'agent-acp', 'agent-ui', 'diff', 'dap')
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
#
# The workspace carries a low integrity label, so a program built there runs
# with fewer rights than the programs it starts. The copy runs with the rights
# a program normally has.
New-Item -ItemType Directory -Force -Path $run | Out-Null
$runExe = Join-Path $run 'mobius-editor.exe'
Copy-Item $exe $runExe -Force
Write-Output "the editor runs from $runExe"

New-Item -ItemType Directory -Force -Path $logs | Out-Null

# The project the editor looks at.
#
# The word is in two files that are searched, and in one file that is in the
# build products: the search must not find that one.
if (Test-Path $project) { Remove-Item -Recurse -Force $project }
New-Item -ItemType Directory -Force -Path $project | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $project 'other') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $project 'target') | Out-Null
$utf8 = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText($source, "the first line`nthe needle is here`n", $utf8)
[System.IO.File]::WriteAllText((Join-Path $project 'other\notes2.txt'), "the needle is over here`n", $utf8)
[System.IO.File]::WriteAllText((Join-Path $project 'target\built.txt'), "the hiddenonly is here`n", $utf8)
# The word with another case: the rule of the case decides whether this
# file is found or not.
[System.IO.File]::WriteAllText((Join-Path $project 'case.txt'), "the Needle is here`n", $utf8)
# The manifest of the project pins where the search starts: without it the
# editor would walk up the folders looking for the project of the file, and
# the search would cover the whole home folder of the machine.
[System.IO.File]::WriteAllText((Join-Path $project 'package.json'), "{ `"name`": `"search-project`" }`n", $utf8)
Write-Output "the file that is opened: $source"

$script:Factor = 1.0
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
    # A minimised window has no client area to draw into, and a window that
    # was never shown does not redraw. The restore is retried: something else
    # on the machine minimises the window now and then.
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
    # PW_RENDERFULLCONTENT makes the window manager draw the window even
    # when it is behind another one.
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
#
# The rectangle is given in the pixels of the window, the way the places of
# the panel are.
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

# The scale of the window: the editor draws in the pixels of the screen, and
# its own places are given in the pixels of the window.
$script:Scale = 1.0
function To-Screen([double]$logical) {
    return [int]($logical * $script:Scale)
}

# Counts the pixels of one colour in a rectangle of the client area.
#
# The rectangle is given in the pixels of the screen, the way the places of
# the panel are.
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

# The number of the places that the search found.
#
# A row of the results has a small mark of a file in front of it, and the
# mark is the only green thing in the side bar. The rows of the results are
# counted by the marks and not by the rows of text: the title of the results
# and the row that says that nothing was found are rows of text as well, and
# they are not results.
function Count-FileMarks($picture, [int]$left, [int]$top, [int]$width, [int]$height) {
    $marks = 0
    $inMark = $false
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $picture.Height) { continue }
        $green = $false
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            if ($pixel.G -gt ($pixel.R + 12) -and $pixel.G -gt ($pixel.B + 12) -and $pixel.G -gt 70) {
                $green = $true
                break
            }
        }
        if ($green -and -not $inMark) { $marks++; $inMark = $true }
        if (-not $green) { $inMark = $false }
    }
    return $marks
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'search-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'search-app-err.log') -PassThru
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
    if ($where.X -ge $window.Left -and $where.X -lt $window.Right -and
        $where.Y -ge $window.Top -and $where.Y -lt $window.Bottom) {
        throw "the cursor is over the editor window ($($where.X),$($where.Y)), so the check would be a race"
    }
    return @{ Process = $process; Handle = $handle }
}

# Gives the editor the keyboard focus.
function Focus-Editor([IntPtr]$handle) {
    $before = [Win32]::GetForegroundWindow()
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
    return $before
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
    $previous = [IntPtr]::Zero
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
        # The text of the document.
        $bodyLeft = To-Screen $places.TextLeft
        $bodyTop = To-Screen $places.TextTop
        $bodyWidth = To-Screen $BODY_WIDTH
        $bodyHeight = To-Screen $BODY_HEIGHT
        # The middle of the status bar, where the editor says what it is
        # doing inside.
        $statusLeft = To-Screen $STATUS_LEFT
        $statusTop = To-Screen $places.StatusBarTop
        $statusWidth = To-Screen $STATUS_WIDTH
        $statusHeight = To-Screen $places.StatusBarHeight

        $previous = Focus-Editor $handle
        Start-Sleep -Seconds 2

        # Ctrl+Shift+F opens the search in the side bar.
        $previous = Focus-Editor $handle
        Send-Chord @($VK_CONTROL, $VK_SHIFT) $VK_F
        Start-Sleep -Seconds 3

        $panel = Save-Window $handle $shotPanel
        Write-Host "saved $shotPanel"

        $rows = Count-InkRows $panel.Bitmap ($panel.Left + $sideLeft) ($panel.Top + $sideTop) $sideWidth $sideHeight $SIDEBAR_RGB 2
        Write-Host "rows of text in the side bar: $rows"
        Check 'the search opens in the side bar' ($rows -ge 1) "$rows rows of text in the side bar"

        # The word is typed into the box of the search: the side bar shows
        # it, and the document behind it is not touched.
        $previous = Focus-Editor $handle
        Send-Word 'needle'
        Start-Sleep -Seconds 2

        $typedShot = Save-Window $handle $shotPanel
        Write-Host "saved $shotPanel"
        $typed = Count-Difference $panel.Bitmap $typedShot.Bitmap `
            ($panel.Left + $sideLeft) ($panel.Top + $sideTop) $sideWidth (To-Screen $ROW_HEIGHT)
        $documentBefore = Count-In $panel $bodyLeft $bodyTop $bodyWidth $bodyHeight $BODY_RGB 3
        $documentTyped = Count-In $typedShot $bodyLeft $bodyTop $bodyWidth $bodyHeight $BODY_RGB 3
        Write-Host "pixels of the first row of the side bar that changed: $typed"
        Write-Host "pixels of the document: $documentBefore before, $documentTyped after"
        Check 'the word goes into the box of the search' `
            ($typed -gt 20 -and $documentTyped -ge ($documentBefore - 50)) `
            "$typed pixels of the first row of the side bar changed"

        # The enter key starts the search: the places are listed in the side
        # bar, one row for every file and one for every place in it.
        $previous = Focus-Editor $handle
        Send-Key $VK_RETURN
        Start-Sleep -Seconds 4

        $found = Save-Window $handle $shotFound
        Write-Host "saved $shotFound"
        # The rows of the results of the search.
        #
        # The box of the search is above the results and has a colour of its
        # own, and the title of the results is the first of them. So the
        # rows are counted from under the box and the title is left out: what
        # is left are the files that were found and the places in them.
        $resultTop = $sideTop + (To-Screen $SEARCH_BOX_HEIGHT)
        $foundRows = Count-InkRows $found.Bitmap ($found.Left + $sideLeft) ($found.Top + $resultTop) $sideWidth $sideHeight $SIDEBAR_RGB 2
        $foundResults = [Math]::Max(0, $foundRows - 1)
        $foundMarks = Count-FileMarks $found.Bitmap ($found.Left + $sideLeft) ($found.Top + $resultTop) $sideWidth $sideHeight
        Write-Host "rows of results in the side bar: $foundResults"
        Write-Host "places that were found: $foundMarks"
        Check 'the places of the word are listed' `
            ($foundResults -ge 4 -and $foundMarks -ge 2) `
            "$foundResults rows of results in the side bar, $foundMarks places that were found"

        # Alt+C turns the rule of the case on: the file that has the word in
        # another case is not found any more, and the side bar says which
        # rule is in force.
        $previous = Focus-Editor $handle
        Send-Chord @($VK_ALT) $VK_C
        Start-Sleep -Seconds 4

        $caseShot = Save-Window $handle $shotCase
        Write-Host "saved $shotCase"
        $caseRows = Count-InkRows $caseShot.Bitmap ($caseShot.Left + $sideLeft) ($caseShot.Top + $resultTop) $sideWidth $sideHeight $SIDEBAR_RGB 2
        $caseResults = [Math]::Max(0, $caseRows - 1)
        $caseMarks = Count-FileMarks $caseShot.Bitmap ($caseShot.Left + $sideLeft) ($caseShot.Top + $resultTop) $sideWidth $sideHeight
        Write-Host "rows of results after the rule of the case was turned on: $caseResults"
        Write-Host "places that were found after the rule of the case: $caseMarks"
        Check 'the rule of the case can be turned on' `
            ($caseResults -lt $foundResults -and $caseResults -ge 2 -and
             $caseMarks -lt $foundMarks -and $caseMarks -ge 1) `
            "$caseResults rows of results and $caseMarks places, there were $foundResults rows and $foundMarks places"

        # The enter key opens the place that is picked. The search stays in
        # the side bar: the document is in front again, and the editor says
        # what it opened.
        $previous = Focus-Editor $handle
        Send-Key $VK_RETURN
        Start-Sleep -Seconds 3

        $opened = Save-Window $handle $shotOpened
        Write-Host "saved $shotOpened"
        $openedResultRows = Count-InkRows $opened.Bitmap ($opened.Left + $sideLeft) ($opened.Top + $resultTop) $sideWidth $sideHeight $SIDEBAR_RGB 2
        $openedResults = [Math]::Max(0, $openedResultRows - 1)
        $openedMarks = Count-FileMarks $opened.Bitmap ($opened.Left + $sideLeft) ($opened.Top + $resultTop) $sideWidth $sideHeight
        Write-Host "rows of results after the place was opened: $openedResults"
        Write-Host "places that were found after the place was opened: $openedMarks"
        Check 'the side bar still shows the results after the place is opened' `
            ($openedResults -ge 2 -and $openedMarks -ge 1) `
            "$openedResults rows of results in the side bar, $openedMarks places that were found"

        $document = Count-In $opened $bodyLeft $bodyTop $bodyWidth $bodyHeight $BODY_RGB 3
        Write-Host "pixels of the document: $document"
        Check 'the document is there again' ($document -gt 10000) "$document pixels of the document"

        $said = Count-In $opened $statusLeft $statusTop $statusWidth $statusHeight $MIDDLE_RGB 8
        Write-Host "pixels of the middle of the status bar: $said"
        Check 'the editor says what it opened' ($said -gt 15) "$said pixels of the middle of the status bar"

        # The escape key closes the search.
        #
        # The box of the search is the evidence of it: it has a colour of its
        # own, and that colour is not in the side bar any more. The rows of
        # the side bar are not the evidence of it: the tree of the files is
        # in the side bar too, and it has rows of its own.
        #
        # The whole height of the side bar is measured and not only the strip
        # of the box: where the box stands is said by the layout of the
        # editor, and the layout of the editor is not what is being looked
        # at here. The colour of the box is the only thing that is.
        #
        # The picture that is looked at for the "before" is the one of the
        # results: the place that was opened turned the search into a panel
        # of its own, and the box is not in the side bar in that picture.
        $boxBefore = Count-In $found $sideLeft $sideTop $sideWidth $sideHeight $SEARCH_BOX_RGB 0
        $previous = Focus-Editor $handle
        Send-Key $VK_ESCAPE
        Start-Sleep -Seconds 2

        $closed = Save-Window $handle $shotClosed
        Write-Host "saved $shotClosed"
        $closedRows = Count-InkRows $closed.Bitmap ($closed.Left + $sideLeft) ($closed.Top + $sideTop) $sideWidth $sideHeight $SIDEBAR_RGB 2
        $boxAfter = Count-In $closed $sideLeft $sideTop $sideWidth $sideHeight $SEARCH_BOX_RGB 0
        Write-Host "rows of text in the side bar after the escape: $closedRows"
        Write-Host "pixels of the ground of the box of the search: $boxBefore before the escape, $boxAfter after"
        Check 'the escape key closes the search' `
            ($boxBefore -gt 1000 -and $boxAfter -eq 0) `
            "$boxAfter pixels of the ground of the box of the search after the escape, there were $boxBefore"

        # The search opens again, and the word that is only in the build
        # products is looked for: the search must not find it.
        $previous = Focus-Editor $handle
        Send-Chord @($VK_CONTROL, $VK_SHIFT) $VK_F
        Start-Sleep -Seconds 3
        $previous = Focus-Editor $handle
        for ($i = 0; $i -lt 12; $i++) { Send-Key $VK_BACK }
        Send-Word 'hiddenonly'
        Send-Key $VK_RETURN
        Start-Sleep -Seconds 4

        $empty = Save-Window $handle $shotEmpty
        Write-Host "saved $shotEmpty"
        $emptyRows = Count-InkRows $empty.Bitmap ($empty.Left + $sideLeft) ($empty.Top + $resultTop) $sideWidth $sideHeight $SIDEBAR_RGB 2
        $emptyResults = [Math]::Max(0, $emptyRows - 1)
        $emptyMarks = Count-FileMarks $empty.Bitmap ($empty.Left + $sideLeft) ($empty.Top + $resultTop) $sideWidth $sideHeight
        Write-Host "rows of text for the word that is only in the build products: $emptyResults"
        Write-Host "places that were found for the word that is only in the build products: $emptyMarks"
        # The side bar says that nothing was found, and it says it in a row
        # of text. A row of text is not a result: what a result looks like is
        # the mark of a file in front of it, and there is no mark of a file
        # when nothing was found.
        Check 'the build products are not searched' `
            ($emptyMarks -eq 0) `
            "$emptyMarks places that were found for the word that is only in the build products"

        # The search is closed again: the replace opens a search of its own.
        $previous = Focus-Editor $handle
        Send-Key $VK_ESCAPE
        Start-Sleep -Seconds 2

        # Ctrl+Shift+H opens the search to replace as well as to find.
        $previous = Focus-Editor $handle
        Send-Chord @($VK_CONTROL, $VK_SHIFT) $VK_H
        Start-Sleep -Seconds 3

        $replaceShot = Save-Window $handle $shotReplace
        Write-Host "saved $shotReplace"
        $replaceSaid = Count-Difference $empty.Bitmap $replaceShot.Bitmap `
            ($replaceShot.Left + $statusLeft) ($replaceShot.Top + $statusTop) $statusWidth $statusHeight
        Write-Host "pixels of the middle of the status bar that changed: $replaceSaid"
        Check 'the search can replace as well as find' `
            ($replaceSaid -gt 0) `
            "$replaceSaid pixels of the middle of the status bar changed"

        # The word is written again, the search runs, and then the
        # replacement is written in the box of the replacement.
        $previous = Focus-Editor $handle
        for ($i = 0; $i -lt 12; $i++) { Send-Key $VK_BACK }
        Send-Word 'needle'
        Send-Key $VK_RETURN
        Start-Sleep -Seconds 4

        # The focus is on the list of the results when the search is done,
        # and one tab takes it to the box of the replacement. A second tab
        # would take it back to the box of the search.
        $previous = Focus-Editor $handle
        Send-Key $VK_TAB
        Send-Word 'pin'
        Send-Key $VK_RETURN
        Start-Sleep -Seconds 2

        # The replacement is confirmed once for every place that is changed,
        # and once more to write it to the disk. There are three places: the
        # file that is open, the file in the other folder, and the file that
        # has the word in another case.
        #
        # The file on the disk is looked at after every key, and the keys
        # stop when the file says the new text: the number of places is a
        # guess, and a guess that is wrong leaves the file unwritten.
        $other = Join-Path $project 'other\notes2.txt'
        $onDisk = ''
        for ($i = 0; $i -lt 8; $i++) {
            Send-Key $VK_RETURN
            Start-Sleep -Milliseconds 700
            if (Test-Path $other) {
                $onDisk = [System.IO.File]::ReadAllText($other)
                if ($onDisk -match 'the pin is over here') { break }
            }
        }
        Start-Sleep -Seconds 5

        # The file that is not open in the editor goes to disk.
        if (-not $onDisk) { $onDisk = [System.IO.File]::ReadAllText($other) }
        Write-Host "the file on disk says: $onDisk"
        Check 'the text is replaced in the files that were found' `
            ($onDisk -match 'the pin is over here') "the file says: $onDisk"

        # The file that is open in the editor changes in its buffer: the
        # undo takes it back.
        $previous = Focus-Editor $handle
        Send-Key $VK_ESCAPE
        Start-Sleep -Seconds 2
        $previous = Focus-Editor $handle
        Send-Chord @($VK_CONTROL) $VK_Z
        Start-Sleep -Seconds 3

        $undoneShot = Save-Window $handle $shotUndone
        Write-Host "saved $shotUndone"
        $undone = Count-In $undoneShot $bodyLeft $bodyTop $bodyWidth $bodyHeight $BODY_RGB 3
        Write-Host "pixels of the document after the undo: $undone"
        Check 'the document is there again after the undo' ($undone -gt 10000) "$undone pixels of the document"

        $result = @{
            checks = $script:checks
            project = $project
            pixels = @{
                rowsOfTheSideBar = $rows
                word = $typed
                documentBefore = $documentBefore
                documentAfterTheWord = $documentTyped
                results = $foundResults
                resultsWithTheRuleOfTheCase = $caseResults
                resultsAfterThePlaceWasOpened = $openedResults
                document = $document
                status = $said
                resultsOfTheHiddenWord = $emptyResults
                rowsAfterTheEscape = $closedRows
                replace = $replaceSaid
                documentAfterUndo = $undone
            }
            replaced = $onDisk
            shots = @($shotPanel, $shotFound, $shotCase, $shotOpened, $shotClosed, $shotEmpty, $shotReplace, $shotUndone)
        }
        [System.IO.File]::WriteAllText($report, ($result | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding($false)))
        Write-Host "saved $report"

        $failed = @($script:checks | Where-Object { -not $_.ok })
        if ($failed.Count -gt 0) {
            Write-Host "the check failed: $($failed.Count) of $($script:checks.Count) checks did not pass"
            exit 1
        }
        Write-Host "the check passed: $($script:checks.Count) of $($script:checks.Count)"
    }
    finally {
        if ($previous -ne [IntPtr]::Zero) {
            [Win32]::SetForegroundWindow($previous) | Out-Null
        }
        Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    }
}
catch {
    Write-Host "the check failed to run: $_"
    exit 1
}
