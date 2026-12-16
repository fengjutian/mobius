# The window-level check of the panel of the commands: Ctrl+Shift+P opens it,
# the commands of the editor are listed, writing narrows the list down, the
# escape key closes it, and the enter key runs the command that is picked.
#
# The project is a folder of its own, outside the workspace, so the check does
# not touch the code of the editor.
#
# What the check proves, in the window and not in a unit test:
#
# 1. Ctrl+Shift+P opens the panel of the commands: the box of the commands is
#    on the screen, and the window behind it is still there.
# 2. The commands of the editor are listed.
# 3. Writing in the box narrows the list down to the command that is wanted.
# 4. The escape key closes the panel, and the document is back.
# 5. The enter key runs the command that is picked: the panel of the settings
#    is there, so the command ran.
# 6. The escape key does not close the settings: the settings are a page of
#    the editor, and a page is closed with the key that closes a tab, not
#    with the escape key.
# 7. The settings are in front of the document: they took its place.
#
# The keys are injected into the system, the way a keyboard would, because the
# window reads the state of the modifiers from the keyboard itself.
#
# The places of the parts of the window are read from the file the editor
# writes them into, and not written down here: a number that is written down
# twice goes wrong.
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

$project = Join-Path $run 'palette-project'
$source = Join-Path $project 'notes.txt'
$shotBefore = Join-Path $logs 'command-palette-before.png'
$shotOpen = Join-Path $logs 'command-palette-open.png'
$shotNarrow = Join-Path $logs 'command-palette-narrow.png'
$shotClosed = Join-Path $logs 'command-palette-closed.png'
$shotRan = Join-Path $logs 'command-palette-ran.png'
$report = Join-Path $logs 'command-palette-check.json'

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
$VK_RETURN = 0x0D
$VK_ESCAPE = 0x1B
$VK_P = 0x50


# The colours the check looks for.
#
# The screen shows the colours of the theme as they are: what the theme says
# is what is on the screen, and the numbers below are the numbers of that
# colour. The theme is the one the check writes into the settings of the
# editor, so the colours do not depend on the theme of the person who runs
# the check.
$PALETTE_BOX_RGB = @(26, 28, 38)     # the ground of the box of the commands, quickInput.background
$PALETTE_LINE_RGB = @(77, 148, 245)  # the line of colour on the top of the box, focusBorder
$COMMAND_RGB = @(219, 227, 240)      # the names of the commands, list.foreground
$SETTINGS_GROUND_RGB = @(3, 3, 4)    # the ground of the panel of the settings, editor.background

# The height of the line the text is written in, in the pixels of the editor.
$PALETTE_HEADER_HEIGHT = 36.0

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
#
# The workspace carries a low integrity label, so a program built there runs
# with fewer rights than the programs it starts. The copy runs with the
# rights a program normally has.
New-Item -ItemType Directory -Force -Path $run | Out-Null
$runExe = Join-Path $run 'mobius-editor.exe'
Copy-Item $exe $runExe -Force
Write-Output "the editor runs from $runExe"

New-Item -ItemType Directory -Force -Path $logs | Out-Null

# The file that is opened. The check only needs a document with text in it.
if (Test-Path $project) { Remove-Item -Recurse -Force $project }
New-Item -ItemType Directory -Force -Path $project | Out-Null
[System.IO.File]::WriteAllText(
    $source,
    "the notes of the check`n`nthe second line of the notes`n",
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

# Presses a key that has no modifier.
function Send-Key([int]$virtualKey) {
    [Win32]::keybd_event([byte]$virtualKey, 0, [uint32]0, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 40
    [Win32]::keybd_event([byte]$virtualKey, 0, [uint32]2, [UIntPtr]::Zero)
    Start-Sleep -Milliseconds 40
}

# The key of one character.
function Get-VirtualKey([char]$character) {
    if ($character -eq ' ') { return 0x20 }
    if ($character -eq '/') { return 0xBF }
    if ($character -eq '.') { return 0xBE }
    if ($character -eq '-') { return 0xBD }
    $code = [int][char]$character
    if ($code -ge 97 -and $code -le 122) { return 0x41 + ($code - 97) }
    if ($code -ge 48 -and $code -le 57) { return 0x30 + ($code - 48) }
    throw "the check cannot press the key $character"
}

# Types a text.
function Send-Text([string]$text) {
    foreach ($character in $text.ToCharArray()) {
        Send-Key (Get-VirtualKey $character)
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

# Counts the bright pixels in a rectangle of the client area: the text of the
# document is much brighter than the ground it is drawn on.
function Count-Bright-In($shot, [int]$left, [int]$top, [int]$width, [int]$height) {
    $count = 0
    for ($y = $shot.Top + $top; $y -lt $shot.Top + $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $shot.Bitmap.Height) { continue }
        for ($x = $shot.Left + $left; $x -lt $shot.Left + $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $shot.Bitmap.Width) { continue }
            $pixel = $shot.Bitmap.GetPixel($x, $y)
            if ($pixel.R -ge 120 -and $pixel.G -ge 120) { $count++ }
        }
    }
    return $count
}

# Counts the pixels that are not the same in the two pictures, in a rectangle
# of the client area.
#
# The two pictures are of the same window, so the places of the client area
# are the same in both of them.
function Count-Differences($first, $second, [int]$left, [int]$top, [int]$width, [int]$height) {
    $count = 0
    for ($y = $top; $y -lt $top + $height; $y++) {
        for ($x = $left; $x -lt $left + $width; $x++) {
            $oneX = $first.Left + $x
            $oneY = $first.Top + $y
            $otherX = $second.Left + $x
            $otherY = $second.Top + $y
            if ($oneX -lt 0 -or $oneX -ge $first.Bitmap.Width) { continue }
            if ($oneY -lt 0 -or $oneY -ge $first.Bitmap.Height) { continue }
            if ($otherX -lt 0 -or $otherX -ge $second.Bitmap.Width) { continue }
            if ($otherY -lt 0 -or $otherY -ge $second.Bitmap.Height) { continue }
            $one = $first.Bitmap.GetPixel($oneX, $oneY)
            $other = $second.Bitmap.GetPixel($otherX, $otherY)
            if ($one.R -ne $other.R -or $one.G -ne $other.G -or $one.B -ne $other.B) {
                $count++
            }
        }
    }
    return $count
}

# The place of the panel of the commands, in the pixels of the window.
#
# The panel is in the middle of the window, and its width is fixed, so where
# it is depends on the size of the window. It is worked out from the size
# that was measured, the way the code works it out.
#
# The numbers are the ones of the editor: the width of the panel, the height
# of the line the text is written in, the padding around the list, the height
# of one command of the list and how many of them are shown are in
# crates/platform/src/ui/command_ui.rs (the constants WIDTH, ITEM_HEIGHT,
# VISIBLE, PADDING and HEADER_HEIGHT, and the function panel_rect).
function Get-PaletteRect($shot) {
    $logicalWidth = $shot.Width / $script:Scale
    $width = [Math]::Min(640.0, [Math]::Max(200.0, $logicalWidth - 40.0))
    return @{
        Left = ($logicalWidth - $width) / 2.0
        Top = 32.0
        Width = $width
        # The list of the commands starts under the line the text is written in.
        ListTop = 32.0 + 8.0 + $PALETTE_HEADER_HEIGHT
        RowHeight = 24.0
        Rows = 10
    }
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'palette-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'palette-app-err.log') -PassThru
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
        $previous = Focus-Editor $handle
        Start-Sleep -Seconds 2

        # Ctrl+Shift+P opens the panel of the commands.
        #
        # The window is looked at before the panel is opened: the panel floats
        # over the window, so the part of the window that is not under the
        # panel has to be the same in the two pictures.
        $previous = Focus-Editor $handle
        $beforeShot = Save-Window $handle $shotBefore
        Write-Host "saved $shotBefore"
        $layout = Get-LayoutOf $layoutFile ($beforeShot.Height / $script:Scale)
        $places = Get-Places $layout
        Write-Host "the text of the document starts at $($places.TextLeft),$($places.TextTop)"

        $previous = Focus-Editor $handle
        Send-Chord @($VK_CONTROL, $VK_SHIFT) $VK_P
        Start-Sleep -Seconds 2

        $openShot = Save-Window $handle $shotOpen
        Write-Host "saved $shotOpen"
        $palette = Get-PaletteRect $openShot
        # The box of the commands is on the screen: its ground is the ground
        # of the quick input, and it is there in the place of the box.
        $boxArea = (To-Screen $palette.Width) * (To-Screen $PALETTE_HEADER_HEIGHT)
        $box = Count-In $openShot (To-Screen $palette.Left) (To-Screen ($palette.Top + 2.0)) (To-Screen $palette.Width) (To-Screen $PALETTE_HEADER_HEIGHT) $PALETTE_BOX_RGB 2
        Write-Host "pixels of the ground of the box: $box of $boxArea"
        Check 'Ctrl+Shift+P opens the panel of the commands' ($box -gt ($boxArea / 2)) ("{0:N2} of the box of the commands is its own ground" -f ($box / $boxArea))

        # The panel floats over the window: the part of the window that is not
        # under the panel is the same as it was before the panel was opened.
        # The document is still there behind the panel.
        $logicalWidth = $openShot.Width / $script:Scale
        $beside = $palette.Left + $palette.Width
        $besideWidth = $logicalWidth - $beside - 8.0
        $changed = Count-Differences $beforeShot $openShot (To-Screen $beside) (To-Screen 64.0) (To-Screen $besideWidth) (To-Screen 240.0)
        Write-Host "pixels of the window beside the panel that changed: $changed"
        Check 'the window behind the panel is still there' ($changed -lt 200) "$changed pixels of the window beside the panel changed"

        # The commands of the editor are listed.
        $listLeft = $palette.Left + 12.0
        $listWidth = $palette.Width - 130.0
        $listTop = $palette.ListTop
        $listHeight = $palette.RowHeight * $palette.Rows
        $listed = Count-In $openShot (To-Screen $listLeft) (To-Screen $listTop) (To-Screen $listWidth) (To-Screen $listHeight) $COMMAND_RGB 12
        Write-Host "pixels of the names of the commands: $listed"
        Check 'the commands of the editor are listed' ($listed -gt 100) "$listed pixels of the names of the commands"

        # The line of colour on the top of the panel is there.
        $line = Count-In $openShot (To-Screen $palette.Left) (To-Screen $palette.Top) (To-Screen $palette.Width) (To-Screen 2.0) $PALETTE_LINE_RGB 8
        Write-Host "pixels of the line on the top of the panel: $line"
        Check 'the panel has its line of colour' ($line -gt 200) "$line pixels of the line"

        # Writing in the box narrows the list down.
        $previous = Focus-Editor $handle
        Send-Text 'settings'
        Start-Sleep -Seconds 2

        $narrowShot = Save-Window $handle $shotNarrow
        Write-Host "saved $shotNarrow"
        $narrowed = Count-In $narrowShot (To-Screen $listLeft) (To-Screen $listTop) (To-Screen $listWidth) (To-Screen $listHeight) $COMMAND_RGB 12
        Write-Host "pixels of the names of the commands: $listed before, $narrowed after"
        Check 'writing narrows the list down' ($narrowed -lt ($listed / 3)) "the names of the commands went from $listed pixels to $narrowed pixels"

        # The escape key closes the panel, and the document is back.
        $previous = Focus-Editor $handle
        Send-Key $VK_ESCAPE
        Start-Sleep -Seconds 2

        $closedShot = Save-Window $handle $shotClosed
        Write-Host "saved $shotClosed"
        # The box of the commands is gone: the ground of the box is not there
        # any more, in the place where the box was.
        $left = Count-In $closedShot (To-Screen $palette.Left) (To-Screen ($palette.Top + 2.0)) (To-Screen $palette.Width) (To-Screen $PALETTE_HEADER_HEIGHT) $PALETTE_BOX_RGB 2
        $body = Count-Bright-In $closedShot (To-Screen $places.TextLeft) (To-Screen $places.TextTop) (To-Screen 400) (To-Screen 200)
        Write-Host "pixels of the ground of the box: $left, bright pixels of the document: $body"
        Check 'the escape key closes the panel' ($left -lt ($boxArea / 10)) "$left pixels of the ground of the box are left"
        Check 'the document is there' ($body -gt 20) "$body bright pixels of the document"

        # The enter key runs the command that is picked: the panel of the
        # settings is there, so the command ran.
        $previous = Focus-Editor $handle
        Send-Chord @($VK_CONTROL, $VK_SHIFT) $VK_P
        Start-Sleep -Seconds 2
        $previous = Focus-Editor $handle
        Send-Text 'settings'
        Start-Sleep -Seconds 2
        $previous = Focus-Editor $handle
        Send-Key $VK_RETURN
        Start-Sleep -Seconds 3

        $ranShot = Save-Window $handle $shotRan
        Write-Host "saved $shotRan"
        $settings = Count-In $ranShot 0 0 $ranShot.Width $ranShot.Height $SETTINGS_GROUND_RGB 6
        $share = $settings / ($ranShot.Width * $ranShot.Height)
        Write-Host "pixels of the ground of the settings: $settings"
        Check 'the enter key runs the command that is picked' ($share -gt 0.30) ("{0:N2} of the window is the ground of the settings" -f $share)

        # The escape key does not close the settings: the settings are a
        # page of the editor and a page is closed with the key that closes
        # a tab, not with the escape key. The escape key is for the search
        # box of the page. The page stays, and it stays in front of the
        # document.
        $previous = Focus-Editor $handle
        Send-Key $VK_ESCAPE
        Start-Sleep -Seconds 2

        $afterShot = Save-Window $handle (Join-Path $logs 'command-palette-after.png')
        Write-Host "saved $(Join-Path $logs 'command-palette-after.png')"
        $left = Count-In $afterShot 0 0 $afterShot.Width $afterShot.Height $SETTINGS_GROUND_RGB 6
        $share = $left / ($afterShot.Width * $afterShot.Height)
        Write-Host "pixels of the ground of the settings: $left"
        Check 'the escape key does not close the settings' ($share -gt 0.30) ("{0:N2} of the window is still the settings" -f $share)

        # The settings took the place of the document: the place of the
        # document is the ground of the settings now.
        $bodyGround = Count-In $afterShot (To-Screen $places.TextLeft) (To-Screen $places.TextTop) (To-Screen 400) (To-Screen 200) $SETTINGS_GROUND_RGB 2
        $bodyArea = (To-Screen 400) * (To-Screen 200)
        Write-Host "pixels of the ground of the settings in the place of the document: $bodyGround of $bodyArea"
        Check 'the settings are in front of the document' ($bodyGround -gt ($bodyArea / 2)) "$bodyGround of $bodyArea pixels of the place of the document are the settings"

        $result = @{
            checks = $script:checks
            project = $project
            pixels = @{
                box = $box
                boxArea = $boxArea
                changedBesideThePanel = $changed
                boxAfterClosing = $left
                listed = $listed
                line = $line
                narrowed = $narrowed
                settings = $settings
                settingsInFrontOfTheDocument = $bodyGround
            }
            shots = @($shotBefore, $shotOpen, $shotNarrow, $shotClosed, $shotRan)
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
