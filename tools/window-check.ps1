# The mouse messages are posted to the editor's window, so the check never
# takes the cursor away from whoever is using the machine. winit reads the
# position out of the message, so the editor sees the click where it was
# sent.
#
# Two things fight that:
#
# - The real mouse. If it is over the editor, its own messages arrive after
#   the posted ones and the editor follows the real cursor instead of the
#   message. So the cursor is moved out of the way first, and put back
#   afterwards.
# - The scale. The editor works in logical pixels and the screen has
#   physical ones, and a script that is not aware of the scale gets
#   coordinates in a third space. So the script asks the system how aware
#   it is, and turns every measurement into physical pixels.
#
# The find bar is checked in a second run of the editor, started with the
# search already open: the editor reads the modifier keys from the real
# keyboard state, and neither a posted key message nor a key that was
# injected at the system level can be relied on to open the bar.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root 'target\debug\mobius-editor.exe'
$logs = Join-Path $root '.dev-logs'
# The places of the parts of the window are read from the editor itself: the
# editor writes its layout into a file, and the check reads the numbers from
# there. A number that is written down twice is a number that goes wrong: the
# menu bar is thirty pixels tall in the editor and was nothing at all in the
# check, and the checks that measured the window by hand measured the wrong
# part of it.
#
# The one number that is not in that file is the height of a line of the
# text: twenty pixels at the usual size.
$LINE_HEIGHT = 20.0
. (Join-Path $PSScriptRoot 'window-layout.ps1')
# The settings of the person who runs the check are not the ones of the
# check: the theme the editor is drawn with has to be the one the check
# decides, or its colours are the ones of another theme. The folder is
# the one of this check, so that one check does not leave its settings
# behind for the next one.
$appData = Join-Path $logs ([System.IO.Path]::GetFileNameWithoutExtension($PSCommandPath))
$env:APPDATA = $appData
New-Item -ItemType Directory -Force -Path (Join-Path $appData 'CodeWeaver') | Out-Null

# The theme the check is drawn with. The colours the check looks for are the
# colours of this theme, and the screen shows them as they are.
[System.IO.File]::WriteAllText(
    (Join-Path $appData 'CodeWeaver\settings.json'),
    '{ "workbench.colorTheme": "CodeWeaver Dark" }',
    [Text.UTF8Encoding]::new($false))
$fixture = Join-Path $PSScriptRoot 'fixtures\sample.txt'
$sample = Join-Path $logs 'sample.txt'
$rustFixture = Join-Path $PSScriptRoot 'fixtures\sample.rs'
$rustSample = Join-Path $logs 'sample.rs'
$shot = Join-Path $logs 'window-check.png'
$findShot = Join-Path $logs 'window-check-find.png'
$syntaxShot = Join-Path $logs 'window-check-syntax.png'
$lspShot = Join-Path $logs 'window-check-lsp.png'
$completionShot = Join-Path $logs 'window-check-completion.png'
$report = Join-Path $logs 'window-check.json'
# The language server of the check is not a real one: it says that the
# first line of the file is wrong, so that the underline can be looked for
# without waiting for a real server to think about the file.
$fakeServer = Join-Path $root 'target\debug\fake-lsp-server.exe'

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
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
  [DllImport("user32.dll")] public static extern IntPtr GetThreadDpiAwarenessContext();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint from, uint to, bool attach);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();

  public delegate bool EnumProc(IntPtr h, IntPtr extra);
  public struct RECT { public int Left, Top, Right, Bottom; }
  public struct POINT { public int X, Y; }

  // The editor's window: the visible window of the process that has the
  // editor's title and a client area.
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

# The editor is aware of the scale; the script tries to be as well. When it
# is not, the system hands out coordinates in the space of the system scale,
# and every measurement has to be turned into physical pixels.
[Win32]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null
$awareness = [Win32]::GetThreadDpiAwarenessContext()
$scriptIsAware = ($awareness -eq [IntPtr](-4)) -or ($awareness -eq [IntPtr](-3))
Write-Output "the script is scale aware: $scriptIsAware"

$TOPMOST = [IntPtr](-1)
$SWP_SHOWWINDOW = 0x0040

# The flags of the mouse of Windows.
$MOUSEEVENTF_LEFTDOWN = 0x0002
$MOUSEEVENTF_LEFTUP = 0x0004

# Where the body sits inside the client area is read from the editor itself
# once it is on the screen: the body is where the text is, to the right of
# the bar of activities, the tree of files and the line numbers, and below
# the strip of tabs and the row that says where the file is.

# The colours the check looks for.
#
# The screen shows the colours of the theme as they are: what the theme says
# is what is on the screen, and the numbers below are the numbers of that
# colour. The theme is the one the check writes into the settings of the
# editor, so the colours do not depend on the theme of the person who runs
# the check.
$SELECTION_RGB = @(51, 84, 140)   # the selected text, editor.selectionBackground
$ACCENT_RGB = @(77, 148, 245)     # the accent of the bar of the find, focusBorder
$MATCH_RGB = @(148, 117, 28)      # the match that is found, editor.findMatchHighlightBackground
$KEYWORD_RGB = @(194, 92, 230)    # the keyword of the language, the keyword of the theme
$STRING_RGB = @(173, 209, 107)    # the text of a string, the string of the theme
$ERROR_RGB = @(191, 26, 26)       # the underline of a thing that is wrong, editorError.foreground
$COMPLETION_RGB = @(46, 77, 133)  # the row of the list of completions that is picked, list.activeSelectionBackground

# Writes down what the check looked at and what it found.
function Write-Report($checks) {
    New-Item -ItemType Directory -Force -Path $logs | Out-Null
    $failed = @($checks | Where-Object { -not $_.ok })
    @{
        version = '0.2.0'
        checks = $checks
        passed = $checks.Count - $failed.Count
        failed = $failed.Count
    } | ConvertTo-Json -Depth 6 | Set-Content -Path $report -Encoding UTF8
    Write-Host "the report is in $report"
}

if (-not (Test-Path $exe)) {
    $missing = "the editor is not built; run 'cargo build -p mobius-editor' first"
    Write-Output $missing
    Write-Report @(@{ name = 'the editor is built'; ok = $false; detail = $missing })
    exit 1
}
if (-not (Test-Path $fakeServer)) {
    # The check says what is missing, and it says it in the report as well: a
    # check that stops without a word says nothing about the editor, and the
    # person who reads the report cannot tell a fault of the editor from a
    # program that was never built.
    $missing = "the language server of the check is not built; run 'cargo build -p mobius-lsp --bin fake-lsp-server' first"
    Write-Output $missing
    Write-Report @(@{ name = 'the language server of the check is built'; ok = $false; detail = $missing })
    exit 1
}
# The check drives the editor that is on disk, so that one has to be the one
# the sources describe. `cargo test` does not build it: it only builds the
# test harness next to it.
#
# Only the crates the editor is made of are looked at: the examples and the
# tests of a crate are not part of the editor, and a change in one of them
# says nothing about the editor being out of date.
$editorCrates = @('app', 'platform', 'render', 'text', 'syntax', 'lsp', 'ui', 'workspace', 'editor-core', 'agent-acp', 'agent-ui')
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
# The file the editor writes its layout into. The layout of this run is the
# one that counts, so the file of the run before is thrown away.
$layoutFile = New-LayoutFile (Join-Path $logs 'layout.json')
$env:CODEWEAVER_LAYOUT_FILE = $layoutFile
# The fixture is read as UTF-8 on purpose: PowerShell reads a script without
# a byte order mark as ANSI, so the text must not travel through the script.
Copy-Item -Path $fixture -Destination $sample -Force
Copy-Item -Path $rustFixture -Destination $rustSample -Force

# The scale of the monitor the editor is on, and the way from the
# coordinates of the script to the physical pixels of the screen.
$script:Factor = 1.0
$script:Scale = 1.0

# The places of the window are in the pixels of the window, and the
# picture is in the pixels of the screen: the two are not the same on a
# screen that is scaled.
function To-Screen([double]$logical) {
    return [int]($logical * $script:Scale)
}

function To-Physical([double]$value) {
    if ($scriptIsAware) { return $value }
    return $value * $script:Factor
}

function Save-Window([IntPtr]$handle, [string]$path) {
    # A minimised window has no client area to draw into, and a window that
    # was never shown does not redraw. Restore it and give it a new size, so
    # the editor paints the frame the check is about.
    #
    # Something else on the machine now and then minimises the window a
    # moment after it appears, so the restore is retried: a check that fails
    # because the window was not on screen says nothing about the editor.
    $client = New-Object Win32+RECT
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        [Win32]::ShowWindow($handle, 9) | Out-Null
        Set-CheckWindow $handle 1201 751
        Start-Sleep -Seconds 2
        [Win32]::GetClientRect($handle, [ref]$client) | Out-Null
        if ($client.Right -gt 0 -and $client.Bottom -gt 0) { break }
        Write-Output "the window has no client area (attempt $($attempt + 1)), restoring it again"
    }
    if ($client.Right -le 0 -or $client.Bottom -le 0) {
        throw 'the editor window has no client area to capture'
    }

    # The picture holds the whole window, title bar and all, so the client
    # area starts a little way inside it. The check needs to know where.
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
        # Where the client area starts inside the picture. The difference
        # between the two is already in the pixels of the screen: the window
        # is per-monitor aware, and the calls come from a process that is
        # not, so the difference is the one the screen shows.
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

# Gives the editor the keyboard and the mouse.
#
# The drag of this check uses the real mouse, and the real mouse only goes
# to the window that is in front. A window that is behind another one gets
# the click of the mouse only when the mouse is pressed on it for the first
# time, and the click that starts the drag is then eaten by the window that
# was in front. The editor is therefore put in front before the drag, and
# the window that was in front is put back afterwards.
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
    # The message goes to the host and not to the output: the output is what
    # the caller takes as the result, and a message in it makes the result
    # an array instead of the window that was in front.
    Write-Host "the editor has the focus: $($now -eq $handle)"
    return $before
}

# Starts the editor and waits for its window.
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
    # Windows restores the window to wherever it was the last time, which
    # can be a monitor that is not connected any more. An off-screen window
    # has no client area to capture, and the real cursor would land on it
    # and fight with the posted messages, so put it on the primary screen
    # first.
    Set-CheckWindow $handle 1200 750
    Start-Sleep -Seconds 2

    # The real cursor must not be over the editor: its own messages arrive
    # after the posted ones, and the editor would follow the real cursor
    # instead of the message. A check that depends on the order of two
    # things is a check that fails now and then.
    #
    # The cursor is put out of the way again here: whoever is using the
    # machine may have moved it while the editor was starting.
    $window = New-Object Win32+RECT
    [Win32]::GetWindowRect($handle, [ref]$window) | Out-Null
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        [Win32]::SetCursorPos(10, 10) | Out-Null
        Start-Sleep -Milliseconds 300
        $where = New-Object Win32+POINT
        [Win32]::GetCursorPos([ref]$where) | Out-Null
        if ($where.X -ge $window.Left -and $where.X -lt $window.Right -and
            $where.Y -ge $window.Top -and $where.Y -lt $window.Bottom) {
            Write-Output "the cursor is still over the editor window ($($where.X),$($where.Y)), moving it again"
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

try {
    # The real cursor is moved out of the way, so that its own messages do
    # not fight with the posted ones. It goes back where it was afterwards.
    $cursor = New-Object Win32+POINT
    [Win32]::GetCursorPos([ref]$cursor) | Out-Null
    [Win32]::SetCursorPos(10, 10) | Out-Null
    Start-Sleep -Milliseconds 300
    $moved = New-Object Win32+POINT
    [Win32]::GetCursorPos([ref]$moved) | Out-Null
    Write-Output "the cursor was moved to $($moved.X),$($moved.Y)"

    # The first run: the editor on its own.
    $editor = Start-Editor @($sample)
    $handle = $editor.Handle
    $places = Get-Places (Get-WindowLayout $layoutFile)
    try {
        Write-Output "editor window: $handle, scale $($script:Factor)"

        # The find bar floats over the top right corner of the body of the
        # editor, between the text and the map of the document. What it puts
        # there is a thin line of colour under the top of the search field.
        #
        # The line is looked for in that corner and not in the whole body:
        # the caret of the document is drawn in the same colour, and it is at
        # the left of the body. A band that is too wide would find the caret
        # and call it a find bar.
        $findRight = if ($places.MinimapWidth -gt 0) { $places.MinimapLeft } else { $places.ClientWidth }
        $findLeftX = [Math]::Max($places.TextLeft, $findRight - 500.0)
        $findTopY = $places.TextTop
        $findWidthX = $findRight - $findLeftX
        $findHeightY = 40.0

        # Drag over the third line of the document: the selection should show
        # up. The line is far enough from the find bar, which sits in the
        # top right corner, so the two do not cover each other.
        #
        # The **real** mouse is used, and not messages posted to the window:
        # a message that is posted says where the mouse is, and the editor
        # follows the mouse that is really there. The mouse of the machine
        # is put out of the way afterwards, so that the checks that come
        # after this one are not a race with it.
        #
        # The drag is tried a few times: the mouse of a machine that nobody
        # is sitting at does not always land where it is told to. A check
        # that fails now and then says more about the machine than about the
        # editor.
        # The window that was in front before the drag goes back in front
        # when the check is done.
        $previous = [IntPtr]::Zero
        $selected = 0
        for ($attempt = 1; $attempt -le 4; $attempt++) {
            # The editor has to be the window in front: the real mouse only
            # drags in the window that is in front.
            $was = Focus-Editor $handle
            if ($previous -eq [IntPtr]::Zero) { $previous = $was }
            $dragLine = 2
            $from = New-Object Win32+POINT
            $from.X = [int](To-Screen $places.TextLeft)
            $from.Y = [int](To-Screen ($places.TextTop + $LINE_HEIGHT * $dragLine))
            [Win32]::ClientToScreen($handle, [ref]$from) | Out-Null
            $to = New-Object Win32+POINT
            $to.X = [int](To-Screen ($places.TextLeft + 200))
            $to.Y = $from.Y
            [Win32]::ClientToScreen($handle, [ref]$to) | Out-Null

            [Win32]::SetCursorPos($from.X, $from.Y) | Out-Null
            Start-Sleep -Milliseconds 300
            [Win32]::mouse_event($MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 200
            foreach ($dx in 40, 90, 140, 200) {
                $x = [int]($from.X + (($to.X - $from.X) * $dx / 200))
                [Win32]::SetCursorPos($x, $from.Y) | Out-Null
                Start-Sleep -Milliseconds 150
            }
            [Win32]::mouse_event($MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
            Start-Sleep -Milliseconds 800
            [Win32]::SetCursorPos(10, 10) | Out-Null
            Start-Sleep -Milliseconds 300

            $shot_result = Save-Window $handle $shot
            Write-Output "print window: $($shot_result.Ok)"
            Write-Output "saved $shot"
            $picture = $shot_result.Bitmap
            $left = $shot_result.Left
            $top = $shot_result.Top

            # The selection is drawn in the colour of the selection, and
            # nowhere else in the editor, so the whole client area is scanned.
            $selected = Count-Color $picture $left $top $shot_result.Width $shot_result.Height $SELECTION_RGB 14
            Write-Output "selected pixels: $selected"
            if ($selected -ge 25) { break }
            $picture.Dispose()
            Write-Output "the selection was not drawn (attempt $attempt), trying again"
        }
        if ($selected -lt 25) {
            throw 'the selection was not drawn'
        }
        Write-Output 'the selection is drawn'

        $findLeft = $left + [int](To-Screen $findLeftX)
        $findTop = $top + [int](To-Screen $findTopY)
        $findWidth = [int](To-Screen $findWidthX)
        $findHeight = [int](To-Screen $findHeightY)
        $accentBefore = Count-Color $picture $findLeft $findTop $findWidth $findHeight $ACCENT_RGB 14
        Write-Output "accent pixels where the find bar will be: $accentBefore"
        if ($accentBefore -gt 5) {
            throw 'the find bar region is not empty before the find bar is opened'
        }

        # Without a search, no match is highlighted.
        $matchedBefore = Count-Color $picture $left $top $shot_result.Width $shot_result.Height $MATCH_RGB 16
        Write-Output "highlighted match pixels: $matchedBefore"
        if ($matchedBefore -gt 5) {
            throw 'the body shows matches before the search was made'
        }
        $picture.Dispose()
    }
    finally {
        # The window that was in front before the drag goes back in front.
        if ($previous -ne [IntPtr]::Zero) { [Win32]::SetForegroundWindow($previous) | Out-Null }
        Stop-Process -Id $editor.Process.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
    }

    # The second run: the editor with a search already open.
    $editor = Start-Editor @($sample, '--find', 'fox')
    $handle = $editor.Handle
    $places = Get-Places (Get-WindowLayout $layoutFile)
    try {
        $find_result = Save-Window $handle $findShot
        Write-Output "print window: $($find_result.Ok)"
        Write-Output "saved $findShot"
        $findPicture = $find_result.Bitmap
        $left = $find_result.Left
        $top = $find_result.Top

        $findRight = if ($places.MinimapWidth -gt 0) { $places.MinimapLeft } else { $places.ClientWidth }
        $findLeftX = [Math]::Max($places.TextLeft, $findRight - 500.0)
        $findTopY = $places.TextTop
        $findWidthX = $findRight - $findLeftX
        $findHeightY = 40.0

        $findLeft = $left + [int](To-Screen $findLeftX)
        $findTop = $top + [int](To-Screen $findTopY)
        $findWidth = [int](To-Screen $findWidthX)
        $findHeight = [int](To-Screen $findHeightY)
        $accent = Count-Color $findPicture $findLeft $findTop $findWidth $findHeight $ACCENT_RGB 14
        Write-Output "accent pixels in the find bar: $accent"
        if ($accent -lt 40) {
            throw 'the find bar was not drawn'
        }
        Write-Output 'the find bar is drawn'

        # The match "fox" is on the first line of the document.
        $matched = Count-Color $findPicture $left $top $find_result.Width $find_result.Height $MATCH_RGB 16
        Write-Output "highlighted match pixels: $matched"
        if ($matched -lt 20) {
            throw 'the match was not highlighted'
        }
        Write-Output 'the match is highlighted'

        # Without a drag, no selection is drawn: the colour of the selection
        # belongs to the drag of the first run only.
        $selected = Count-Color $findPicture $left $top $find_result.Width $find_result.Height $SELECTION_RGB 14
        Write-Output "selected pixels: $selected"
        if ($selected -gt 5) {
            throw 'a selection is drawn without a drag'
        }
        $findPicture.Dispose()
    }
    finally {
        Stop-Process -Id $editor.Process.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
    }

    # The third run: the editor on a file that has a language. The keywords
    # and the strings of the file are drawn in their own colours.
    $editor = Start-Editor @($rustSample)
    $handle = $editor.Handle
    try {
        $syntax_result = Save-Window $handle $syntaxShot
        Write-Output "print window: $($syntax_result.Ok)"
        Write-Output "saved $syntaxShot"
        $syntaxPicture = $syntax_result.Bitmap
        $left = $syntax_result.Left
        $top = $syntax_result.Top

        # The keywords of the file are drawn in the colour of a keyword, and
        # the text of a string in the colour of a string. Nothing else in the
        # window is drawn in those colours.
        $keywords = Count-Color $syntaxPicture $left $top $syntax_result.Width $syntax_result.Height $KEYWORD_RGB 22
        Write-Output "keyword pixels: $keywords"
        if ($keywords -lt 8) {
            throw 'the keywords were not highlighted'
        }
        Write-Output 'the keywords are highlighted'

        $strings = Count-Color $syntaxPicture $left $top $syntax_result.Width $syntax_result.Height $STRING_RGB 22
        Write-Output "string pixels: $strings"
        if ($strings -lt 8) {
            throw 'the strings were not highlighted'
        }
        Write-Output 'the strings are highlighted'
        $syntaxPicture.Dispose()
    }
    finally {
        Stop-Process -Id $editor.Process.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
    }

    # The fourth run: the editor with a language server. The server says
    # that the first line of the file is wrong, and the thing it found wrong
    # is underlined.
    $editor = Start-Editor @($rustSample, '--lsp', ('"{0}"' -f $fakeServer))
    $handle = $editor.Handle
    try {
        # The server has to say hello, be told about the file and answer
        # before the underline is there, so the window is looked at a few
        # times before the check gives up.
        $underlined = 0
        for ($attempt = 1; $attempt -le 8; $attempt++) {
            Start-Sleep -Milliseconds 800
            $lspResult = Save-Window $handle $lspShot
            $underlined = Count-Color $lspResult.Bitmap $lspResult.Left $lspResult.Top $lspResult.Width $lspResult.Height $ERROR_RGB 22
            if ($underlined -ge 10) { break }
            $lspResult.Bitmap.Dispose()
        }
        Write-Output "error underline pixels: $underlined"
        if ($underlined -lt 10) {
            throw 'the thing the language server found wrong was not underlined'
        }
        Write-Output 'the diagnostics of the language server are shown'
        $lspResult.Bitmap.Dispose()
    }
    finally {
        Stop-Process -Id $editor.Process.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
    }

    # The fifth run: the same server, but the editor asks it what could come
    # next, and the list of answers is shown under the caret.
    $editor = Start-Editor @($rustSample, '--lsp', ('"{0}"' -f $fakeServer), '--complete')
    $handle = $editor.Handle
    try {
        # The server has to answer before the list is there.
        $listed = 0
        for ($attempt = 1; $attempt -le 8; $attempt++) {
            Start-Sleep -Milliseconds 800
            $listResult = Save-Window $handle $completionShot
            $listed = Count-Color $listResult.Bitmap $listResult.Left $listResult.Top $listResult.Width $listResult.Height $COMPLETION_RGB 12
            if ($listed -ge 100) { break }
            $listResult.Bitmap.Dispose()
        }
        Write-Output "completion list pixels: $listed"
        if ($listed -lt 100) {
            throw 'the list of completions was not shown'
        }
        Write-Output 'the list of completions is shown'
        $listResult.Bitmap.Dispose()
    }
    finally {
        Stop-Process -Id $editor.Process.Id -Force -ErrorAction SilentlyContinue
        Start-Sleep -Milliseconds 400
    }

    # Everything the check looked for was there. The report says what it
    # looked at, so that a reader of the report does not have to read the log
    # of the check to know what the check did.
    Write-Report @(
        @{ name = 'the selection is drawn'; ok = $true; detail = 'the drag over the third line of the document drew the selection' }
        @{ name = 'the find bar is drawn'; ok = $true; detail = 'the find bar was drawn with a line of accent colour under its field' }
        @{ name = 'the match is highlighted'; ok = $true; detail = 'the match of the search was highlighted in the document' }
        @{ name = 'the keywords and the strings are highlighted'; ok = $true; detail = 'the keywords and the strings of the file were drawn in their own colours' }
        @{ name = 'the diagnostics of the language server are shown'; ok = $true; detail = 'the thing the language server found wrong was underlined' }
        @{ name = 'the list of completions is shown'; ok = $true; detail = 'the list of the completions was drawn under the caret' }
    )
}
finally {
    Get-Process -Name mobius-editor -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep -Milliseconds 400
    # The cursor goes back where it was.
    [Win32]::SetCursorPos($cursor.X, $cursor.Y) | Out-Null
    $errors = Get-Content (Join-Path $logs 'app-err.log') -Raw -ErrorAction SilentlyContinue
    if ($errors) { Write-Output '--- app stderr ---'; Write-Output $errors }
}
