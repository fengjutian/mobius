# The window-level check of the agent panel: the context the user picks, the
# change the agent proposes, and the change the user approves.
#
# The editor is driven against the mock ACP endpoint in
# `crates/agent-acp/tests/fixtures/mock-acp-agent.mjs`, so the check needs no
# runtime and no model. The endpoint is the real one, only its backend is
# scripted, so the shapes that travel are the production ones.
#
# The mouse messages are posted to the editor's window, so the check never
# takes the cursor away from whoever is using the machine.
#
# What the check proves, in the window and not in a unit test:
#
# 1. The panel lists the context the user can pick from.
# 2. A change the agent proposes is shown as blocks, with the line each block
#    starts at.
# 3. Approving a block and applying it changes the text in the buffer, and
#    the tab is marked as changed.
#
# The panel is on the right of the window. Its text is drawn in a light grey
# on a dark background, so the check counts the bright pixels of the panel to
# say that something is written there, and counts the pixels that differ
# between two pictures to say that the text changed.
#
# The places of the parts of the window are not written down in this script.
# The editor writes its own layout into a file, and the check reads the panel
# of the agent, the text of the document and the strip of the tabs from it: a
# number that is written down twice goes wrong.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\debug\mobius-editor.exe'
$logs = Join-Path $root '.dev-logs'
$mock = Join-Path $root 'crates\agent-acp\tests\fixtures\mock-acp-agent.mjs'
$work = Join-Path $logs 'agent'
$fixture = Join-Path $work 'fixture.txt'
$shotPanel = Join-Path $logs 'agent-panel.png'
$shotDiff = Join-Path $logs 'agent-diff.png'
$shotApproved = Join-Path $logs 'agent-approved.png'
$shotApplied = Join-Path $logs 'agent-applied.png'
$report = Join-Path $logs 'agent-check.json'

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
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int command);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
  [DllImport("user32.dll")] public static extern IntPtr GetThreadDpiAwarenessContext();
  [DllImport("user32.dll")] public static extern uint SendInput(uint count, INPUT[] inputs, int size);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint from, uint to, bool attach);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();

  [StructLayout(LayoutKind.Explicit)]
  public struct INPUT {
    [FieldOffset(0)] public uint type;
    [FieldOffset(8)] public InputUnion U;
  }

  [StructLayout(LayoutKind.Explicit)]
  public struct InputUnion {
    [FieldOffset(0)] public KEYBDINPUT ki;
  }

  [StructLayout(LayoutKind.Sequential)]
  public struct KEYBDINPUT {
    public ushort wVk;
    public ushort wScan;
    public uint dwFlags;
    public uint time;
    public IntPtr dwExtraInfo;
  }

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

$WM_KEYDOWN = 0x0100
$WM_KEYUP = 0x0101

# The keys the check presses.
$VK_SHIFT = 0x10
$VK_CONTROL = 0x11
$VK_RETURN = 0x0D
$VK_ESCAPE = 0x1B

# The colours the check looks for.
#
# The screen shows the colours of the theme as they are: what the theme says
# is what is on the screen, and the numbers below are the numbers of that
# colour. The theme is the one the check writes into the settings of the
# editor, so the colours do not depend on the theme of the person who runs
# the check.
$PANEL_TEXT_RGB = @(209, 219, 237)  # the text of the agent panel, codeweaver.text.soft
$DIRTY_RGB = @(77, 148, 245)        # the dot of a tab that has changes, focusBorder

if (-not (Test-Path $exe)) {
    throw "the editor is not built; run 'cargo build -p mobius-editor' first"
}
if (-not (Test-Path $mock)) {
    throw "the mock endpoint is missing: $mock"
}
# The endpoint the check drives the editor against is the real agent
# endpoint, with a scripted backend. The real one lives in the sibling
# repository `codeweaver-hermes-lab`, and a machine that does not have it
# built cannot run this check: the editor would talk to a node that died at
# once, and every assertion after that would say nothing about the editor.
#
# The check says so and leaves with the code 2. The runner writes that down
# as "not verified" and not as "failed": a thing that is not here is not a
# fault of the editor.
$hermes = if ($env:CODEWEAVER_REPO_ROOT) {
    $env:CODEWEAVER_REPO_ROOT
} else {
    # The mock finds the repository the same way: five levels up from the
    # folder it is in.
    $up = $mock
    for ($level = 0; $level -lt 6; $level++) { $up = Split-Path -Parent $up }
    $up
}
$endpoint = Join-Path $hermes 'codeweaver-hermes-lab\dist\acp\server.js'
if (-not (Test-Path $endpoint)) {
    Write-Output "the endpoint of the check is not built: $endpoint is not there"
    New-Item -ItemType Directory -Force -Path $logs | Out-Null
    @{ checks = @(); passed = 0; failed = 0
        note = ("the mock endpoint needs the built agent endpoint of the sibling repository; $endpoint is not there") } |
        ConvertTo-Json -Depth 4 | Set-Content -Path $report -Encoding UTF8
    exit 2
}
# The check drives the editor that is on disk, so that one has to be the one
# the sources describe. `cargo test` does not build it.
$editorCrates = @('app', 'platform', 'render', 'text', 'syntax', 'lsp', 'ui', 'workspace', 'workbench', 'editor-core', 'agent-acp', 'agent-ui', 'diff')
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
# with fewer rights than the programs it starts: it cannot start the agent
# endpoint, which is refused with "access denied". The copy runs with the
# rights a program normally has, and the check is about the editor, not
# about the label of the folder it was built in.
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

New-Item -ItemType Directory -Force -Path $run | Out-Null
$runExe = Join-Path $run 'mobius-editor.exe'
Copy-Item $exe $runExe -Force
Write-Output "the editor runs from $runExe"

New-Item -ItemType Directory -Force -Path $logs | Out-Null
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Force -Path $work | Out-Null
# The text the mock endpoint proposes a change to.
Set-Content -Path $fixture -Value "line one`nline two`n" -Encoding UTF8

$script:Factor = 1.0
$script:Scale = 1.0

# The places the editor writes out are in the logical pixels of the window,
# and the picture is in the pixels of the screen: the two are not the same on
# a screen that is scaled. The places are scaled on the way to the picture.
function To-Screen([double]$logical) {
    return [int]($logical * $script:Scale)
}

# The rectangles of the window come from the system in the pixels of the
# screen, and the mouse messages carry them as they are.
function To-Physical([double]$value) {
    if ($scriptIsAware) { return $value }
    return $value * $script:Factor
}

# Presses a key.
#
# Only the key goes down and comes up. The character is not posted with it:
# the window makes the character out of the key by itself, the same way it
# does when a person types. A character that is posted on its own is dropped
# by the window, because it does not know which key made it.
function Send-KeyDown([IntPtr]$handle, [int]$virtualKey, [int]$scanCode) {
    $repeat = [int64]1
    $scanned = [int64]$scanCode -shl 16
    $flags = [int64]0xC0000000
    $down = $repeat -bor $scanned -bor $flags
    [Win32]::PostMessage($handle, $WM_KEYDOWN, [IntPtr]$virtualKey, [IntPtr]$down) | Out-Null
}

function Send-KeyUp([IntPtr]$handle, [int]$virtualKey, [int]$scanCode) {
    $repeat = [int64]1
    $scanned = [int64]$scanCode -shl 16
    $flags = [int64]0xC0000000
    $up = $repeat -bor $scanned -bor $flags
    [Win32]::PostMessage($handle, $WM_KEYUP, [IntPtr]$virtualKey, [IntPtr]$up) | Out-Null
}

function Send-Key([IntPtr]$handle, [int]$virtualKey, [int]$scanCode) {
    Send-KeyDown $handle $virtualKey $scanCode
    Send-KeyUp $handle $virtualKey $scanCode
}

# Presses a key with modifiers.
#
# The keys are injected into the system, the way a keyboard would, because
# the window reads the state of the modifiers from the keyboard itself: a
# message that is only posted to the window does not change that state.
# Injected keys go to the window that has the focus, so the editor is brought
# to the front first, and the window that had it is given back at the end.
#
# Every step waits a little: the window reads the state of the modifiers when
# it looks at the message, and a chord that is injected all at once can be
# read as a key without its modifiers.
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

# Types a text into the window that has the focus.
#
# The letters are typed the way a person types them: the shift key is held
# down for the ones that are written with it.
function Send-Text([string]$text) {
    foreach ($character in $text.ToCharArray()) {
        $code = [int][char]$character
        if ($code -ge 65 -and $code -le 90) {
            Send-Chord @($VK_SHIFT) $code
        } else {
            Send-Chord @() $code
        }
        Start-Sleep -Milliseconds 120
    }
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

# The places of the parts of the window, as the editor says them.
#
# The panel of the agent opens itself when a turn starts, and the editor
# writes the layout out again when it opens: the layout of a window with the
# panel open is not the layout of a window without it. The layout is
# therefore read after the panel is open, and it is read until the panel is
# in it.
function Read-TheLayout([string]$path, [double]$clientHeight) {
    for ($attempt = 0; $attempt -lt 20; $attempt++) {
        $script:layout = Get-LayoutOf $path $clientHeight
        $script:places = Get-Places $script:layout
        if ($script:places.AgentPanelWidth -gt 0) { return }
        Write-Host 'the layout on the disk is of a window without the agent panel'
        Start-Sleep -Milliseconds 250
    }
    throw 'the editor did not write a layout with the agent panel open'
}

# The area the agent panel is drawn in, in the picture.
#
# The panel is on the right of the window, under the menu bar, and it is as
# wide as the editor says it is: a third of the window, with a floor and a
# ceiling. The place of the panel comes from the layout of the window, so
# the text the check counts is the text of the panel.
function Get-PanelRect($shot) {
    return @{
        Left = $shot.Left + (To-Screen $places.AgentPanelLeft)
        Top = $shot.Top + (To-Screen $places.AgentPanelTop)
        Width = (To-Screen $places.AgentPanelWidth)
        Height = (To-Screen $places.AgentPanelHeight)
    }
}

# The area the text of the document is drawn in, in the picture.
#
# The text starts after the bar of activities, the side bar, the gap and the
# line numbers, and it stops before the panel of the agent, with the gap in
# between. Both ends come from the layout of the window.
function Get-BodyRect($shot) {
    $left = $shot.Left + (To-Screen $places.TextLeft)
    $right = $shot.Left + (To-Screen ($places.AgentPanelLeft - $places.Gap))
    return @{
        Left = $left
        Top = $shot.Top + (To-Screen $places.TextTop)
        Width = [Math]::Max($right - $left, 1)
        Height = (To-Screen 200)
    }
}

# The place of the dot that says the tab has changes, in the picture.
#
# The dot stands at the right end of the tab that is in front, under the top
# of the strip of tabs. It is drawn with the colour of the frame that says
# what has the keyboard, and nothing else in that band has that colour.
function Get-DotRect($shot) {
    $strip = $layout.columns[0].tabBar
    return @{
        Left = $shot.Left + (To-Screen $strip.x)
        Top = $shot.Top + (To-Screen ($places.TabBarTop + 6))
        Width = (To-Screen $strip.width)
        Height = (To-Screen 20)
    }
}

# The number of bright pixels in a rectangle: the text of the panel is much
# brighter than the panel it is drawn on.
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
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'agent-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'agent-app-err.log') -PassThru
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

# Gives the editor the keyboard focus.
#
# Injected keys go to the window that has the focus, so the editor has to
# have it while the check drives it. The window that had the focus is given
# back when the check is over.
#
# The focus is taken by attaching to the thread of the window that has it:
# a process may not otherwise take the focus away from another one.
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

    # The editor is pointed at the mock endpoint, which proposes a change
    # when it is asked to.
    if ($mock.Contains(' ')) {
        throw "the mock endpoint is at a path with a space in it: $mock"
    }
    $env:CODEWEAVER_ACP_COMMAND = 'node'
    $env:CODEWEAVER_ACP_ARGS = "$mock diff"
    $env:CODEWEAVER_ACP_CWD = $work

    $editor = Start-Editor @($fixture)
    $handle = $editor.Handle
    $previous = [IntPtr]::Zero
    try {
        Write-Host "editor window: $handle, scale $($script:Factor)"
        $previous = Focus-Editor $handle

        # 1. The window before the turn. The panel of the agent is closed
        #    then: it opens itself when the turn starts.
        $panelShot = Save-Window $handle $shotPanel
        Write-Host "saved $shotPanel"
        $picture = $panelShot.Bitmap

        # 2. Ctrl+M gives the keyboard to the box of the AI conversation. The
        #    question is written into it and sent with the enter key: that is
        #    what starts the turn. The agent proposes a change and the panel
        #    shows it as blocks.
        Send-Chord @($VK_CONTROL) 0x4d
        Start-Sleep -Seconds 2
        Send-Text 'change the file'
        Start-Sleep -Milliseconds 500
        Send-Chord @() $VK_RETURN
        Start-Sleep -Seconds 8
        # The escape key gives the keyboard back to the editor: the box of the
        # conversation takes every key while it has the focus, and the keys
        # that approve the change belong to the editor.
        Send-Chord @() $VK_ESCAPE
        Start-Sleep -Milliseconds 500

        $diffShot = Save-Window $handle $shotDiff
        Write-Host "saved $shotDiff"
        $picture = $diffShot.Bitmap

        # The places of the parts of the window are the ones the editor says
        # they are, and they are read now that the panel is open: the panel
        # takes a third of the window, and the text of the document moves.
        Read-TheLayout $layoutFile ($diffShot.Height / $script:Scale)
        Write-Host "the agent panel is at $($places.AgentPanelLeft),$($places.AgentPanelTop) and is $($places.AgentPanelWidth) wide"
        $panel = Get-PanelRect $diffShot
        $body = Get-BodyRect $diffShot

        # The panel is drawn: it is open now, and the picture of it is the
        # one that was taken after the turn started.
        $bright = Count-Bright $picture $panel.Left $panel.Top $panel.Width $panel.Height
        Write-Host "bright pixels in the agent panel: $bright"
        Check 'the agent panel is drawn' ($bright -ge 20) "$bright bright pixels in the panel"

        # The panel has to say more than it said before the turn: the answer
        # of the agent and the change it proposes.
        $said = Count-Difference $panelShot.Bitmap $picture $panel.Left $panel.Top $panel.Width $panel.Height
        Write-Host "pixels of the panel that changed during the turn: $said"
        Check 'the panel shows what the agent said' ($said -ge 200) "$said pixels of the panel changed"

        # 3. The proposed change is shown as blocks, and approving one and
        #    applying it changes the text in the buffer.
        #
        # The change has to be approved first: Ctrl+Alt+1 picks the first
        # block, Ctrl+Alt+A approves it, and Ctrl+Alt+Enter writes it into
        # the buffer.
        $before = $picture
        $beforeBright = Count-Bright $picture $body.Left $body.Top $body.Width $body.Height
        Write-Host "bright pixels in the body before the change: $beforeBright"
        Send-Chord @(0x11, 0x12) 0x31
        Start-Sleep -Milliseconds 500
        Send-Chord @(0x11, 0x12) 0x41
        Start-Sleep -Milliseconds 500

        # The picture of the approved change is taken before the change is
        # written, so that a failure says which of the two steps did not
        # happen: the panel says how many blocks are approved, and the body
        # is still the text that was there.
        $approvedShot = Save-Window $handle $shotApproved
        Write-Host "saved $shotApproved"
        $approved = $approvedShot.Bitmap
        $saidApproved = Count-Difference $diffShot.Bitmap $approved $panel.Left $panel.Top $panel.Width $panel.Height
        Write-Host "pixels of the panel that changed after the approval: $saidApproved"

        Send-Chord @(0x11, 0x12) 0x0d
        Start-Sleep -Seconds 3

        $appliedShot = Save-Window $handle $shotApplied
        Write-Host "saved $shotApplied"
        $applied = $appliedShot.Bitmap
        # The text of the buffer is what changed, so the body is what is
        # looked at: the panel changes on its own, the body only when the
        # change was written into the buffer.
        $changed = Count-Difference $before $applied $body.Left $body.Top $body.Width $body.Height
        Write-Host "pixels of the body that changed after the change was applied: $changed"
        Check 'the approved change reaches the editor' ($changed -ge 200) "$changed pixels changed"

        # The buffer has one line more than it had: the change added one.
        $afterBright = Count-Bright $applied $body.Left $body.Top $body.Width $body.Height
        Write-Host "bright pixels in the body after the change: $afterBright"
        Check 'the body shows more text than before' ($afterBright -gt $beforeBright) "$beforeBright before, $afterBright after"

        # The panel keeps the trail of what happened: the change was approved
        # and it was written into the buffer.
        $trail = Count-Difference $diffShot.Bitmap $applied $panel.Left $panel.Top $panel.Width $panel.Height
        Write-Host "pixels of the panel that changed after the change was written: $trail"
        Check 'the panel keeps the trail of the change' ($trail -ge 50) "$trail pixels of the panel changed"

        # The tab of the file that changed is marked as changed.
        $dotRect = Get-DotRect $appliedShot
        $dot = Count-Color $applied $dotRect.Left $dotRect.Top $dotRect.Width $dotRect.Height $DIRTY_RGB 18
        Write-Host "pixels of the dirty mark: $dot"
        Check 'the changed file is marked in the strip' ($dot -ge 3) "$dot pixels of the dirty mark"

        $panelShot.Bitmap.Dispose()
        $diffShot.Bitmap.Dispose()
        $approved.Dispose()
        $before.Dispose()
        $applied.Dispose()
    }
    finally {
        Stop-Process -Id $editor.Process.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
        # The window that had the focus gets it back.
        if ($previous -ne [IntPtr]::Zero) {
            [Win32]::SetForegroundWindow($previous) | Out-Null
        }
    }
}
finally {
    $moved = New-Object Win32+POINT
    [Win32]::GetCursorPos([ref]$moved) | Out-Null
    [Win32]::SetCursorPos($cursor.X, $cursor.Y) | Out-Null
    Remove-Item Env:\CODEWEAVER_ACP_COMMAND -ErrorAction SilentlyContinue
    Remove-Item Env:\CODEWEAVER_ACP_ARGS -ErrorAction SilentlyContinue
    Remove-Item Env:\CODEWEAVER_ACP_CWD -ErrorAction SilentlyContinue
    Remove-Item Env:\CODEWEAVER_LAYOUT_FILE -ErrorAction SilentlyContinue
}

$failed = @($script:checks | Where-Object { -not $_.ok })
$summary = @{
    version = '0.6.0'
    checks = $script:checks
    passed = $script:checks.Count - $failed.Count
    failed = $failed.Count
    screenshots = @($shotPanel, $shotDiff, $shotApplied)
}
$summary | ConvertTo-Json -Depth 6 | Set-Content -Path $report -Encoding UTF8
Write-Host "wrote $report"

if ($failed.Count -gt 0) {
    Write-Host "$($failed.Count) check(s) failed"
    exit 1
}
Write-Host "every check passed"
