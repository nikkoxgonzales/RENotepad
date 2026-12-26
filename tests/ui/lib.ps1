# Shared helpers for the focus-free UI scripts: find windows by process and
# class, drive them with window messages, capture them without activating.
# Dot-source it: . "$PSScriptRoot\lib.ps1"

# The app under test keeps its settings and recent files in a test key
# (RENOTEPAD_KEY), never in HKCU\Software\RENotepad. Its first-start import of
# Notepad's recent files reads a list that does not exist (RENOTEPAD_PINS_FROM).
# A script that needs a list of its own sets RENOTEPAD_PINS_FROM again.
# RENOTEPAD_TEST_KEY names another test key, so two runs do not share one.
$env:RENOTEPAD_KEY = if ($env:RENOTEPAD_TEST_KEY) { $env:RENOTEPAD_TEST_KEY } else { 'Software\RENotepad.Test' }
$TestKey = "HKCU:\$env:RENOTEPAD_KEY"
$env:RENOTEPAD_PINS_FROM = 'RENotepad.Test.NoSuchList'
Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue

Add-Type -AssemblyName System.Drawing
# Real pixels, also on a display with a scale of 125 %: without this Windows gives
# PowerShell scaled sizes, and the app, DWM and PrintWindow use real ones.
Add-Type -Name Dpi -Namespace Lib -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c); [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h); [DllImport("user32.dll")] public static extern uint GetDpiForSystem();'
[Lib.Dpi]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null # PER_MONITOR_AWARE_V2
Add-Type @'
using System; using System.Text; using System.Runtime.InteropServices;
public static class Q {
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, StringBuilder l);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, int[] l);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool EnumWindows(P cb, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumChildWindows(IntPtr parent, P cb, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint f);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, int[] r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, int[] r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
  [DllImport("user32.dll")] public static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern IntPtr SetWindowLongPtrW(IntPtr h, int i, IntPtr v);
  [DllImport("user32.dll")] public static extern bool SetLayeredWindowAttributes(IntPtr h, uint key, byte alpha, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint cmd);
  [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr h, uint attr, int[] r, int size);
  [DllImport("user32.dll")] public static extern bool IsWindowEnabled(IntPtr h);
  public delegate bool P(IntPtr h, IntPtr l);
  static string Cls(IntPtr h) { var c = new StringBuilder(64); GetClassNameW(h, c, 64); return c.ToString(); }
  public static IntPtr Top(uint pid, string cls, string title) {
    IntPtr f = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      var t = new StringBuilder(256); GetWindowTextW(h, t, 256);
      if (p == pid && Cls(h) == cls && (title == null || t.ToString() == title)) { f = h; return false; } return true; }, IntPtr.Zero);
    return f;
  }
  /// A top-level window of class `cls` owned by `owner` (dialogs over dialogs).
  public static IntPtr Owned(uint pid, string cls, IntPtr owner) {
    IntPtr f = IntPtr.Zero;
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p);
      if (p == pid && Cls(h) == cls && GetWindow(h, 4) == owner) { f = h; return false; } return true; }, IntPtr.Zero); // GW_OWNER
    return f;
  }
  /// The active tab's editor: the one visible Edit child of the main window.
  public static IntPtr VisibleEdit(IntPtr main) {
    IntPtr f = IntPtr.Zero;
    // WS_VISIBLE on the edit itself: IsWindowVisible is false while the main window is hidden.
    EnumChildWindows(main, (h, l) => { if (Cls(h) == "Edit" && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0) { f = h; return false; } return true; }, IntPtr.Zero);
    return f;
  }
  public static int CountEdits(IntPtr main) {
    int n = 0;
    EnumChildWindows(main, (h, l) => { if (Cls(h) == "Edit") n++; return true; }, IntPtr.Zero);
    return n;
  }
}
'@
Add-Type @'
using System; using System.Diagnostics; using System.Runtime.InteropServices; using System.Threading;
public static class Quiet {
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] static extern bool QueryProcessCycleTime(IntPtr p, out ulong c);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr l, uint f, uint ms, out IntPtr r);
  static bool Still(IntPtr p, int ms) { ulong a, b; QueryProcessCycleTime(p, out a); Thread.Sleep(ms); QueryProcessCycleTime(p, out b); return a == b; }
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
  /// Until the thread of the window took each message that was posted before this call. A
  /// sent message overtakes the posted ones, so this posts one with an effect that shows:
  /// WM_SETHOTKEY with a key that no keyboard has (0xE8). An app that gets no CPU does not
  /// look idle here.
  static void Took(IntPtr h) {
    h = GetAncestor(h, 2); IntPtr r; var t = Stopwatch.StartNew();
    PostMessageW(h, 0x32, (IntPtr)0xE8, IntPtr.Zero);
    while (IsWindow(h)) {
      if (SendMessageTimeoutW(h, 0x33, IntPtr.Zero, IntPtr.Zero, 0, 2000, out r) != IntPtr.Zero && ((long)r & 0xFF) == 0xE8) { SendMessageTimeoutW(h, 0x32, IntPtr.Zero, IntPtr.Zero, 0, 2000, out r); return; }
      if (t.ElapsedMilliseconds > 20000) throw new Exception("The app takes no message for 20 s.");
      Thread.Sleep(5);
    }
  }
  /// Until the app of a window did what it got: it took all posted messages, no thread of
  /// it runs, and the same once more, for what the first messages posted. The rest at most
  /// "most" ms.
  public static void Wait(IntPtr h, int most) {
    uint pid; GetWindowThreadProcessId(h, out pid); IntPtr p = pid == 0 ? IntPtr.Zero : OpenProcess(0x1000, false, pid);
    if (p == IntPtr.Zero) { Thread.Sleep(50); return; } // the window is gone
    Took(h); var t = Stopwatch.StartNew();
    while (t.ElapsedMilliseconds < most) if (Still(p, 25)) {
      Took(h);
      Thread.Sleep(10); // the thread goes back to sleep after its answer
      if (Still(p, 20)) break;
    }
    CloseHandle(p);
  }
}
'@
# Wait until the app did all that it got, and not for a fixed time. It does not wait for
# a timer of the app (autosave, a preview that follows the typing): sleep for those.
function Quiet($h, $most = 3000) { [Quiet]::Wait($h, $most) }
# Settings > Language: the menu command of each language.
$Langs = [ordered]@{ 'en' = 78; 'zh-cn' = 79; 'ja' = 172; 'de' = 173; 'es' = 174; 'pt-br' = 175; 'ar' = 181 }
$WM_COMMAND = 0x111
$WM_CLOSE = 0x10

function Wait-Top($pid_, $cls, $title) {
  for ($i = 0; $i -lt 500; $i++) {
    $h = [Q]::Top($pid_, $cls, $(if ($title) { $title } else { [NullString]::Value }))
    if ($h -ne [IntPtr]::Zero) { return $h }
    Start-Sleep -Milliseconds 20
  }
  [IntPtr]::Zero
}
function Sel($e) {
  $a = [Runtime.InteropServices.Marshal]::AllocHGlobal(8); [Q]::SendMessageW($e, 0xB0, $a, [IntPtr]::Add($a, 4)) | Out-Null
  $r = "$([Runtime.InteropServices.Marshal]::ReadInt32($a))-$([Runtime.InteropServices.Marshal]::ReadInt32($a, 4))"
  [Runtime.InteropServices.Marshal]::FreeHGlobal($a); $r
}
function Text($e) {
  $n = [int][Q]::SendMessageW($e, 0x0E, [IntPtr]::Zero, [IntPtr]::Zero); $sb = New-Object Text.StringBuilder ($n + 1)
  [Q]::SendMessageW($e, 0x0D, [IntPtr]($n + 1), $sb) | Out-Null; $sb.ToString()
}
function Title($h) { $sb = New-Object Text.StringBuilder 256; [Q]::GetWindowTextW($h, $sb, 256) | Out-Null; $sb.ToString() }
function Cmd($h, $id) { [Q]::PostMessageW($h, $WM_COMMAND, [IntPtr]$id, [IntPtr]::Zero) | Out-Null; Quiet $h }
# The middle of a toolbar button as a mouse lParam, asked from the app (WM_CHROME_TIP),
# so a new button does not move the click. 0: it does not show. $k is its place in
# TIP_BUTTONS (src/app/mod.rs), for example 4 Preview, 7 Pin.
Add-Type -Name Atoms -Namespace Lib -MemberDefinition '[DllImport("kernel32.dll")] public static extern ushort GlobalDeleteAtom(ushort a);'
function Button-At($main, $k) {
  $r = [Q]::SendMessageW($main, 0x8000 + 62, [IntPtr]$k, [IntPtr]::Zero).ToInt64()
  if ($r -eq 0) { return [IntPtr]::Zero }
  [Lib.Atoms]::GlobalDeleteAtom([uint16]($r -band 0xFFFF)) | Out-Null # the tooltip text
  [IntPtr]((($r -shr 32) -band 0xFFFF) -shl 16 -bor (($r -shr 16) -band 0xFFFF))
}
# Wait for the next frames of the desktop. A glide of the app takes one step at each
# frame: about 8 ms, and about 260 ms while the display is off.
Add-Type -Name Dwm -Namespace Lib -MemberDefinition '[DllImport("dwmapi.dll")] public static extern int DwmFlush();'
function Frames($n) { for ($i = 0; $i -lt $n; $i++) { [Lib.Dwm]::DwmFlush() | Out-Null } }
# Type as if by keyboard: replaces the selection and marks the document modified.
function Type-Text($e, $s) { [Q]::SendMessageW($e, 0xC2, [IntPtr]1, $s) | Out-Null; Start-Sleep -Milliseconds 150 }
function Check($name, $got, $want) {
  if ("$got" -eq "$want") { "PASS $name" } else { "FAIL $name : got [$got] want [$want]"; $script:failed = $true }
}
# Show the window so DWM renders it for PrintWindow, without the user ever
# noticing: 1/255 opaque, click-through, no taskbar button, never activated.
# (Off-screen doesn't work: DWM skips windows outside every monitor.)
function Show-Ghost($h, $w = 952, $hgt = 607) {
  $ex = [Q]::GetWindowLongPtrW($h, -20).ToInt64() -bor 0x80000 -bor 0x20 -bor 0x80 # LAYERED | TRANSPARENT | TOOLWINDOW
  [Q]::SetWindowLongPtrW($h, -20, [IntPtr]$ex) | Out-Null
  [Q]::SetLayeredWindowAttributes($h, 0, 1, 2) | Out-Null # LWA_ALPHA
  $s = [Lib.Dpi]::GetDpiForWindow($h) / 96.0 # the size is the one at 100 %
  [Q]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, [int]($w * $s), [int]($hgt * $s), 0x0040 -bor 0x0010 -bor 0x0004) | Out-Null # SHOWWINDOW|NOACTIVATE|NOZORDER
  Quiet $h; Frames 2
}
# Crop a Snap of $h to what's visible on screen (drops the invisible resize borders).
function Crop-ToFrame($h, $png) {
  $w = New-Object int[] 4; $f = New-Object int[] 4
  [Q]::GetWindowRect($h, $w) | Out-Null; [Q]::DwmGetWindowAttribute($h, 9, $f, 16) | Out-Null # DWMWA_EXTENDED_FRAME_BOUNDS
  $src = [Drawing.Bitmap]::FromFile($png)
  $rect = New-Object Drawing.Rectangle ($f[0] - $w[0]), ($f[1] - $w[1]), ($f[2] - $f[0]), ($f[3] - $f[1])
  $out = $src.Clone($rect, $src.PixelFormat); $src.Dispose()
  $out.Save($png); $out.Dispose()
}
function Snap($h, $out) {
  $r = New-Object int[] 4; [Q]::GetWindowRect($h, $r) | Out-Null
  $bmp = New-Object Drawing.Bitmap ($r[2] - $r[0]), ($r[3] - $r[1]); $g = [Drawing.Graphics]::FromImage($bmp); $dc = $g.GetHdc()
  [Q]::PrintWindow($h, $dc, 2) | Out-Null # PW_RENDERFULLCONTENT
  $g.ReleaseHdc($dc); $bmp.Save($out); $g.Dispose(); $bmp.Dispose()
}
# Delete a folder of a script. An app that just ended can hold its folder for a moment,
# and then the folder stayed in %TEMP%: try for up to 3 s.
function Remove-Dir { foreach ($d in $args) { for ($i = 0; $i -lt 30 -and (Test-Path -LiteralPath $d); $i++) { Remove-Item -LiteralPath $d -Recurse -Force -ErrorAction SilentlyContinue; if (Test-Path -LiteralPath $d) { Start-Sleep -Milliseconds 100 } } } }
