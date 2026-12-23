# Wall-clock times of the user journeys, focus-free (the exe starts hidden).
# Each journey runs -Runs times. Per journey the script prints the median and the spread
# (the middle half of the runs, Q3 - Q1) of the wall time and of the CPU time of the app
# in ms. The CPU time counts cycles, so it holds better while someone uses the PC.
# With more than one -Exe, the runs alternate: each one is hit by the same other work.
# Usage: pwsh tests/perf/journeys.ps1 [-Exe a.exe,b.exe] [-Runs 9] [-Only type-*,start-*] [-Json out.json]
# Journeys:
#   start-empty    process start until the message loop waits for input (typeable)
#   start-5mb      the same with a 5 MB text file on the command line
#   preview-md     View > Markdown preview on a 200 KB README (SendMessage returns when rendered)
#   preview-img    View > Markdown preview on a file with a 3 MB PNG
#   type-5mb       one typed character in the 5 MB file (mean of 200)
#   tab-switch     Ctrl+Tab between the 5 MB file and an empty tab (mean of 50)
#   start-jsonl    start with a .jsonl of 40,000 lines (9 MB) on the command line
#   paint-jsonl    a full repaint of that editor in a ghost window (mean of 20)
#   scroll-jsonl   Page Down and its paint (mean of 50)
#   type-jsonl     one typed character and its paint at line 20,000 (mean of 200)
#   start-env, paint-env, scroll-env, type-env: the same four on a .env of
#                  100,000 lines (8 MB) with comments, export, quotes and ${VAR}
#   wrap-type, wrap-caret, wrap-drag, wrap-wheel: word wrap on, a formatted
#                  .json of 32,000 lines with long values, a tall ghost window
#                  (1000 x 1040) whose editor has the focus: a typed character,
#                  an arrow key over brackets, a drag step and a wheel notch,
#                  each with its paint (mean of 100, 100, 40 and 30)
#   first-paint    show the empty window as a ghost and paint all of it
#   start-session  start that brings back 10 tabs of 20 KB
#   type-plain     a typed character and its paint in a 20 KB text file (mean of 200)
#   type-2panes    the same with this file in two panes, both painted
#   wheel-5mb      a wheel notch and its paint in the 5 MB file, no smooth scrolling (mean of 50)
#   wheel-glide    the same with smooth scrolling: only its CPU time has a meaning
#   tab-paint      Ctrl+Tab between two 20 KB files with the paint (mean of 50)
#   hint-first     auto-complete: from the first letter after the start to the first gray text
#   hint-key       one typed character with auto-complete on, with its paint (mean of 360)
#   idle           the CPU ms that the empty app uses in one second, left alone
#   mem-*          private MB: empty, with the 5 MB file, with 10 tabs, and what auto-complete adds
# The jsonl and env journeys show the window as a ghost (1/255 opaque, never
# activated), so they count the paint: the syntax colors paint there.
# The window is hidden, so no journey counts the first paint. It still starts the
# exe many times: run it on a spare test PC, not on a PC that someone works on.
param(
  [string[]]$Exe = (Join-Path $PSScriptRoot '..\..\target\release\RENotepad.exe'),
  [int]$Runs = 7,
  [string[]]$Only = '*',
  [string]$Json
)
# A key of its own, so that a UI script can run at the same time.
$env:RENOTEPAD_TEST_KEY = "Software\RENotepad.Test.Perf$PID"
. "$PSScriptRoot\..\ui\lib.ps1"
$ErrorActionPreference = 'Stop'
# pwsh -File gives a,b as one text.
$Only = $Only -split ','
$Exes = @($Exe -split ',' | ForEach-Object { (Resolve-Path $_).Path })
$SessionRoot = Join-Path $env:LOCALAPPDATA ('RENotepad\session_' + ($env:RENOTEPAD_KEY -replace '[\\.]', '_'))

$Dir = Join-Path $env:TEMP 'renotepad-perf'
New-Item -ItemType Directory -Force $Dir | Out-Null
$Big = Join-Path $Dir 'big.txt'
$Md = Join-Path $Dir 'README.md'
$ImgMd = Join-Path $Dir 'picture.md'
$Png = Join-Path $Dir 'noise.png'
$Jsonl = Join-Path $Dir 'rows40k.jsonl' # under the 10 MB of the large file card
$EnvFile = Join-Path $Dir 'big.env'
$Wrapped = Join-Path $Dir 'wrapped.json'

# Inputs are made once and kept, so each run reads the same bytes.
if (-not (Test-Path $Big)) {
  $line = 'The quick brown fox jumps over the lazy dog 0123456789 ' * 1
  $sb = New-Object Text.StringBuilder
  $i = 0
  while ($sb.Length -lt 5MB) { [void]$sb.Append("$i $line`r`n"); $i++ }
  [IO.File]::WriteAllText($Big, $sb.ToString())
}
if (-not (Test-Path $Md)) {
  $section = @'
## Section {0}

Some **bold**, *italic*, `code` and a [link](https://example.com/{0}). A plain URL: https://example.com/x/{0} :smile:

- item one
- [x] done item
  - nested item with `inline code`

> [!NOTE]
> A note with **emphasis**.

| Name | Value | Notes |
|------|------:|-------|
| alpha | {0} | first |
| beta | 2 | second row with more text |

```rust
fn main() {{
    let x = {0};
    println!("hello {{}}", x); // comment
}}
```

1. first
2. second

---

'@
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append("---`ntitle: Perf`ntags: [a, b]`n---`n# Title`n`n")
  $k = 0
  while ($sb.Length -lt 200KB) { [void]$sb.Append(($section -f $k)); $k++ }
  [IO.File]::WriteAllText($Md, $sb.ToString())
}
if (-not (Test-Path $Png)) {
  $bmp = New-Object Drawing.Bitmap 1000, 1000
  $rnd = New-Object Random 1
  for ($y = 0; $y -lt 1000; $y++) { for ($x = 0; $x -lt 1000; $x += 4) { $bmp.SetPixel($x, $y, [Drawing.Color]::FromArgb($rnd.Next(16777216) -bor 0xFF000000)) } }
  $bmp.Save($Png, [Drawing.Imaging.ImageFormat]::Png); $bmp.Dispose()
  [IO.File]::WriteAllText($ImgMd, "# Picture`n`n![noise](noise.png)`n")
}

if (-not (Test-Path $Jsonl)) {
  $sb = New-Object Text.StringBuilder
  for ($i = 0; $i -lt 40000; $i++) {
    [void]$sb.Append("{`"id`":$i,`"user`":`"user_$i`",`"email`":`"user_$i@example.com`",`"active`":true,`"score`":$($i % 100).5,`"ts`":`"2026-12-10T09:43:40Z`",`"tags`":[`"alpha`",`"beta`"],`"meta`":{`"ip`":`"10.0.0.$($i % 255)`",`"ok`":null,`"note`":`"lorem ipsum dolor sit amet`"}}`r`n")
  }
  [IO.File]::WriteAllText($Jsonl, $sb.ToString())
}

if (-not (Test-Path $EnvFile)) {
  $sb = New-Object Text.StringBuilder
  for ($i = 0; $i -lt 25000; $i++) {
    [void]$sb.Append("# service $($i): connection settings`r`nexport API_KEY_$i=`"sk-`${HOST}-$i-abcdef0123456789`" # rotated monthly`r`nDATABASE_URL_$i=postgres://user:pass@`${DB_HOST}:5432/app_$i?sslmode=require`r`nFEATURE_FLAG_$i='on'`r`n")
  }
  [IO.File]::WriteAllText($EnvFile, $sb.ToString())
}

if (-not (Test-Path $Wrapped)) {
  $desc = 'lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris'
  $sb = New-Object Text.StringBuilder
  [void]$sb.Append("{`r`n  `"items`": [`r`n")
  for ($i = 0; $i -lt 4000; $i++) {
    [void]$sb.Append("    {`r`n      `"id`": $i,`r`n      `"name`": `"user_$i`",`r`n      `"description`": `"$desc`",`r`n      `"nested`": { `"a`": [1, 2, 3], `"b`": { `"c`": null } }`r`n    },`r`n")
  }
  [void]$sb.Append("    {}`r`n  ]`r`n}`r`n")
  [IO.File]::WriteAllText($Wrapped, $sb.ToString())
}

# Ten small text files: a paragraph of plain words, 20 KB each.
$Notes = 0..9 | ForEach-Object {
  $n = Join-Path $Dir "notes$_.txt"
  if (-not (Test-Path $n)) { [IO.File]::WriteAllText($n, ("Note $($_): we went to the market in the morning and bought bread, cheese and two apples.`r`n" * 230)) }
  $n
}

Add-Type -Name Snd -Namespace Perf -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll")] public static extern bool InvalidateRect(IntPtr h, IntPtr r, bool erase);
[DllImport("user32.dll")] public static extern bool UpdateWindow(IntPtr h);
[DllImport("user32.dll")] public static extern bool RedrawWindow(IntPtr h, IntPtr r, IntPtr rgn, uint f);
[DllImport("kernel32.dll")] public static extern bool QueryProcessCycleTime(IntPtr h, out ulong c);
[DllImport("kernel32.dll")] static extern bool QueryThreadCycleTime(IntPtr h, out ulong c);
[DllImport("kernel32.dll")] static extern IntPtr GetCurrentThread();
[StructLayout(LayoutKind.Sequential)] struct Last { public uint size, time; }
[DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Last l);
/// Seconds since the last key or mouse input of the user.
public static double IdleSeconds() { var l = new Last { size = 8 }; GetLastInputInfo(ref l); return unchecked((uint)Environment.TickCount - l.time) / 1000.0; }
/// Cycles of one busy ms on this PC.
public static double CyclesPerMs() {
  ulong a, b; var t = System.Diagnostics.Stopwatch.StartNew(); QueryThreadCycleTime(GetCurrentThread(), out a);
  while (t.ElapsedMilliseconds < 200) { } QueryThreadCycleTime(GetCurrentThread(), out b); return (b - a) / t.Elapsed.TotalMilliseconds;
}
/// Send one message n times. Each time, paint what waits in each of these windows.
public static void Repeat(IntPtr h, uint m, IntPtr w, IntPtr l, int n, params IntPtr[] paint) {
  for (int i = 0; i < n; i++) { SendMessageW(h, m, w, l); foreach (var p in paint) UpdateWindow(p); }
}
public static void Keys(IntPtr h, string s) { foreach (char c in s) { SendMessageW(h, 0x102, (IntPtr)c, (IntPtr)1); UpdateWindow(h); } }
/// The tab switch of a user: the command, then the paint of all that changed.
public static void Tabs(IntPtr main, int n) { for (int i = 0; i < n; i++) { SendMessageW(main, 0x111, (IntPtr)12, IntPtr.Zero); RedrawWindow(main, IntPtr.Zero, IntPtr.Zero, 0x180); } }
/// Ms until message m gives an answer (WM_HINT_TEST), or -1 after 10 s.
public static double Until(IntPtr h, uint m) {
  var t = System.Diagnostics.Stopwatch.StartNew();
  while (t.ElapsedMilliseconds < 10000) { if (SendMessageW(h, m, IntPtr.Zero, IntPtr.Zero) != IntPtr.Zero) return t.Elapsed.TotalMilliseconds; System.Threading.Thread.Sleep(1); }
  return -1;
}
delegate bool Cb(IntPtr h, IntPtr l);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
public static IntPtr[] Edits(IntPtr main) {
  var found = new System.Collections.Generic.List<IntPtr>();
  EnumChildWindows(main, (h, l) => { var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64); if (c.ToString() == "Edit" && IsWindowVisible(h)) found.Add(h); return true; }, IntPtr.Zero);
  return found.ToArray();
}
[DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, int[] p);
'@
$sw = [Diagnostics.Stopwatch]
$PerMs = [Perf.Snd]::CyclesPerMs()
# CPU ms that the app used since its start.
function Cpu($p) { $c = [uint64]0; [void][Perf.Snd]::QueryProcessCycleTime($p.Handle, [ref]$c); $c / $PerMs }

function Start-App($file) {
  $args_ = if ($file) { "`"$file`"" } else { '' }
  $t = $sw::StartNew()
  $p = if ($args_) { Start-Process $App -ArgumentList $args_ -WindowStyle Hidden -PassThru } else { Start-Process $App -WindowStyle Hidden -PassThru }
  [void]$p.WaitForInputIdle(30000)
  $ms = $t.Elapsed.TotalMilliseconds
  $cpu = Cpu $p
  $main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value)
  [pscustomobject]@{ P = $p; Main = $main; Ms = $ms; Cpu = $cpu }
}
function Stop-App($a) {
  # Discard edits: a modified tab would prompt on WM_CLOSE.
  $e = [Q]::VisibleEdit($a.Main)
  if ($e -ne [IntPtr]::Zero) { [void][Perf.Snd]::SendMessageW($e, 0xB9, [IntPtr]0, [IntPtr]0) } # EM_SETMODIFY 0
  [void][Q]::PostMessageW($a.Main, $WM_CLOSE, [IntPtr]0, [IntPtr]0)
  if (-not $a.P.WaitForExit(5000)) { $a.P.Kill() }
}

$results = [ordered]@{}
function Add($name, $ms, $cpu = [double]::NaN) {
  $k = "$name|$Label"
  if (-not $results.Contains($k)) { $results[$k] = [pscustomobject]@{ Wall = (New-Object Collections.Generic.List[double]); Cpu = (New-Object Collections.Generic.List[double]) } }
  $results[$k].Wall.Add($ms); $results[$k].Cpu.Add($cpu)
}
# Wall and CPU time of $body, for each of its $n actions.
function Timed($name, $a, $n, $body) {
  $c = Cpu $a.P; $t = $sw::StartNew(); & $body; $ms = $t.Elapsed.TotalMilliseconds
  Add $name ($ms / $n) (((Cpu $a.P) - $c) / $n)
}
function Private-MB($a) { $a.P.Refresh(); $a.P.PrivateMemorySize64 / 1MB }
function Wanted([string[]]$names) { foreach ($n in $names) { foreach ($o in $Only) { if ($n -like $o) { return $true } } }; $false }
function Set-Key($values) {
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue; New-Item $TestKey -Force | Out-Null
  Set-ItemProperty $TestKey fRecentImported 1 -Type DWord; Set-ItemProperty $TestKey fCheckUpdates 0 -Type DWord
  foreach ($k in $values.Keys) { Set-ItemProperty $TestKey $k $values[$k] -Type DWord }
}
function Send($h, $m, $w, $l = 0) { [Perf.Snd]::SendMessageW($h, $m, [IntPtr]$w, [IntPtr]$l) }
# The caret at the end of the text, on the screen.
function To-End($e) { $n = (Send $e 0xE 0).ToInt64(); [void](Send $e 0xB1 $n $n); [void](Send $e 0xB7 0); [void][Perf.Snd]::UpdateWindow($e) }
function Drop-Edits($a, $tabs) { foreach ($k in 1..$tabs) { [void](Send ([Q]::VisibleEdit($a.Main)) 0xB9 0); [void](Send $a.Main $WM_COMMAND 12) } }

function Run-Everyday {
  if (Wanted 'first-paint', 'idle', 'mem-empty') {
    Set-Key @{}; $a = Start-App $null
    $c = Cpu $a.P
    Show-Ghost $a.Main # with a wait of 0.7 s, so only the CPU time counts
    [void][Perf.Snd]::RedrawWindow($a.Main, [IntPtr]::Zero, [IntPtr]::Zero, 0x180)
    Add 'first-paint' ([double]::NaN) ((Cpu $a.P) - $c)
    Start-Sleep -Milliseconds 1500
    $c = Cpu $a.P; $t = $sw::StartNew(); Start-Sleep -Seconds 4
    Add 'idle' ([double]::NaN) (((Cpu $a.P) - $c) / $t.Elapsed.TotalSeconds)
    Add 'mem-empty' (Private-MB $a); Stop-App $a
  }
  if (Wanted 'type-plain', 'type-2panes') {
    Set-Key @{ fAutoComplete = 0; fSmoothScroll = 0 }; $a = Start-App $Notes[0]; Show-Ghost $a.Main
    $e = [Q]::VisibleEdit($a.Main); [void](Send $e 0xB1 200 200); [void](Send $e 7 0)
    $s = 'the market ' * 19
    Timed 'type-plain' $a $s.Length { [Perf.Snd]::Keys($e, $s) }
    [void](Send $a.Main $WM_COMMAND 81); Start-Sleep -Milliseconds 400 # View > Split view
    $both = [Perf.Snd]::Edits($a.Main)
    if ($both.Count -eq 2) {
      $e = [Q]::VisibleEdit($a.Main); [void](Send $e 0xB1 200 200)
      Timed 'type-2panes' $a 200 { [Perf.Snd]::Repeat($e, 0x102, [IntPtr]97, [IntPtr]1, 200, $both) }
    }
    foreach ($e in $both) { [void](Send $e 0xB9 0) }; Stop-App $a
  }
  if (Wanted 'wheel-5mb', 'wheel-glide', 'mem-5mb') {
    foreach ($smooth in 0, 1) {
      Set-Key @{ fSmoothScroll = $smooth }; $a = Start-App $Big; Show-Ghost $a.Main
      if (-not $smooth) { Add 'mem-5mb' (Private-MB $a) }
      $e = [Q]::VisibleEdit($a.Main); $pt = @(200, 200); [void][Perf.Snd]::ClientToScreen($e, $pt)
      $at = [IntPtr]((($pt[1] -band 0xFFFF) -shl 16) -bor ($pt[0] -band 0xFFFF)); $down = [IntPtr]((-120 -band 0xFFFF) -shl 16)
      if ($smooth) { Timed 'wheel-glide' $a 10 { foreach ($k in 1..10) { [Perf.Snd]::Repeat($e, 0x20A, $down, $at, 1); Start-Sleep -Milliseconds 40 }; Start-Sleep -Milliseconds 300 } }
      else { Timed 'wheel-5mb' $a 50 { [Perf.Snd]::Repeat($e, 0x20A, $down, $at, 50, $e) } }
      Stop-App $a
    }
  }
  if (Wanted 'tab-paint', 'start-session', 'mem-session') {
    Set-Key @{ fAutosave = 1 }; New-ItemProperty $TestKey RecentFiles -PropertyType MultiString -Value $Notes -Force | Out-Null
    $a = Start-App $null; Show-Ghost $a.Main
    foreach ($k in 1..10) { [void](Send $a.Main $WM_COMMAND 109) } # File > Recent files > the last one, which moves to the front
    [Perf.Snd]::Tabs($a.Main, 10)
    Timed 'tab-paint' $a 50 { [Perf.Snd]::Tabs($a.Main, 50) }
    Stop-App $a; $a = Start-App $null
    Add 'start-session' $a.Ms $a.Cpu
    if ([Q]::CountEdits($a.Main) -lt 10) { Write-Warning "${Label}: the session has $([Q]::CountEdits($a.Main)) editors" }
    Start-Sleep -Milliseconds 500; Add 'mem-session' (Private-MB $a); Stop-App $a
    Remove-Item $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue
  }
  if (Wanted 'hint-first', 'hint-key', 'mem-hint') {
    Set-Key @{ fAutoComplete = 1 }; $a = Start-App $Notes[0]; Show-Ghost $a.Main
    $e = [Q]::VisibleEdit($a.Main); [void](Send $e 7 0); To-End $e
    $mem = Private-MB $a; $c = Cpu $a.P; $t = $sw::StartNew()
    [Perf.Snd]::Keys($e, 'This is impor')
    $wait = [Perf.Snd]::Until($a.Main, 0x8000 + 76)
    if ($wait -ge 0 -and (Send $a.Main (0x8000 + 76) 0) -ne [IntPtr]::Zero) {
      Add 'hint-first' $t.Elapsed.TotalMilliseconds ((Cpu $a.P) - $c)
      Start-Sleep -Milliseconds 1500; Add 'mem-hint' ((Private-MB $a) - $mem)
      $s = 'tant people should understand the government ' * 8
      Timed 'hint-key' $a $s.Length { [Perf.Snd]::Keys($e, $s) }
    }
    [void](Send $e 0xB9 0); Stop-App $a
  }
  Set-Key @{}
}

# One warm-up start, so the first measured run does not pay for a cold disk cache.
foreach ($App in $Exes) { Set-Key @{}; Stop-App (Start-App $null) }

$busy = 0
for ($round = 0; $round -lt $Runs * $Exes.Count; $round++) {
  # a b, b a, a b: no exe is always the second one.
  $r = [math]::Floor($round / $Exes.Count); $k = $round % $Exes.Count
  $App = $Exes[$(if ($r % 2) { $Exes.Count - 1 - $k } else { $k })]; $Label = [IO.Path]::GetFileNameWithoutExtension($App)
  if ([Perf.Snd]::IdleSeconds() -lt 60) { $busy++ }
  Run-Everyday
  if (Wanted 'start-empty') { $a = Start-App $null; Add 'start-empty' $a.Ms $a.Cpu; Stop-App $a }

  if (Wanted 'start-5mb', 'type-5mb', 'tab-switch') {
  $a = Start-App $Big; Add 'start-5mb' $a.Ms $a.Cpu
  $e = [Q]::VisibleEdit($a.Main)
  [void][Perf.Snd]::SendMessageW($e, 0xB1, [IntPtr]1000, [IntPtr]1000) # EM_SETSEL into the text
  Timed 'type-5mb' $a 200 { [Perf.Snd]::Repeat($e, 0x102, [IntPtr]97, [IntPtr]1, 200) } # WM_CHAR
  [void][Perf.Snd]::SendMessageW($a.Main, $WM_COMMAND, [IntPtr]1, [IntPtr]::Zero) # New tab
  Timed 'tab-switch' $a 50 { [Perf.Snd]::Repeat($a.Main, $WM_COMMAND, [IntPtr]12, [IntPtr]::Zero, 50) } # Next tab
  # Two tabs, one modified: discard both before close.
  foreach ($k in 0..1) { $e = [Q]::VisibleEdit($a.Main); [void][Perf.Snd]::SendMessageW($e, 0xB9, [IntPtr]0, [IntPtr]0); [void][Perf.Snd]::SendMessageW($a.Main, $WM_COMMAND, [IntPtr]12, [IntPtr]::Zero) }
  Stop-App $a
  }

  if (Wanted 'preview-md') { $a = Start-App $Md; Timed 'preview-md' $a 1 { [void](Send $a.Main $WM_COMMAND 54) }; Stop-App $a }
  if (Wanted 'preview-img') { $a = Start-App $ImgMd; Timed 'preview-img' $a 1 { [void](Send $a.Main $WM_COMMAND 54) }; Stop-App $a }

  # The same four journeys on each big colored file.
  foreach ($c in @(@{ File = $Jsonl; Tag = 'jsonl' }, @{ File = $EnvFile; Tag = 'env' })) {
    if (-not (Wanted "start-$($c.Tag)", "paint-$($c.Tag)", "scroll-$($c.Tag)", "type-$($c.Tag)")) { continue }
    $a = Start-App $c.File; Add "start-$($c.Tag)" $a.Ms $a.Cpu
    Show-Ghost $a.Main
    $e = [Q]::VisibleEdit($a.Main)
    Timed "paint-$($c.Tag)" $a 20 { for ($i = 0; $i -lt 20; $i++) { [void][Perf.Snd]::InvalidateRect($e, [IntPtr]::Zero, $true); [void][Perf.Snd]::UpdateWindow($e) } }
    Timed "scroll-$($c.Tag)" $a 50 { [Perf.Snd]::Repeat($e, 0x115, [IntPtr]3, [IntPtr]::Zero, 50, $e) } # WM_VSCROLL SB_PAGEDOWN
    $at = [int][Perf.Snd]::SendMessageW($e, 0xBB, [IntPtr]20000, [IntPtr]::Zero) + 30 # EM_LINEINDEX
    [void][Perf.Snd]::SendMessageW($e, 0xB1, [IntPtr]$at, [IntPtr]$at); [void][Perf.Snd]::SendMessageW($e, 0xB7, [IntPtr]0, [IntPtr]0); [void][Perf.Snd]::UpdateWindow($e)
    Timed "type-$($c.Tag)" $a 200 { [Perf.Snd]::Repeat($e, 0x102, [IntPtr]97, [IntPtr]1, 200, $e) }
    Stop-App $a
  }

  # Word wrap on, a tall window, the focus in the editor (WM_SETFOCUS: the
  # control makes its caret and sends caret events, as when a user types).
  if (-not (Wanted 'wrap-type', 'wrap-caret', 'wrap-drag', 'wrap-wheel')) { continue }
  Set-Key @{ fWrap = 1; fSmoothScroll = 0 }
  $a = Start-App $Wrapped
  Show-Ghost $a.Main 1000 1040
  $e = [Q]::VisibleEdit($a.Main)
  [void][Perf.Snd]::SendMessageW($e, 0x7, [IntPtr]0, [IntPtr]0)
  $text = [IO.File]::ReadAllText($Wrapped)
  $at = $text.IndexOf('user_3')
  [void][Perf.Snd]::SendMessageW($e, 0xB1, [IntPtr]$at, [IntPtr]$at); [void][Perf.Snd]::UpdateWindow($e)
  Timed 'wrap-type' $a 100 { [Perf.Snd]::Repeat($e, 0x102, [IntPtr]97, [IntPtr]1, 100, $e) }
  $at = $text.IndexOf('[1, 2') + 100
  [void][Perf.Snd]::SendMessageW($e, 0xB1, [IntPtr]$at, [IntPtr]$at); [void][Perf.Snd]::UpdateWindow($e)
  Timed 'wrap-caret' $a 100 { [Perf.Snd]::Repeat($e, 0x100, [IntPtr]0x27, [IntPtr]1, 100, $e) } # VK_RIGHT
  [void][Perf.Snd]::SendMessageW($e, 0xB1, [IntPtr]0, [IntPtr]0); [void][Perf.Snd]::SendMessageW($e, 0xB7, [IntPtr]0, [IntPtr]0); [void][Perf.Snd]::UpdateWindow($e)
  [void][Perf.Snd]::SendMessageW($e, 0x201, [IntPtr]1, [IntPtr]((40 -shl 16) -bor 60))
  Timed 'wrap-drag' $a 40 { for ($i = 1; $i -le 40; $i++) { [void][Perf.Snd]::SendMessageW($e, 0x200, [IntPtr]1, [IntPtr](((40 + $i * 20) -shl 16) -bor 100)); [void][Perf.Snd]::UpdateWindow($e) } }
  [void][Perf.Snd]::SendMessageW($e, 0x202, [IntPtr]0, [IntPtr]((840 -shl 16) -bor 100))
  $pt = @(200, 200); [void][Perf.Snd]::ClientToScreen($e, $pt)
  Timed 'wrap-wheel' $a 30 { [Perf.Snd]::Repeat($e, 0x20A, [IntPtr]((-120 -band 0xFFFF) -shl 16), [IntPtr]((($pt[1] -band 0xFFFF) -shl 16) -bor ($pt[0] -band 0xFFFF)), 30, $e) }
  Stop-App $a
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
}

function At($v, $q) { $v[[int][math]::Floor(($v.Count - 1) * $q + 0.5)] }
$table = foreach ($k in ($results.Keys | Sort-Object { ($_ -split '\|')[0] }, { $_ })) {
  $name, $label = $k -split '\|'
  if (-not (Wanted $name)) { continue }
  $o = [ordered]@{ journey = $name; exe = $label }
  foreach ($part in 'Wall', 'Cpu') {
    $v = @($results[$k].$part | Where-Object { -not [double]::IsNaN($_) } | Sort-Object)
    $o[$part.ToLower()] = if ($v.Count) { [math]::Round((At $v 0.5), 3) }
    $o["$($part.ToLower())_spread"] = if ($v.Count) { [math]::Round((At $v 0.75) - (At $v 0.25), 3) }
  }
  $o.runs = $results[$k].Wall.Count
  [pscustomobject]$o
}
$table | Format-Table -AutoSize
"The user was at the PC in $busy of $($Runs * $Exes.Count) runs."
if ($Json) { $table | ConvertTo-Json | Set-Content $Json }
Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
Remove-Item $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue