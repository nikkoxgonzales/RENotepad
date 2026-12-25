# Issue #147: code that is copied from the Markdown preview is the code of the
# file: no padding, no added line and no line break at the end, by every way to
# copy (Edit > Copy, Ctrl+C, Ctrl+Insert, the menu of a split pane).
# Runs on a window station of its own, which has its own clipboard: the
# clipboard and the screen of the user stay as they are.
# Usage: pwsh tests/ui/copy_code.ps1 [-Exe target\release\RENotepad.exe]
# -Show prints what each copy gives and checks nothing.
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [switch]$Show)
if (-not $env:RENOTEPAD_STATION) {
  Add-Type @'
using System; using System.Diagnostics; using System.Runtime.InteropServices;
public static class Station {
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)] struct SI { public int cb; public string r, desktop, title; public int x, y, cx, cy, xc, yc, fill, flags; public short show, r2; public IntPtr r3, i, o, e; }
  [StructLayout(LayoutKind.Sequential)] struct PI { public IntPtr p, t; public int pid, tid; }
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr CreateWindowStationW(string n, uint f, uint a, IntPtr s);
  [DllImport("user32.dll")] static extern IntPtr GetProcessWindowStation();
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool GetUserObjectInformationW(IntPtr h, int i, System.Text.StringBuilder s, int n, out int need);
  [DllImport("user32.dll", SetLastError=true)] static extern bool SetProcessWindowStation(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr CreateDesktopW(string n, IntPtr d, IntPtr m, uint f, uint a, IntPtr s);
  [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)] static extern bool CreateProcessW(string a, string c, IntPtr p, IntPtr t, bool i, uint f, IntPtr e, string d, ref SI s, out PI o);
  public static int Start(string desk, string cmd) {
    // Without a name: a name of its own needs an administrator.
    IntPtr old = GetProcessWindowStation(), st = CreateWindowStationW(null, 0, 0x37F, IntPtr.Zero); int need;
    var name = new System.Text.StringBuilder(256);
    if (st == IntPtr.Zero || !GetUserObjectInformationW(st, 2, name, 512, out need)) throw new System.ComponentModel.Win32Exception();
    if (st == IntPtr.Zero || !SetProcessWindowStation(st)) throw new System.ComponentModel.Win32Exception();
    try { if (CreateDesktopW(desk, IntPtr.Zero, IntPtr.Zero, 0, 0x1FF, IntPtr.Zero) == IntPtr.Zero) throw new System.ComponentModel.Win32Exception(); }
    finally { SetProcessWindowStation(old); }
    var si = new SI { desktop = name + "\\" + desk }; si.cb = Marshal.SizeOf(si); PI pi;
    if (!CreateProcessW(null, cmd, IntPtr.Zero, IntPtr.Zero, false, 0x08000000, IntPtr.Zero, null, ref si, out pi)) throw new System.ComponentModel.Win32Exception();
    return pi.pid;
  }
}
'@
  $log = [IO.Path]::GetTempFileName(); $env:RENOTEPAD_STATION = 1
  $line = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; `$PSStyle.OutputRendering = 'PlainText'; & '$PSCommandPath' -Exe '$((Resolve-Path $Exe).Path)' $(if ($Show) { '-Show' }) *> '$log'; exit `$LASTEXITCODE"
  try {
    $child = Get-Process -Id ([Station]::Start("RENotepadCopy$PID", "$([char]34)$((Get-Process -Id $PID).Path)$([char]34) -NoProfile -EncodedCommand $([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($line)))"))
    $null = $child.Handle; $child.WaitForExit(); Get-Content $log
  } finally { Remove-Item Env:RENOTEPAD_STATION; Remove-Item $log -ErrorAction SilentlyContinue }
  exit $child.ExitCode
}
$env:RENOTEPAD_TEST_KEY = "Software\RENotepad.Test.Copy$PID"
. "$PSScriptRoot\app_lib.ps1"
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Clip {
  [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr h);
  [DllImport("user32.dll")] static extern bool CloseClipboard();
  [DllImport("user32.dll")] static extern bool EmptyClipboard();
  [DllImport("user32.dll")] static extern IntPtr GetClipboardData(uint f);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern uint RegisterClipboardFormatW(string s);
  [DllImport("user32.dll")] static extern bool IsClipboardFormatAvailable(uint f);
  [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr h);
  [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr h);
  static void Open() { for (int i = 0; i < 40 && !OpenClipboard(IntPtr.Zero); i++) System.Threading.Thread.Sleep(50); }
  public static void Clear() { Open(); EmptyClipboard(); CloseClipboard(); }
  public static bool Rtf() { return IsClipboardFormatAvailable(RegisterClipboardFormatW("Rich Text Format")); }
  public static string Text() { Open(); try { var h = GetClipboardData(13); if (h == IntPtr.Zero) return null; var s = Marshal.PtrToStringUni(GlobalLock(h)); GlobalUnlock(h); return s; } finally { CloseClipboard(); } }
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
  [DllImport("user32.dll")] static extern bool GetKeyboardState(byte[] k);
  [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] k);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  // Ctrl + a key as messages: the key state of the app's own thread, no real key.
  public static void Ctrl(IntPtr h, int vk) {
    uint me = GetCurrentThreadId(), app = GetWindowThreadProcessId(h, IntPtr.Zero); var k = new byte[256];
    AttachThreadInput(me, app, true); GetKeyboardState(k); k[0x11] = 0x80; SetKeyboardState(k);
    SendMessageW(h, 0x100, (IntPtr)vk, (IntPtr)1); k[0x11] = 0; SetKeyboardState(k); AttachThreadInput(me, app, false);
  }
}
'@
$N = [string][char]10; $T = [string][char]9; $F = [string][char]96 * 3
$many = "fn main() {$N$($T)let a = 1;$N    b();$N$N}"
$long = 'echo ' + ('abcdefghi ' * 30) + 'end'
$md = "Intro with $($F[0])npm run dev$($F[0]) inline.$N$N$F$($N)ls -la$N$F$N$($N)Middle text.$N$N$($F)rust$N$many$N$F$N$($N)Long line:$N$N$F$N$long$($N)next$N$F$N$N> Quoted$N>$N> $F$N> git status$N> $F$N$N- item$N$N  $F$N  cargo run$N  $F$N$($N)End para.$N"
function Esc($s) { if ($null -eq $s) { return '(nothing)' }; $s.Replace([string][char]13, '\r').Replace($N, '\n').Replace($T, '\t').Replace([string][char]0xA0, '\xA0').Replace([string][char]11, '\v') }
function Preview-Of { (Kids 'RICHEDIT50W')[0] }
# Positions in the control: a line end is one character there, and two in the text.
function Shown($pv) { $len = [int](Msg $pv 0x0E); $sb = New-Object Text.StringBuilder ($len + 1); [Q]::SendMessageW($pv, 0x0D, [IntPtr]($len + 1), $sb) | Out-Null; $sb.ToString().Replace("$([char]13)$N", [string][char]13) }
function Select-Range($pv, $from, $to) { Msg $pv 0xB1 $from $to | Out-Null }
function Copied([scriptblock]$how) { [Clip]::Clear(); & $how | Out-Null; Start-Sleep -Milliseconds 300; Esc ([Clip]::Text()) }
try {
  $file = File 'copy.md' $md
  Start-App @($file) 900 700
  Cmd $main 54 # View > Markdown preview
  $pv = Preview-Of
  $s = Shown $pv
  if ($Show) { "control text: $(Esc $s)" }
  $menu = { Cmd $main 18 } # Edit > Copy
  function At($what, $after = 0) { $i = $s.IndexOf($what, $after); if ($i -lt 0) { throw "not shown: $what" }; $i }
  $ls = At 'ls -la'; $fn = At 'fn main'; $close = At '}' $fn; $mid = At 'Middle'; $echo = At 'echo '; $next = At 'next' $echo; $longP = At 'Long line'
  $cases = [ordered]@{
    'inline code' = @((At 'npm'), ((At 'npm') + 11), 'npm run dev')
    'only the words of a one-line block' = @($ls, ($ls + 6), 'ls -la')
    'a whole one-line block' = @(((At 'inline.') + 8), ($mid - 1), 'ls -la')
    'a one-line block and the space around it' = @(((At 'inline.') + 7), $mid, 'ls -la')
    'a many-line block' = @(($mid + 13), ($longP - 1), (Esc $many.Replace($N, "$([char]13)$N")))
    'a part of a block' = @(($fn + 3), ((At 'b();' $fn) + 4), "main() {\r\n\tlet a = 1;\r\n    b();")
    'one line and the padding of the next' = @($fn, ((At 'let a' $fn) - 5), 'fn main() {')
    'text and a block' = @((At 'Middle'), ($close + 1), "Middle text.\r\n\r\n$(Esc $many.Replace($N, "$([char]13)$N"))")
    'a block and text' = @($ls, ($mid + 6), 'ls -la\r\n\r\nMiddle')
    'a long line that the box wraps' = @($echo, ($next + 4), "$long\r\nnext")
    'a block in a quote' = @(((At 'git status') + 2), ((At 'git status') + 12), 'git status') # + 2: the marks of the quote's box
    'normal text alone' = @(0, (At 'inline.'), 'Intro with npm run dev ')
    'a paragraph alone' = @($mid, ($mid + 13), 'Middle text.\r\n')
  }
  foreach ($c in $cases.GetEnumerator()) {
    Select-Range $pv $c.Value[0] $c.Value[1]
    $got = Copied $menu
    if ($Show) { "$($c.Key): $got  [rtf $([Clip]::Rtf())]" } else { Check "Edit > Copy: $($c.Key)" $got $c.Value[2] }
  }
  $want = Esc $many.Replace($N, "$([char]13)$N")
  Select-Range $pv ($mid + 13) ($longP - 1)
  foreach ($k in @(@('Ctrl+C', 0x43), @('Ctrl+Insert', 0x2D))) {
    $got = Copied { [Clip]::Ctrl($pv, $k[1]) }
    if ($Show) { "$($k[0]): $got" } else { Check "$($k[0]): a many-line block" $got $want }
  }
  # The split preview is a control of its own; its right-click menu sends WM_COPY to it.
  Cmd $main 54; Cmd $main 80 # back to the editor, then the live split
  $pv = Preview-Of; $s = Shown $pv; $fn = At 'fn main'
  Select-Range $pv $fn ((At '}' $fn) + 1)
  $got = Copied { Msg $pv 0x301 }
  if ($Show) { "split preview: $got" } else { Check 'the split preview copies the same' $got $want }
  Stop-App
  # Org files go through the same writer.
  $org = File 'copy.org' "Head.$N$N#+BEGIN_SRC sh$($N)ls -la$($N)pwd$N#+END_SRC$N$($N)Tail.$N"
  Start-App @($org) 900 700
  Cmd $main 54; $pv = Preview-Of; $s = Shown $pv
  Select-Range $pv (At 'ls -la') ((At 'pwd') + 3)
  $got = Copied $menu
  if ($Show) { "org: $got" } else { Check 'an Org code block copies the same' $got 'ls -la\r\npwd' }
  Stop-App
} finally { Clean-Up }
if ($script:failed) { exit 1 }
