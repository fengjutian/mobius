# The window-level check of the marks in front of the names in the tree of
# files: every kind of file has a mark of its own, in a colour of its own.
#
# The project is a folder of its own, outside the workspace, so the check does
# not touch the code of the editor.
#
# What the check proves, in the window and not in a unit test:
#
# 1. The file of code has a mark in front of its name.
# 2. The setting has a mark of its own.
# 3. The piece of text has a mark of its own.
# 4. The picture has a mark of its own.
#
# The marks are blocks of colour, so the colours of the check go through the
# conversion that turns the colour of the code into the colour of the screen.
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

$project = Join-Path $run 'file-icons-project'
$folder = Join-Path $project 'src'
$source = Join-Path $folder 'main.rs'
$shot = Join-Path $logs 'file-icons.png'
$report = Join-Path $logs 'file-icons-check.json'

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


# The colours the check looks for.
#
# The screen shows the colours of the theme as they are: what the theme says
# is what is on the screen, and the numbers below are the numbers of that
# colour. The theme is the one the check writes into the settings of the
# editor, so the colours do not depend on the theme of the person who runs
# the check.
$CODE_RGB = @(92, 163, 242)      # the mark of a piece of code, codeweaver.fileIcon.code
$SETTING_RGB = @(242, 179, 77)   # the mark of a settings file, codeweaver.fileIcon.setting
$TEXT_RGB = @(112, 199, 143)     # the mark of a piece of text, codeweaver.fileIcon.text
$PICTURE_RGB = @(209, 128, 219)  # the mark of a picture, codeweaver.fileIcon.picture

# The hue of a colour: where on the wheel of colours it sits.
#
# The marks of the files are glyphs of an icon font, and the strokes of such
# a glyph are thinner than a pixel: every one of them is blended with the
# ground under it, and not one of them is the colour of the mark. Counting
# the pixels of one colour therefore finds nothing at all. What is left of
# the colour of a mark when it is blended with a grey is its hue, and that
# is what the mark is looked for by.
function Get-Hue($rgb) {
    $red = [double]$rgb[0]
    $green = [double]$rgb[1]
    $blue = [double]$rgb[2]
    $max = [Math]::Max($red, [Math]::Max($green, $blue))
    $min = [Math]::Min($red, [Math]::Min($green, $blue))
    $delta = $max - $min
    if ($delta -eq 0) { return 0.0 }
    if ($max -eq $red) { $hue = 60.0 * (($green - $blue) / $delta) }
    elseif ($max -eq $green) { $hue = 60.0 * ((($blue - $red) / $delta) + 2.0) }
    else { $hue = 60.0 * ((($red - $green) / $delta) + 4.0) }
    if ($hue -lt 0) { $hue += 360.0 }
    return $hue
}

# Counts the pixels that are of the hue of a colour and are strong enough to
# be a colour and not a shade of grey.
#
# The name of a file next to the mark is a soft grey, and the ground under
# the tree is a darker one: neither of them is a colour of its own, and
# neither of them is counted.
function Count-Hue($picture, [int]$left, [int]$top, [int]$width, [int]$height, [double]$hue) {
    $count = 0
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $picture.Height) { continue }
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            $red = [double]$pixel.R
            $green = [double]$pixel.G
            $blue = [double]$pixel.B
            $max = [Math]::Max($red, [Math]::Max($green, $blue))
            $min = [Math]::Min($red, [Math]::Min($green, $blue))
            $delta = $max - $min
            # A grey is not a colour: the ground and the names of the files
            # are grey, and the marks are not.
            if ($delta -lt 40) { continue }
            # A weak colour is the ground with a little of the mark in it.
            if (($delta / $max) -lt 0.35) { continue }
            if ($max -eq $red) { $here = 60.0 * (($green - $blue) / $delta) }
            elseif ($max -eq $green) { $here = 60.0 * ((($blue - $red) / $delta) + 2.0) }
            else { $here = 60.0 * ((($red - $green) / $delta) + 4.0) }
            if ($here -lt 0) { $here += 360.0 }
            $away = [Math]::Abs($here - $hue)
            if ($away -gt 180) { $away = 360.0 - $away }
            if ($away -le 20) { $count++ }
        }
    }
    return $count
}

# The places of the parts of the window are in the file the editor writes
# them into, and not in this script: the tree of files is in the side bar,
# under the title of the section.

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

# The files of the check. They are all in one folder, so that the tree of
# files shows all of them at once: a file of code, a setting, a piece of text
# and a picture.
if (Test-Path $project) { Remove-Item -Recurse -Force $project }
New-Item -ItemType Directory -Force -Path $folder | Out-Null
[System.IO.File]::WriteAllText(
    (Join-Path $folder 'Cargo.toml'),
    "[workspace]`n",
    (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllText(
    (Join-Path $folder 'notes.md'),
    ("# notes`n"),
    (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllText(
    (Join-Path $folder 'logo.png'),
    ("not a picture, but the tree only reads the name`n"),
    (New-Object System.Text.UTF8Encoding($false)))
[System.IO.File]::WriteAllText(
    $source,
    ("one`ntwo`nthree`n"),
    (New-Object System.Text.UTF8Encoding($false)))
Write-Output "the folder of the files: $folder"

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

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'file-icons-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'file-icons-app-err.log') -PassThru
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
        $windowShot = Save-Window $handle $shot
        Write-Host "saved $shot"

        # The tree of files is on the right of the bar of activities, below the
        # title of the section.
        $layout = Get-LayoutOf $layoutFile ($windowShot.Height / $script:Scale)
        $places = Get-Places $layout
        $treeTopInWindow = $places.SidebarTop + $places.SidebarTitleHeight
        $treeLeft = (To-Screen $places.SidebarLeft)
        $treeTop = (To-Screen $treeTopInWindow)
        $treeWidth = (To-Screen $places.SidebarWidth)
        $treeHeight = (To-Screen ($places.StatusBarTop - $treeTopInWindow))
        Write-Host "the tree of files is at $($places.SidebarLeft),$treeTopInWindow"

        # The mark of a file is a glyph of the icon font, and the strokes of
        # it are thinner than a pixel: what is left of the colour of the mark
        # is its hue. The marks are looked for by that, and not by a colour
        # that no pixel of them is exactly.
        $code = Count-Hue $windowShot.Bitmap $treeLeft $treeTop $treeWidth $treeHeight (Get-Hue $CODE_RGB)
        Write-Host "pixels of the mark of the file of code: $code"
        Check 'the file of code has a mark of its own' ($code -gt 8) "$code pixels of the hue of the mark of the code"

        $setting = Count-Hue $windowShot.Bitmap $treeLeft $treeTop $treeWidth $treeHeight (Get-Hue $SETTING_RGB)
        Write-Host "pixels of the mark of the setting: $setting"
        Check 'the setting has a mark of its own' ($setting -gt 8) "$setting pixels of the hue of the mark of the setting"

        $text = Count-Hue $windowShot.Bitmap $treeLeft $treeTop $treeWidth $treeHeight (Get-Hue $TEXT_RGB)
        Write-Host "pixels of the mark of the piece of text: $text"
        Check 'the piece of text has a mark of its own' ($text -gt 8) "$text pixels of the hue of the mark of the text"

        $picture = Count-Hue $windowShot.Bitmap $treeLeft $treeTop $treeWidth $treeHeight (Get-Hue $PICTURE_RGB)
        Write-Host "pixels of the mark of the picture: $picture"
        Check 'the picture has a mark of its own' ($picture -gt 8) "$picture pixels of the hue of the mark of the picture"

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
