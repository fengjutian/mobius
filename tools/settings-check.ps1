# The window-level check of the settings page: the settings are a tab of the
# editor, the way the settings of VS Code are, and what they say takes effect
# at once.
#
# The check opens a file that is bigger than the default limit, so the editor
# starts by refusing to colour it. The settings are then opened, the limit is
# raised in the page, the tab of the settings is closed, and the file is
# coloured again.
#
# What the check proves, in the window and not in a unit test:
#
# 1. Ctrl+, opens the settings as a tab: the strip of tabs gains a tab, and
#    the page is drawn in the column under it.
# 2. The window is not dimmed under the settings: the settings are a page of
#    the editor, not a panel over it.
# 3. Raising the limit in the page brings the colours back: the text of the
#    document has coloured pixels in it that it did not have before.
# 4. The tab of the settings is closed again, and the document is in front.
#
# The keys are injected into the system, the way a keyboard would, because the
# window reads the state of the modifiers from the keyboard itself: a message
# that is only posted to the window does not change that state.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\debug\mobius-editor.exe'
$logs = Join-Path $root '.dev-logs'
$work = Join-Path $logs 'settings'
$big = Join-Path $work 'big.rs'
$shotBefore = Join-Path $logs 'settings-before.png'
$shotPanel = Join-Path $logs 'settings-page.png'
$shotAfter = Join-Path $logs 'settings-after.png'
$report = Join-Path $logs 'settings-check.json'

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
  [DllImport("user32.dll")] public static extern IntPtr SetProcessDpiAwarenessContext(IntPtr value);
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
$VK_CONTROL = 0x11
$VK_COMMA = 0xBC
$VK_DOWN = 0x28
$VK_RIGHT = 0x27
$VK_W = 0x57
$VK_RETURN = 0x0D

# The places of the parts of the window are not written down here: the editor
# writes them into a file, and the check reads them from there. The menu bar
# is thirty pixels tall, the strip of tabs is thirty-four, and the row that
# says where the file is is twenty-four; the column of the editor starts
# after the bar of activities and the side bar.
#
# The one number that is written down here is the height of the title of the
# side bar: the rows of the side bar are under it.
$SIDEBAR_TITLE = 28

if (-not (Test-Path $exe)) {
    throw "the editor is not built; run 'cargo build -p mobius-editor' first"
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
# with fewer rights than the programs it starts. The copy runs with the rights
# a program normally has, and the check is about the editor, not about the
# label of the folder it was built in.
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

# The file the settings of the editor are written into. It is the file the
# theme was written into, and the check reads the limit of the size of a
# file from it.
$settingsFile = Join-Path $appData 'CodeWeaver\settings.json'

New-Item -ItemType Directory -Force -Path $run | Out-Null
$runExe = Join-Path $run 'mobius-editor.exe'
Copy-Item $exe $runExe -Force
Write-Output "the editor runs from $runExe"

New-Item -ItemType Directory -Force -Path $logs | Out-Null
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Force -Path $work | Out-Null

# A file that is bigger than the default limit of one megabyte, and that has
# fewer lines than the default limit of fifty thousand.
$lines = New-Object System.Collections.Generic.List[string]
$bytes = 0
$index = 0
while ($bytes -lt 1500000) {
    $line = "fn f$index() { let x = $index; let y = $index * 2; }`n"
    $lines.Add($line)
    $bytes += $line.Length
    $index++
}
[System.IO.File]::WriteAllText($big, ($lines -join ''), (New-Object System.Text.UTF8Encoding($false)))
Write-Output "the big file is $bytes bytes and $($lines.Count) lines"

$script:Factor = 1.0
$script:Scale = 1.0

# The places of the window are in the pixels of the window, and the picture
# is in the pixels of the screen: the two are not the same on a screen that
# is scaled.
function To-Screen([double]$logical) {
    return [int]($logical * $script:Scale)
}

function To-Physical([double]$value) {
    if ($scriptIsAware) { return $value }
    return $value * $script:Factor
}

# Presses a key with modifiers.
#
# The keys are injected into the system, the way a keyboard would, because the
# window reads the state of the modifiers from the keyboard itself: a message
# that is only posted to the window does not change that state.
# Injected keys go to the window that has the focus, so the editor is brought
# to the front first.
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
        Start-Sleep -Milliseconds 40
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

# Counts the bright pixels in a rectangle: the text of the editor is much
# brighter than the background it is drawn on.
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

# Counts the coloured pixels in a rectangle: a pixel whose channels do not
# agree is a pixel of coloured text, and coloured text is syntax highlighting.
function Count-Colored($picture, [int]$left, [int]$top, [int]$width, [int]$height) {
    $count = 0
    for ($y = $top; $y -lt $top + $height; $y++) {
        if ($y -lt 0 -or $y -ge $picture.Height) { continue }
        for ($x = $left; $x -lt $left + $width; $x++) {
            if ($x -lt 0 -or $x -ge $picture.Width) { continue }
            $pixel = $picture.GetPixel($x, $y)
            $highest = [Math]::Max($pixel.R, [Math]::Max($pixel.G, $pixel.B))
            $lowest = [Math]::Min($pixel.R, [Math]::Min($pixel.G, $pixel.B))
            if (($highest - $lowest) -ge 30) { $count++ }
        }
    }
    return $count
}

# The area the text of the document is drawn in, in the picture.
#
# The place of the text is the one the editor says it is: the strip of tabs
# and the row that says where the file is are above it, and the line numbers
# are on its left.
function Get-BodyRect($shot) {
    $body = $layout.columns[0].body
    return @{
        Left = $shot.Left + [int](To-Screen $body.x)
        Top = $shot.Top + [int](To-Screen $body.y)
        Width = [int](To-Screen $body.width)
        Height = [int](To-Screen 200)
    }
}

# The part of the document that holds nothing but the text.
#
# The blue bar on the left of the body and the caret in the first line are
# not text, and both of them have a colour of their own.
function Get-TextRect($shot) {
    $body = Get-BodyRect $shot
    return @{
        Left = $body.Left + [int](To-Screen 24)
        Top = $body.Top + [int](To-Screen 30)
        Width = [Math]::Max($body.Width - [int](To-Screen 40), 1)
        Height = [Math]::Max($body.Height - [int](To-Screen 40), 1)
    }
}

# The strip of tabs, where the tabs of the editor are.
#
# The tabs of the editor are under the menu bar: the menu bar is 30 high and
# the strip of tabs is 34.
function Get-TabStripRect($shot) {
    $strip = $layout.columns[0].tabBar
    return @{
        Left = $shot.Left + [int](To-Screen $strip.x)
        Top = $shot.Top + [int](To-Screen $places.TabBarTop)
        Width = [int](To-Screen 600)
        Height = [int](To-Screen $places.TabBarHeight)
    }
}

# The side bar of the window, with the tree of files in it.
#
# The tree is drawn at the left of the window, under the bar of activities,
# and under the title of the section.
function Get-SideBarRect($shot) {
    return @{
        Left = $shot.Left + [int](To-Screen ($places.SidebarLeft + 4))
        Top = $shot.Top + [int](To-Screen ($places.MenuBarHeight + $SIDEBAR_TITLE))
        Width = [int](To-Screen ($places.SidebarWidth - 8))
        Height = [int](To-Screen 300)
    }
}

# Two points: one inside the search box of the page of the settings, and one
# right below it.
#
# The page begins under the strip of tabs, the search box is 24 pixels from
# the left of the column and 9 pixels below the top of the page, and it is 26
# pixels high. The box is drawn with its own colour, and the page around it
# with the colour of the page: where the two points are not the same colour,
# the box is drawn.
function Get-SearchBoxPoints($shot) {
    $column = $layout.columns[0].tabBar.x
    $pageTop = $places.TabBarTop + $places.TabBarHeight
    $x = $shot.Left + [int](To-Screen ($column + 24 + 200))
    $top = $shot.Top + [int](To-Screen ($pageTop + 9))
    return @{
        Inside = @{ X = $x; Y = $top + [int](To-Screen 20) }
        Below = @{ X = $x; Y = $top + [int](To-Screen 32) }
    }
}

# Whether two colours are not the same.
function Colors-Differ($one, $other) {
    return ([Math]::Abs($one.R - $other.R) -ge 6) -or
           ([Math]::Abs($one.G - $other.G) -ge 6) -or
           ([Math]::Abs($one.B - $other.B) -ge 6)
}

function Start-Editor([string[]]$arguments) {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 500
    $process = Start-Process -FilePath $runExe -ArgumentList $arguments `
        -RedirectStandardOutput (Join-Path $logs 'settings-app-out.log') `
        -RedirectStandardError (Join-Path $logs 'settings-app-err.log') -PassThru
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
#
# Injected keys go to the window that has the focus, so the editor has to
# have it while the check drives it. The window that had the focus is given
# back when the check is over.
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

    $editor = Start-Editor @($big)
    $handle = $editor.Handle
    $previous = [IntPtr]::Zero
    try {
        Write-Host "editor window: $handle, scale $($script:Factor)"

        # The places of the parts of the window are the ones the editor says
        # they are.
        $layout = Get-WindowLayout $layoutFile
        $places = Get-Places $layout

        $previous = Focus-Editor $handle

        # Before the settings are opened, the file is too big to be coloured:
        # the text of the document is there, but none of it has a colour.
        $before = Save-Window $handle $shotBefore
        Write-Host "saved $shotBefore"
        $text = Get-TextRect $before
        $coloredBefore = Count-Colored $before.Bitmap $text.Left $text.Top $text.Width $text.Height
        Write-Host "coloured pixels in the text: $coloredBefore"
        Check 'the file over the limit is not coloured' ($coloredBefore -le 20) "$coloredBefore coloured pixels before the limit is raised"

        $tabs = Get-TabStripRect $before
        $tabsBefore = Count-Bright $before.Bitmap $tabs.Left $tabs.Top $tabs.Width $tabs.Height
        $side = Get-SideBarRect $before
        $sideBefore = Count-Bright $before.Bitmap $side.Left $side.Top $side.Width $side.Height

        # Ctrl,+ opens the settings as a tab of the editor.
        Send-Chord @($VK_CONTROL) $VK_COMMA
        Start-Sleep -Seconds 2
        $pageShot = Save-Window $handle $shotPanel
        Write-Host "saved $shotPanel"

        # The strip of tabs holds one more tab: the one of the settings.
        $tabsAfter = Count-Bright $pageShot.Bitmap $tabs.Left $tabs.Top $tabs.Width $tabs.Height
        Write-Host "bright pixels in the strip of tabs: $tabsBefore before, $tabsAfter with the settings"
        Check 'the settings are a tab of the editor' ($tabsAfter -ge ($tabsBefore + 8)) "the strip of tabs went from $tabsBefore bright pixels to $tabsAfter"

        # The page is drawn in the column: the search box of the page has its
        # own colour, and the page around it has the colour of the page.
        $points = Get-SearchBoxPoints $pageShot
        $inside = $pageShot.Bitmap.GetPixel($points.Inside.X, $points.Inside.Y)
        $below = $pageShot.Bitmap.GetPixel($points.Below.X, $points.Below.Y)
        Write-Host "the search box is ($($inside.R),$($inside.G),$($inside.B)) and the page under it is ($($below.R),$($below.G),$($below.B))"
        Check 'the page of the settings is drawn' (Colors-Differ $inside $below) 'the search box of the page has a colour of its own'

        # The window is not dimmed under the settings: they are a page of the
        # editor, not a panel over it.
        $sideAfter = Count-Bright $pageShot.Bitmap $side.Left $side.Top $side.Width $side.Height
        Write-Host "bright pixels in the side bar: $sideBefore before, $sideAfter with the settings"
        Check 'the window is not dimmed under the settings' ($sideAfter -ge ($sideBefore - 4)) "the tree of files went from $sideBefore bright pixels to $sideAfter"

        # The limit of the size of a file is raised in the page: the setting
        # is **found by its name** and not by counting the rows of the list.
        # Counting the rows is a number written twice: the list of the
        # settings grows, and the check then changes a setting that is not
        # the one it means. One step of the limit is a hundred kilobytes,
        # and eight steps are enough for the file of one and a half megabytes
        # to be coloured again.
        Send-Text 'editor.maxTokenizationFileSize'
        Start-Sleep -Seconds 1
        for ($i = 0; $i -lt 8; $i++) { Send-Key $VK_RIGHT }
        Start-Sleep -Seconds 2

        # The editor has to have taken the new limit: the file of the
        # settings says how big a file may be to be highlighted.
        #
        # A key that is not in the file is a different thing from a key that
        # is in it and says zero: the first means the setting was never
        # changed, the second means it was changed to nothing. So the file is
        # read as it is, and the key is looked for in it.
        $limit = 0
        $written = ''
        for ($attempt = 1; $attempt -le 10; $attempt++) {
            $limit = 0
            $written = ''
            if (Test-Path $settingsFile) {
                try {
                    $text = Get-Content -Path $settingsFile -Raw -Encoding UTF8
                    $written = $text
                    $settings = $text | ConvertFrom-Json
                    if ($null -ne $settings.'editor.maxTokenizationFileSize') {
                        $limit = [double]$settings.'editor.maxTokenizationFileSize'
                    }
                } catch {
                    $limit = 0
                }
            }
            Write-Host "attempt ${attempt}: the limit of the size of a file is $limit"
            if ($limit -eq 1800000) { break }
            Start-Sleep -Seconds 1
        }
        # The file of the settings is in the report when the limit is not the
        # one that was asked for: the report then says what the editor wrote
        # down, and not only that the number was not there.
        $limitDetail = "the limit of the size of a file is $limit"
        if ($limit -ne 1800000 -and $written) {
            $limitDetail = "$limitDetail; the settings of the editor say: $written"
        }
        Check 'the limit of the size of a file is raised in the page' `
            ($limit -eq 1800000) `
            $limitDetail

        # Ctrl+W closes the tab of the settings: the document is in front
        # again, and the text of it has the colours of the highlighter. The
        # file is read again, and that takes a while: the picture is looked
        # at until the colours are there.
        Send-Chord @($VK_CONTROL) $VK_W

        $after = $null
        $coloredAfter = 0
        for ($attempt = 1; $attempt -le 15; $attempt++) {
            Start-Sleep -Seconds 2
            $shot = Save-Window $handle $shotAfter
            $textAfter = Get-TextRect $shot
            $coloredAfter = Count-Colored $shot.Bitmap $textAfter.Left $textAfter.Top $textAfter.Width $textAfter.Height
            Write-Host "attempt ${attempt}: $coloredAfter coloured pixels in the text"
            if ($null -ne $after) { $after.Bitmap.Dispose() }
            $after = $shot
            if ($coloredAfter -gt ($coloredBefore + 50)) { break }
        }
        Write-Host "saved $shotAfter"
        Check 'raising the limit in the page brings the colours back' `
            ($coloredAfter -gt ($coloredBefore + 50)) `
            "coloured pixels went from $coloredBefore to $coloredAfter"

        $textAfter = Get-TextRect $after
        $brightAfter = Count-Bright $after.Bitmap $textAfter.Left $textAfter.Top $textAfter.Width $textAfter.Height
        Check 'the document is in front again' ($brightAfter -ge 20) "the text of the document is there, $brightAfter bright pixels"

        $result = @{
            checks = $script:checks
            bigFile = @{ path = $big; bytes = $bytes; lines = $lines.Count }
            pixels = @{
                coloredBefore = $coloredBefore
                coloredAfter = $coloredAfter
                tabsBefore = $tabsBefore
                tabsAfter = $tabsAfter
                sideBefore = $sideBefore
                sideAfter = $sideAfter
                brightAfter = $brightAfter
            }
            shots = @($shotBefore, $shotPanel, $shotAfter)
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
