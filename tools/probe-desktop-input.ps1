# Does this machine have a desktop that answers the mouse and the keyboard?
#
# The window-level checks drive the editor with the mouse and the keyboard.
# On a machine whose agent runs as a service (a CI runner) there is no
# desktop that somebody is sitting at, and the clicks land nowhere. A check
# that fails there is not a fault of the editor, and the runner has to be able
# to say so with evidence instead of guessing.
#
# The probe opens a window of its own and tries to reach it:
#
# 1. The window is put in front. If it cannot be put in front, the session
#    has no foreground window to give.
# 2. The mouse is moved over it and clicked. If the window does not see the
#    click, the mouse does not reach the windows of this session.
# 3. A key is pressed. If the window does not see the character, the keyboard
#    does not reach the windows of this session.
#
# The answer is written into .dev-logs\desktop-input.json, and the runner of
# the regression reads it: a check that needs a device this machine does not
# have is "not verified", not "failed".
#
# The script is written without a byte order mark on purpose: it has no
# Chinese in it, and a script with Chinese in it has to have one, or Windows
# PowerShell reads it as something else.

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$logs = Join-Path $root '.dev-logs'
New-Item -ItemType Directory -Force -Path $logs | Out-Null
$report = Join-Path $logs 'desktop-input.json'

$sig = @'
using System;
using System.Runtime.InteropServices;

public class Desk {
  public delegate IntPtr WndProc(IntPtr h, uint msg, IntPtr w, IntPtr l);

  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  public struct WNDCLASS {
    public uint style;
    public IntPtr lpfnWndProc;
    public int cbClsExtra;
    public int cbWndExtra;
    public IntPtr hInstance;
    public IntPtr hIcon;
    public IntPtr hCursor;
    public IntPtr hbrBackground;
    [MarshalAs(UnmanagedType.LPWStr)] public string lpszMenuName;
    [MarshalAs(UnmanagedType.LPWStr)] public string lpszClassName;
  }

  [StructLayout(LayoutKind.Sequential)]
  public struct RECT { public int Left, Top, Right, Bottom; }

  [StructLayout(LayoutKind.Sequential)]
  public struct POINT { public int X, Y; }

  [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
  public static extern ushort RegisterClass(ref WNDCLASS c);
  [DllImport("user32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
  public static extern IntPtr CreateWindowEx(uint ex, string cls, string title, uint style,
    int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr inst, IntPtr param);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, UIntPtr extra);
  [DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
  [DllImport("user32.dll")] public static extern bool DestroyWindow(IntPtr h);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  public static extern IntPtr DefWindowProc(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] public static extern IntPtr GetModuleHandle(IntPtr name);

  [StructLayout(LayoutKind.Sequential)]
  public struct MSG {
    public IntPtr hwnd;
    public uint message;
    public UIntPtr wParam;
    public IntPtr lParam;
    public uint time;
    public POINT pt;
    public uint lPrivate;
  }

  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  private static extern bool PeekMessage(out MSG msg, IntPtr hwnd, uint min, uint max, uint remove);
  [DllImport("user32.dll")] private static extern bool TranslateMessage(ref MSG msg);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)]
  private static extern IntPtr DispatchMessage(ref MSG msg);

  public static void PumpMessages() {
    MSG msg;
    while (PeekMessage(out msg, IntPtr.Zero, 0, 0, 1)) {
      TranslateMessage(ref msg);
      DispatchMessage(ref msg);
    }
  }

  // The window procedure has to stay alive: a delegate that is collected
  // while the window is still there takes the window down with it.
  public static WndProc Keep = Proc;

  public static bool Clicked;
  public static bool Typed;

  public static IntPtr Proc(IntPtr h, uint msg, IntPtr w, IntPtr l) {
    if (msg == 0x0201) { Clicked = true; return IntPtr.Zero; }  // WM_LBUTTONDOWN
    if (msg == 0x0102) { Typed = true; return IntPtr.Zero; }    // WM_CHAR
    return DefWindowProc(h, msg, w, l);
  }
}
'@
Add-Type -TypeDefinition $sig

$MOUSEEVENTF_LEFTDOWN = 0x0002
$MOUSEEVENTF_LEFTUP = 0x0004
$KEYEVENTF_KEYUP = 0x0002
$SW_SHOW = 5

$instance = [Desk]::GetModuleHandle([IntPtr]::Zero)
$class = New-Object Desk+WNDCLASS
$class.style = 0x0003          # CS_HREDRAW | CS_VREDRAW
# The window procedure is a delegate, and the class wants the address of the
# function behind it. Handing the delegate over directly does not convert,
# and the probe dies before it has asked anything.
$class.lpfnWndProc = [System.Runtime.InteropServices.Marshal]::GetFunctionPointerForDelegate([Desk]::Keep)
$class.hInstance = $instance
$class.hbrBackground = [IntPtr](16 + 1)   # COLOR_BTNFACE + 1
$class.lpszClassName = 'CodeWeaverDeskProbe'
if ([Desk]::RegisterClass([ref]$class) -eq 0) {
    $code = [System.Runtime.InteropServices.Marshal]::GetLastWin32Error()
    throw "the probe window class could not be registered (Win32 error $code)"
}

$window = [Desk]::CreateWindowEx(
    0,
    'CodeWeaverDeskProbe',
    'CodeWeaver desk probe',
    0x00CF0000,        # WS_OVERLAPPEDWINDOW
    100, 100, 400, 300,
    [IntPtr]::Zero, [IntPtr]::Zero, $instance, [IntPtr]::Zero)
if ($window -eq [IntPtr]::Zero) {
    $code = [System.Runtime.InteropServices.Marshal]::GetLastWin32Error()
    throw "the probe window could not be made (Win32 error $code)"
}
[Desk]::ShowWindow($window, $SW_SHOW) | Out-Null
Start-Sleep -Milliseconds 800
[Desk]::BringWindowToTop($window) | Out-Null
[Desk]::SetForegroundWindow($window) | Out-Null
Start-Sleep -Milliseconds 800

$inFront = [Desk]::GetForegroundWindow() -eq $window
Write-Output "the probe window is in front: $inFront"

# Where the pointer was: it goes back there at the end. The pointer of the
# person who runs the probe belongs to them.
$before = New-Object Desk+POINT
[Desk]::GetCursorPos([ref]$before) | Out-Null

# The middle of the window, in the pixels of the screen.
$where = New-Object Desk+POINT
$where.X = 200
$where.Y = 150
[Desk]::ClientToScreen($window, [ref]$where) | Out-Null

[Desk]::SetCursorPos($where.X, $where.Y) | Out-Null
Start-Sleep -Milliseconds 400
[Desk]::mouse_event($MOUSEEVENTF_LEFTDOWN, 0, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 120
[Desk]::mouse_event($MOUSEEVENTF_LEFTUP, 0, 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 800
[Desk]::PumpMessages()
$mouse = [Desk]::Clicked
Write-Output "the mouse reaches the window: $mouse"

[Desk]::keybd_event([byte][char]'A', 0, 0, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 120
[Desk]::keybd_event([byte][char]'A', 0, $KEYEVENTF_KEYUP, [UIntPtr]::Zero)
Start-Sleep -Milliseconds 800
[Desk]::PumpMessages()
$keyboard = [Desk]::Typed
Write-Output "the keyboard reaches the window: $keyboard"

[Desk]::DestroyWindow($window) | Out-Null
[Desk]::SetCursorPos($before.X, $before.Y) | Out-Null

@{ interactive = [Environment]::UserInteractive
    inFront = $inFront
    mouse = $mouse
    keyboard = $keyboard } |
    ConvertTo-Json -Depth 3 | Set-Content -Path $report -Encoding UTF8
Write-Output "the answer is in $report"
