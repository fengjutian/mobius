# The window-level check of what the language server says about the document:
# the symbols of the document, and the places that hold the same word as the
# one at the caret.
#
# The check drives the editor with a language server of its own: the fake
# server that lives in crates/lsp. It answers the question about the symbols
# of the document with two symbols, one of them with a method of its own, and
# it answers the question about the word at the caret with two places.
#
# What the check proves, in the window and not in a unit test:
#
# 1. The editor starts the language server that is named on the command line.
# 2. The word at the caret is lit up in the places the server says.
# 3. The command that shows the outline opens a panel over the body of the
#    document.
# 4. The symbols the server said are in the list of the panel.
# 5. The enter key opens the symbol: the panel goes away.
# 6. The editor says what it opened.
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

# The language server of the check: the fake one of the tests. It has to be
# built, or the editor has no server to ask and every answer is empty.
$fakeServer = Join-Path $root 'target\debug\fake-lsp-server.exe'

# The file of the check. The server lights up the second line and the fifth,
# and both of them are long enough for the light to be seen.
$project = Join-Path $run 'lsp-project'
$source = Join-Path $project 'outline.rs'
$shotHighlight = Join-Path $logs 'lsp-highlight.png'
$shotPanel = Join-Path $logs 'lsp-panel.png'
$shotOpened = Join-Path $logs 'lsp-opened.png'
$report = Join-Path $logs 'lsp-outline-check.json'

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

# The virtual keys the check presses.
$VK_CONTROL = 0x11
$VK_SHIFT = 0x10
$VK_O = 0x4F
$VK_DOWN = 0x28
$VK_RIGHT = 0x27
$VK_RETURN = 0x0D

# The places of the parts of the window, in the pixels of the window.
#
# The panel of the symbols floats over the body of the document, the way the
# box that asks for a name does.
$BOX_WIDTH = 560.0
# The height of the line the name is typed into.
$INPUT_HEIGHT = 40.0
# The height of one row of the list.
$ROW = 22.0
# The ground of the panel of the symbols, codeweaver.list.background.
$PANEL_RGB = @(26, 31, 41)
# The ground of the places that hold the same word as the one at the caret,
# editor.wordHighlightBackground.
$HIGHLIGHT_RGB = @(52, 58, 70)

if (-not (Test-Path $exe)) {
    throw "the editor is not built; run 'cargo build -p mobius-editor' first"
}
if (-not (Test-Path $fakeServer)) {
    throw "the language server of the check is not built; run 'cargo build -p mobius-lsp --bin fake-lsp-server' first"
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

# The file of the check, with a manifest of its own: the project is a folder
# of its own, outside the workspace, so that the check does not touch the
# code of the editor.
if (Test-Path $project) { Remove-Item -Recurse -Force $project }
New-Item -ItemType Directory -Force -Path $project | Out-Null
[System.IO.File]::WriteAllText(
    (Join-Path $project 'Cargo.toml'),
    "[workspace]`n",
    (New-Object System.Text.UTF8Encoding($false)))
$lines = @(
    'fn main() {',
    '    let alpha = 1;',
    '    let beta = 2;',
    '    let gamma = 3;',
    '    println!("{}", alpha);',
    '}'
)
[System.IO.File]::WriteAllText(
    $source,
    (($lines -join "`n") + "`n"),
    (New-Object System.Text.UTF8Encoding($false)))
Write-Output "the file of the check: $source"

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

# Presses a key that has no modifier.
function Send-Key([int]$virtualKey) {
    [Win32]::keybd_event([byte]$virtualKey, 0, [uint32]0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
    [Win32]::keybd_event([byte]$virtualKey, 0, [uint32]2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 60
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

# The rows of the list that have something written in them.
#
# Every row of the list is twenty-two high, and the text of a row is
# eighteen. The row that is picked has a colour of its own, so the ink of a
# row is told from the ground of that row and not from the ground of the
# panel.
function Count-FilledRows($picture, [int]$left, [int]$top, [int]$width, [int]$height, [int]$rowHeight) {
    $rows = 0
    $count = [Math]::Floor($height / $rowHeight)
    for ($row = 0; $row -lt $count; $row++) {
        $rowTop = $top + $row * $rowHeight
        $ground = Get-Ground $picture $left $rowTop $width $rowHeight
        $ink = 0
        for ($y = $rowTop; $y -lt $rowTop + $rowHeight; $y++) {
            if ($y -lt 0 -or $y -ge $picture.Height) { continue }
            for ($x = $left; $x -lt $left + $width; $x++) {
                if ($x -lt 0 -or $x -ge $picture.Width) { continue }
                $pixel = $picture.GetPixel($x, $y)
                if ([Math]::Abs($pixel.R - $ground[0]) -gt 6 -or
                    [Math]::Abs($pixel.G - $ground[1]) -gt 6 -or
                    [Math]::Abs($pixel.B - $ground[2]) -gt 6) {
                    $ink++
                }
            }
        }
        if ($ink -gt 5) { $rows++ }
    }
    return $rows
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'lsp-outline-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'lsp-outline-app-err.log') -PassThru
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

    # The editor is started with the language server of the check: the fake
    # one of the tests. The server has to say hello before it can be asked
    # anything, and the editor asks it about the word at the caret on its
    # own, so the window is given a moment before the caret is moved.
    $editor = Start-Editor @($source, '--lsp', ('"{0}"' -f $fakeServer))
    $handle = $editor.Handle
    try {
        Write-Host "editor window: $handle, scale $($script:Factor)"

        # The places of the parts of the window are the ones the editor says
        # they are.
        $layout = Get-WindowLayout $layoutFile
        $places = Get-Places $layout

        Focus-Editor $handle

        # The caret is moved onto a word: down to the second line, and five
        # characters to the right, which puts it inside the word "let".
        #
        # The editor asks the server about the word at the caret by itself,
        # and the server answers with two places of the document. The places
        # are lit up under the text.
        Send-Key $VK_DOWN
        for ($i = 0; $i -lt 5; $i++) { Send-Key $VK_RIGHT }

        # The text of the document, with the places that are lit up in it.
        $textLeft = $places.TextLeft - 10.0
        $textTop = $places.TextTop
        $textWidth = [Math]::Min(600.0, $places.ClientWidth - $textLeft)
        $textHeight = $places.LineHeight * 6.0

        $lit = 0
        $highlight = $null
        for ($attempt = 1; $attempt -le 10; $attempt++) {
            Start-Sleep -Milliseconds 800
            if ($highlight) { $highlight.Bitmap.Dispose() }
            $highlight = Save-Window $handle $shotHighlight
            $area = Region $highlight $textLeft $textTop $textWidth $textHeight
            $lit = Count-Color $highlight.Bitmap $area.Left $area.Top $area.Width $area.Height $HIGHLIGHT_RGB 1
            Write-Host "attempt ${attempt}: $lit pixels of the colour of the word that is lit up"
            if ($lit -gt 20) { break }
        }
        Write-Host "saved $shotHighlight"

        Check 'the places that hold the same word are lit up' `
            ($lit -gt 20) `
            "$lit pixels of the colour of the word that is lit up"

        # The bar at the bottom before anything is opened: it is the ground
        # the words of the editor are compared with.
        $statusOfBefore = Region $highlight 0 $places.StatusBarTop 600 $places.StatusBarHeight
        $inkStatusBefore = Count-Ink $highlight.Bitmap $statusOfBefore.Left $statusOfBefore.Top $statusOfBefore.Width $statusOfBefore.Height
        Write-Host "the bar at the bottom before the symbol is opened: $inkStatusBefore pixels of ink"

        # The command that shows the outline: Ctrl+Shift+O. It opens a panel
        # over the body of the document with the symbols of the document in
        # it.
        #
        # The key is pressed again when the panel is not there: the server
        # may not have said hello yet when the key is pressed the first
        # time, and the editor does not ask a server that cannot answer.
        $boxX = $places.TextLeft + 8.0
        $boxY = $places.TextTop + 8.0
        $rowOneY = $boxY + $INPUT_HEIGHT + 4.0

        $panel = $null
        $groundOfBox = 0
        for ($attempt = 1; $attempt -le 6; $attempt++) {
            Focus-Editor $handle
            Send-Chord @($VK_CONTROL, $VK_SHIFT) $VK_O
            Start-Sleep -Seconds 2
            # The picture of the last try is thrown away: the panel that is
            # looked at is the one of this try, and it is read after the loop.
            if ($panel) { $panel.Bitmap.Dispose() }
            $panel = Save-Window $handle $shotPanel
            $box = Region $panel $boxX $boxY $BOX_WIDTH ($INPUT_HEIGHT + $ROW * 3)
            $groundOfBox = Count-Color $panel.Bitmap $box.Left $box.Top $box.Width $box.Height $PANEL_RGB 4
            Write-Host "attempt ${attempt}: the ground of the panel over the body: $groundOfBox pixels"
            if ($groundOfBox -gt 500) { break }
        }
        Write-Host "saved $shotPanel"

        Check 'the command that shows the outline opens a panel over the body' `
            ($groundOfBox -gt 500) `
            "$groundOfBox pixels of the ground of the panel"

        # The symbols the server said are in the list of the panel: the fake
        # server answers with two symbols, one of them with a method of its
        # own, so the list has three rows in it.
        $rows = Count-FilledRows $panel.Bitmap `
            ([int]($panel.Left + (To-Screen $boxX))) `
            ([int]($panel.Top + (To-Screen $rowOneY))) `
            (To-Screen $BOX_WIDTH) `
            ([int](To-Screen ($ROW * 3))) `
            ([int](To-Screen $ROW))
        Write-Host "rows of the list that have something in them: $rows"

        Check 'the symbols the server said are in the list' `
            ($rows -eq 3) `
            "$rows rows of the list have something in them"

        # The enter key opens the symbol that is picked: the panel goes away.
        Send-Key $VK_RETURN
        Start-Sleep -Seconds 2
        Focus-Editor $handle
        $opened = Save-Window $handle $shotOpened
        Write-Host "saved $shotOpened"

        $boxAfter = Region $opened $boxX $boxY $BOX_WIDTH ($INPUT_HEIGHT + $ROW * 3)
        $groundOfBoxAfter = Count-Color $opened.Bitmap $boxAfter.Left $boxAfter.Top $boxAfter.Width $boxAfter.Height $PANEL_RGB 4
        Write-Host "the ground of the panel after the symbol was opened: $groundOfBoxAfter pixels"

        Check 'the panel goes away when the symbol is opened' `
            ($groundOfBoxAfter -lt 50) `
            "$groundOfBoxAfter pixels of the ground of the panel"

        # The bar at the bottom says what was opened. It is compared with the
        # bar before the symbol was opened: the bar always holds something,
        # and what tells the two apart is the words that were added to it.
        $status = Region $opened 0 $places.StatusBarTop 600 $places.StatusBarHeight
        $inkStatus = Count-Ink $opened.Bitmap $status.Left $status.Top $status.Width $status.Height
        Write-Host "the bar at the bottom: $inkStatus pixels of ink, it was $inkStatusBefore"

        Check 'the editor says what it opened' `
            ($inkStatus -gt $inkStatusBefore) `
            "$inkStatus pixels of ink in the bar at the bottom, it was $inkStatusBefore"

        # The error output of the editor is the evidence that the server was
        # started: the editor says so when it cannot start one.
        $errors = Get-Content (Join-Path $logs 'lsp-outline-app-err.log') -Raw -ErrorAction SilentlyContinue
        $couldNotStart = if ($errors) { $errors -match 'could not start the language server' } else { $false }
        Write-Host "the error output of the editor: $errors"

        Check 'the editor starts the language server' `
            (-not $couldNotStart) `
            "the editor did not say that it could not start the language server"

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
