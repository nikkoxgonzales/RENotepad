# Folder pane filter, focus-free. It proves:
# - The filter box shows with the pane, and an empty box makes no filter view (no scan).
# - Typing narrows the pane to matching files of all subfolders (names first,
#   case-insensitive, folder path matches too), and skips .git and node_modules.
# - No match shows "No matching files"; more than 200 matches show 200 rows and a note.
# - Down moves into the results on the first row; Enter opens it; Open on a selected row opens it.
# - Esc clears the box and the normal tree comes back with its expanded folders.
# Usage: pwsh tests/ui/folder_filter.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class F {
  [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
  [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
  [DllImport("kernel32.dll")] static extern IntPtr VirtualAllocEx(IntPtr p, IntPtr a, IntPtr size, uint type, uint protect);
  [DllImport("kernel32.dll")] static extern bool VirtualFreeEx(IntPtr p, IntPtr a, IntPtr size, uint type);
  [DllImport("kernel32.dll")] static extern bool WriteProcessMemory(IntPtr p, IntPtr a, byte[] b, IntPtr n, out IntPtr done);
  [DllImport("kernel32.dll")] static extern bool ReadProcessMemory(IntPtr p, IntPtr a, byte[] b, IntPtr n, out IntPtr done);
  [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Cb cb, IntPtr l);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetWindowLongPtrW(IntPtr h, int i);
  delegate bool Cb(IntPtr h, IntPtr l);
  public static IntPtr[] ByClass(IntPtr main, string cls) {
    var list = new List<IntPtr>();
    EnumChildWindows(main, (h, l) => { var c = new StringBuilder(64); GetClassNameW(h, c, 64); if (c.ToString() == cls) list.Add(h); return true; }, IntPtr.Zero);
    return list.ToArray();
  }
  public static bool Visible(IntPtr h) { return h != IntPtr.Zero && (GetWindowLongPtrW(h, -16).ToInt64() & 0x10000000) != 0; }
  public static IntPtr Next(IntPtr tree, IntPtr item, int code) { return SendMessageW(tree, 0x110A, (IntPtr)code, item); }
  public static int State(IntPtr tree, IntPtr item) { return (int)SendMessageW(tree, 0x1127, item, (IntPtr)0xFF); }
  public static string Text(IntPtr tree, uint pid, IntPtr item) {
    IntPtr p = OpenProcess(0x0008 | 0x0010 | 0x0020, false, pid);
    IntPtr mem = VirtualAllocEx(p, IntPtr.Zero, (IntPtr)4096, 0x3000, 0x04);
    var tv = new byte[56]; IntPtr done;
    BitConverter.GetBytes(0x11).CopyTo(tv, 0);
    BitConverter.GetBytes(item.ToInt64()).CopyTo(tv, 8);
    BitConverter.GetBytes(mem.ToInt64() + 64).CopyTo(tv, 24);
    BitConverter.GetBytes(260).CopyTo(tv, 32);
    WriteProcessMemory(p, mem, tv, (IntPtr)56, out done);
    SendMessageW(tree, 0x113E, IntPtr.Zero, mem);
    var buf = new byte[520]; ReadProcessMemory(p, mem + 64, buf, (IntPtr)520, out done);
    VirtualFreeEx(p, mem, IntPtr.Zero, 0x8000); CloseHandle(p);
    var s = Encoding.Unicode.GetString(buf); int z = s.IndexOf('\0'); return z < 0 ? s : s.Substring(0, z);
  }
}
'@
$TVGN_ROOT, $TVGN_NEXT, $TVGN_CHILD, $TVGN_CARET = 0, 1, 4, 9
$TVIS_EXPANDED = 0x20
$WM_KEYDOWN, $WM_SETTEXT = 0x100, 0x0C
$Dot = [char]0xB7

$Dir = Join-Path $env:TEMP "renotepad-filter-$([guid]::NewGuid().ToString('N').Substring(0, 8))"
$Root = Join-Path $Dir 'root'
foreach ($d in 'sub\deep', 'node_modules', '.git', 'many') { New-Item -ItemType Directory -Force (Join-Path $Root $d) | Out-Null }
foreach ($f in 'alpha.txt', 'beta.md', 'sub\alpha_notes.md', 'sub\deep\gamma.txt', 'node_modules\alpha_skip.txt', '.git\alpha_git.txt') { Set-Content (Join-Path $Root $f) 'x' }
1..300 | ForEach-Object { [IO.File]::WriteAllText((Join-Path $Root ('many\m_{0:D3}.log' -f $_)), 'x') }
$script:failed = $false
$p = $null

function Wait-For([scriptblock]$cond) { for ($i = 0; $i -lt 50 -and -not (& $cond); $i++) { Start-Sleep -Milliseconds 100 } }
function Rows($tv) {
  $out = @(); $c = [F]::Next($tv, [IntPtr]::Zero, $TVGN_ROOT)
  while ($c -ne [IntPtr]::Zero) { $out += [F]::Text($tv, $p.Id, $c); $c = [F]::Next($tv, $c, $TVGN_NEXT) }
  $out
}
function Item($tv, $name, $under) {
  $c = if ($under -eq [IntPtr]::Zero) { [F]::Next($tv, [IntPtr]::Zero, $TVGN_ROOT) } else { [F]::Next($tv, $under, $TVGN_CHILD) }
  while ($c -ne [IntPtr]::Zero) { if ([F]::Text($tv, $p.Id, $c) -eq $name) { return $c }; $c = [F]::Next($tv, $c, $TVGN_NEXT) }
  [IntPtr]::Zero
}
function Results { [F]::ByClass($main, 'SysTreeView32') | Where-Object { $_ -ne $tree } | Select-Object -First 1 }
function Filter-Text($s) { [Q]::SendMessageW($box, $WM_SETTEXT, [IntPtr]::Zero, $s) | Out-Null }
function Key($h, $vk) { [Q]::PostMessageW($h, $WM_KEYDOWN, [IntPtr]$vk, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 400 }
function Wait-Rows($want) { Wait-For { $r = Results; $r -and ((Rows $r) -join '|') -eq $want }; ((Rows (Results)) -join '|') }

try {
$p = Start-Process $Exe -ArgumentList ('"' + $Root + '"') -WindowStyle Hidden -PassThru
$main = Wait-Top $p.Id 'RENotepad' ([NullString]::Value); Start-Sleep -Milliseconds 300
Show-Ghost $main 1000 700
$tree = [F]::ByClass($main, 'SysTreeView32')[0]
$box = [F]::ByClass($main, 'RENotepadFilterEdit')[0]
Wait-For { (Item $tree 'sub' ([IntPtr]::Zero)) -ne [IntPtr]::Zero }
Check 'the filter box shows with the pane' "$([F]::Visible($box)) $([F]::Visible($tree))" 'True True'
Check 'an empty filter makes no filter view' ([F]::ByClass($main, 'SysTreeView32').Count) 1

# Expand "sub" in the tree: it must still be expanded after the filter.
$sub = Item $tree 'sub' ([IntPtr]::Zero)
[Q]::SendMessageW($tree, 0x110B, [IntPtr]$TVGN_CARET, $sub) | Out-Null; Key $tree 0x27 # Right
Wait-For { (Item $tree 'alpha_notes.md' $sub) -ne [IntPtr]::Zero }
Check 'sub expands in the tree' ((([F]::State($tree, $sub)) -band $TVIS_EXPANDED) -ne 0) $true

Filter-Text 'alpha'
$got = Wait-Rows "alpha.txt|alpha_notes.md  $Dot  sub"
Check 'typing narrows to matching files of all folders (names first, no .git, no node_modules)' $got "alpha.txt|alpha_notes.md  $Dot  sub"
Check 'the filter view replaces the tree' "$([F]::Visible((Results))) $([F]::Visible($tree))" 'True False'

Filter-Text 'GAMMA'
Check 'the match is case-insensitive' (Wait-Rows "gamma.txt  $Dot  sub\deep") "gamma.txt  $Dot  sub\deep"
Filter-Text 'deep'
Check 'a folder name matches the files under it' (Wait-Rows "gamma.txt  $Dot  sub\deep") "gamma.txt  $Dot  sub\deep"
Filter-Text 'zzzz'
Check 'no match says so' (Wait-Rows 'No matching files') 'No matching files'
Filter-Text 'm_'
Wait-For { (Rows (Results)).Count -eq 201 }
$rows = Rows (Results)
Check 'more than 200 matches show 200 rows and a note' "$($rows.Count) $($rows[-1])" '201 Showing 200 of 300 matches'

Filter-Text 'gamma'
Wait-Rows "gamma.txt  $Dot  sub\deep" | Out-Null
$res = Results
Key $box 0x28 # Down
Check 'Down moves to the first result' ([F]::Next($res, [IntPtr]::Zero, $TVGN_CARET) -eq [F]::Next($res, [IntPtr]::Zero, $TVGN_ROOT)) $true
Key $res 0x0D # Enter
Wait-For { (Title $main) -eq 'gamma.txt - RENotepad' }
Check 'Enter opens the matched file' (Title $main) 'gamma.txt - RENotepad'

Filter-Text 'beta'
Wait-Rows 'beta.md' | Out-Null
$beta = [F]::Next($res, [IntPtr]::Zero, $TVGN_ROOT)
[Q]::SendMessageW($res, 0x110B, [IntPtr]$TVGN_CARET, $beta) | Out-Null
Cmd $main 200 # the context menu's Open, on the selected result
Wait-For { (Title $main) -eq 'beta.md - RENotepad' }
Check 'a context menu command acts on the selected result' (Title $main) 'beta.md - RENotepad'

Key $box 0x1B # Esc
Wait-For { [F]::Visible($tree) }
Check 'Esc clears the box' (Text $box) ''
Check 'Esc brings the normal tree back' "$([F]::Visible($tree)) $([F]::Visible($res))" 'True False'
Check 'the expanded folder stays expanded' ((([F]::State($tree, $sub)) -band $TVIS_EXPANDED) -ne 0) $true
Check 'its children are still there' ((Item $tree 'alpha_notes.md' $sub) -ne [IntPtr]::Zero) $true

[Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
Check 'the window closes' ($p.WaitForExit(4000)) $true
} finally {
  if ($p -and -not $p.HasExited) { $p.Kill() }
  Remove-Item $TestKey -Recurse -ErrorAction SilentlyContinue
  Remove-Item $Dir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($script:failed) { exit 1 }
