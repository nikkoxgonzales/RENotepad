# No edit in a viewer tab is lost without a question, and each view stays right:
#   - with autosave on, closing the window asks about unsaved PDF, image and SVG
#     code edits (also a text, curve or polygon that is not stamped yet), and the
#     session keeps unsaved CSV and RTF text;
#   - a restored draft asks before Save replaces a file that changed meanwhile;
#   - SVG code with unsaved edits asks before the picture shows;
#   - a viewer opened in the live Markdown split ends the split;
#   - Follow tail shows new rows of a CSV; PDF Save asks about an outside change;
#   - Save of an image with no edits writes nothing; undo during a curve drops only it;
#   - a folder argument wins over the folder of the last session.
# (Save of an untouched viewer tab: viewer_save.ps1. Reload: viewer_reload.ps1.)
# Usage: pwsh tests/ui/viewer_edits.ps1 [-Exe target\release\RENotepad.exe]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'))
. "$PSScriptRoot\lib.ps1"
. "$PSScriptRoot\viewer_lib.ps1"
$script:failed = $false
# Opens a file in the running window, as a second start does (WM_COPYDATA).
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Ipc {
  [StructLayout(LayoutKind.Sequential)] struct CDS { public IntPtr dwData; public int cbData; public IntPtr lpData; }
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, ref CDS l);
  public static void Open(IntPtr h, string path) {
    var b = System.Text.Encoding.UTF8.GetBytes(path); var ms = new System.IO.MemoryStream(); ms.WriteByte(1); ms.WriteByte(0);
    ms.Write(BitConverter.GetBytes(1u), 0, 4); ms.Write(BitConverter.GetBytes((uint)b.Length), 0, 4); ms.Write(b, 0, b.Length);
    var bytes = ms.ToArray(); var mem = Marshal.AllocHGlobal(bytes.Length); Marshal.Copy(bytes, 0, mem, bytes.Length);
    var c = new CDS { dwData = (IntPtr)0x52454E50, cbData = bytes.Length, lpData = mem };
    SendMessageW(h, 0x4A, IntPtr.Zero, ref c); Marshal.FreeHGlobal(mem);
  }
}
'@
$YES, $NO, $CANCEL = 6, 7, 2
function Settings($auto) {
  Remove-Item $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue
  New-Item $TestKey -Force | Out-Null; Set-ItemProperty $TestKey fAutosave $auto -Type DWord
}
function Copy-Fixture($name, $as = $name) { $f = Join-Path $Dir $as; Copy-Item (Join-Path $Fix $name) $f -Force; $f }
$script:tick = 2
function Replace-File($file, $from) { Move-Item $file "$file.old" -Force; Copy-Item $from $file; $script:tick += 2; (Get-Item $file).LastWriteTime = (Get-Date).AddSeconds($script:tick) }
# Close the window: does it ask? The answer is Cancel, so the window stays.
function Close-Asks($main) {
  [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]0, [IntPtr]0) | Out-Null
  $d = Dialog 30; if ($d -eq [IntPtr]::Zero) { return $false }
  Answer $d $CANCEL; -not $script:p.HasExited
}
function Close-Quiet($main) { [Q]::PostMessageW($main, $WM_CLOSE, [IntPtr]0, [IntPtr]0) | Out-Null; $script:p.WaitForExit(6000) }
function Editor($main) { [T.VR]::Find($main, 'Edit', $false) }
function V($cmd, [int64]$arg = 0) { [Q]::SendMessageW($script:v, $script:wm, [IntPtr]$cmd, [IntPtr]$arg).ToInt64() }
function Mouse($msg, $at) { [Q]::SendMessageW($script:v, $msg, [IntPtr][int]($msg -ne 0x202), [IntPtr]$at) | Out-Null }
# A drag between two points of the picture or the page. $map: the command that gives the client point.
function Drag($map, $x0, $y0, $x1, $y1) { $a = V $map ($x0 -bor ($y0 -shl 16)); $b = V $map ($x1 -bor ($y1 -shl 16)); Mouse 0x201 $a; Mouse 0x200 $b; Mouse 0x202 $b; Start-Sleep -Milliseconds 100 }
function Use-Image($main) { $script:v = [T.VR]::Find($main, 'RENotepadImageView', $true); $script:wm = 0x8000 + 50 }
function Use-Pdf($main) { $script:v = [T.VR]::Find($main, 'RENotepadPdfView', $true); $script:wm = 0x8000 + 52 }
# Save: does it ask? The answer is Cancel.
function Save-Asks($main) { Cmd $main 4; $d = Dialog 20; if ($d -eq [IntPtr]::Zero) { return $false }; Answer $d $CANCEL; $true }

try {
  Make-Fixtures $Fix '*-small.*'
  Make-Fixtures $New 'csv-typical.csv', 'pdf-typical.pdf'

  # PDF: the close question, and Save over an outside change.
  Settings 1; $f = Copy-Fixture 'pdf-small.pdf'; $m = Open $f; Show-Ghost $m; [void](Wait-View $m 'pdf'); Use-Pdf $m
  V 1 2 | Out-Null; Drag 10 100 60 300 120
  Check 'PDF: a stroke is an edit' (V 6) 1
  Check 'PDF: closing asks, also with autosave' (Close-Asks $m) $true
  Replace-File $f (Join-Path $New 'pdf-typical.pdf'); $h = Hash $f
  Check 'PDF: Save asks when another program changed the file' (Save-Asks $m) $true
  Check 'PDF: Cancel writes nothing' (Hash $f) $h
  Close-App

  # SVG code: the close question and the way back to the picture.
  Settings 1; $f = Copy-Fixture 'svg-small.svg'; $h = Hash $f; $m = Open $f; Show-Ghost $m; [void](Wait-View $m 'image')
  Cmd $m 54; Check 'SVG: the code shows' (Wait-View $m 'text') 'text'
  Type-Text ([Q]::VisibleEdit($m)) '<!-- mine -->'
  Check 'SVG code: closing asks, also with autosave' (Close-Asks $m) $true
  Cmd $m 54; $d = Dialog 30
  Check 'SVG code: the picture asks first' ($d -ne [IntPtr]::Zero) $true
  Answer $d $CANCEL; Check 'SVG code: Cancel keeps the edit' ((Text ([Q]::VisibleEdit($m))).StartsWith('<!-- mine -->')) $true
  Cmd $m 54; $d = Dialog 30; Answer $d $NO; Check "SVG code: Don't save shows the picture" (Wait-View $m 'image') 'image'
  Check "SVG code: Don't save leaves the file" (Hash $f) $h
  Cmd $m 54; Check 'SVG code: the edit is gone after it' ((Text ([Q]::VisibleEdit($m))).Contains('mine')) $false
  Close-App

  # Compressed SVG: no code to edit.
  $f = Join-Path $Dir 'packed.svgz'; $in = [IO.File]::ReadAllBytes((Join-Path $Fix 'svg-small.svg')); $o = [IO.File]::Create($f)
  $z = New-Object IO.Compression.GZipStream $o, ([IO.Compression.CompressionMode]::Compress); $z.Write($in, 0, $in.Length); $z.Dispose()
  $h = Hash $f; $m = Open $f; Show-Ghost $m; [void](Wait-View $m 'image'); Cmd $m 54; [void](Wait-View $m 'text'); $e = [Q]::VisibleEdit($m)
  Check 'SVGZ: the bytes show as hex' ((Text $e).StartsWith('00000000  1F 8B')) $true
  Type-Text $e 'x'; Cmd $m 4; Cancel-All; Check 'SVGZ: Save writes nothing over it' (Hash $f) $h
  Close-App

  # CSV and RTF: the session keeps the text. Then the file changes while the app is closed.
  foreach ($k in @(@{ N = 'CSV'; F = 'csv-small.csv'; G = 'csv-typical.csv'; T = 'mine,' }, @{ N = 'RTF'; F = 'rtf-small.rtf'; G = $null; T = ' ' })) {
    Settings 1; $f = Copy-Fixture $k.F; $h = Hash $f; $m = Open $f; Show-Ghost $m; Cmd $m 54; [void](Wait-View $m 'text')
    Type-Text ([Q]::VisibleEdit($m)) $k.T; $want = Text ([Q]::VisibleEdit($m))
    Check "$($k.N): closing with autosave does not ask" (Close-Quiet $m) $true; Close-App
    Check "$($k.N): the file is as it was" (Hash $f) $h
    $m = Open $null; Show-Ghost $m
    Check "$($k.N): the unsaved text is back" ((Text (Editor $m)) -ceq $want) $true
    Check "$($k.N): Save of the draft does not ask" (Save-Asks $m) $false
    Check "$($k.N): Save writes the draft" ((Hash $f) -ne $h) $true
    if ($k.G) {
      Type-Text (Editor $m) 'again,'; [T.VR]::Modified($m, $true); Start-Sleep -Milliseconds 2800; [void](Close-Quiet $m); Close-App
      Replace-File $f (Join-Path $New $k.G); $h = Hash $f; $m = Open $null; Show-Ghost $m; Cancel-All
      # The window came to the front: that is the first question. Save asks when it did not.
      Check "$($k.N): a draft asks before it replaces a changed file" (Save-Asks $m) $true
      Check "$($k.N): Cancel leaves the changed file" (Hash $f) $h
    }
    Close-App
  }

  # The live Markdown split, then viewers in new tabs.
  Settings 0; $md = Join-Path $Dir 'note.md'; [IO.File]::WriteAllText($md, "# Title")
  $m = Open $md; Show-Ghost $m; Cmd $m 80
  Check 'live split: the preview shows beside the text' "$([T.VR]::Find($m, 'RICHEDIT50W', $true) -ne [IntPtr]::Zero) $([Q]::VisibleEdit($m) -ne [IntPtr]::Zero)" 'True True'
  foreach ($k in @(@{ F = 'xlsx-small.xlsx'; V = 'table' }, @{ F = 'docx-small.docx'; V = 'preview' }, @{ F = 'image-small.png'; V = 'image' })) {
    [Ipc]::Open($m, (Copy-Fixture $k.F)); Check "live split: $($k.F) opens in its viewer" (Wait-View $m $k.V) $k.V
    Check "live split: no empty editor beside $($k.F)" ([Q]::VisibleEdit($m)) 0
  }
  [Ipc]::Open($m, $md); Check 'live split: the text is back, with no split' (Wait-View $m 'text') 'text'
  Close-App

  # Follow tail on a CSV table.
  Settings 0; $f = Copy-Fixture 'csv-small.csv'; $m = Open $f; Show-Ghost $m; [void](Wait-View $m 'table'); $before = Rows $m
  Cmd $m 60; Replace-File $f (Join-Path $New 'csv-typical.csv'); for ($i = 0; $i -lt 40 -and (Rows $m) -le $before; $i++) { Start-Sleep -Milliseconds 100 }
  Check 'CSV: Follow tail shows the new rows' ((Rows $m) -gt $before) $true
  Check 'CSV: Follow tail keeps the table' (View $m) 'table'
  Close-App

  # Images: Save with no edits, and edits that are not stamped yet.
  Settings 1; $f = Join-Path $Dir 'photo.jpg'; $b = New-Object Drawing.Bitmap 200, 120; $g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::White); $g.Dispose(); $b.Save($f, [Drawing.Imaging.ImageFormat]::Jpeg); $b.Dispose()
  $h = Hash $f; $m = Open $f; Show-Ghost $m; [void](Wait-View $m 'image'); Use-Image $m
  Check 'image: Save with no edits does not ask' (Save-Asks $m) $false
  Check 'image: Save with no edits writes nothing' (Hash $f) $h
  V 1 2 | Out-Null; V 7 0xFFFF0000 | Out-Null; Drag 17 10 10 60 10
  V 1 9 | Out-Null; V 8 1 | Out-Null; Drag 17 10 60 150 60
  $red = V 14 (30 -bor (10 -shl 16)); Check 'image: a curve that is not finished counts as an edit' (Close-Asks $m) $true
  V 12 | Out-Null
  Check 'image: undo during the curve keeps the line before it' (V 14 (30 -bor (10 -shl 16))) $red
  V 12 | Out-Null; Check 'image: undo takes the line back' ((V 14 (30 -bor (10 -shl 16))) -ne $red) $true
  V 1 4 | Out-Null; $at = V 17 (20 -bor (20 -shl 16)); Mouse 0x201 $at; Mouse 0x202 $at; Start-Sleep -Milliseconds 200
  $box = [T.VR]::Find($script:v, 'Edit', $true); Check 'image: the text box opens' ($box -ne [IntPtr]::Zero) $true
  Check 'image: an empty text box is no edit' ((Title $m).StartsWith('*')) $false
  Type-Text $box 'Hello'; Start-Sleep -Milliseconds 300
  Check 'image: typed text shows the unsaved mark' ((Title $m).StartsWith('*')) $true
  Check 'image: typed text asks at close' (Close-Asks $m) $true
  Cmd $m 4; Cancel-All; Check 'image: Save stamps and writes the text' ((Hash $f) -ne $h) $true
  Close-App

  # A folder argument against the folder of the last session.
  $a = Join-Path $Dir 'old'; $b = Join-Path $Dir 'arg'; New-Item -ItemType Directory $a, $b | Out-Null
  Set-Content (Join-Path $a 'one.txt') 'x'; foreach ($n in 'a', 'b', 'c') { Set-Content (Join-Path $b "$n.txt") 'x' }
  Settings 0; Set-ItemProperty $TestKey FolderRoot $a; Set-ItemProperty $TestKey fFolderRootChosen 1 -Type DWord; Set-ItemProperty $TestKey fFolderPane 1 -Type DWord
  $m = Open $b; Show-Ghost $m; Start-Sleep -Milliseconds 1000
  Check 'a folder argument wins over the saved folder' ([int][Q]::SendMessageW([T.VR]::Find($m, 'SysTreeView32', $true), 0x1105, [IntPtr]::Zero, [IntPtr]::Zero)) 3
  Close-App
} finally {
  Clean-Up
}
if ($script:failed) { exit 1 }
