# No edit in a viewer tab is lost without a question, and each view stays right:
#   - Save of a PDF that needs a password says so, and does not ask for the password again;
#   - with autosave on, closing the window asks about unsaved PDF, image and SVG
#     code edits (also a text, curve or polygon that is not stamped yet), and the
#     session keeps unsaved CSV and RTF text;
#   - a restored draft asks before Save replaces a file that changed meanwhile;
#   - SVG code with unsaved edits asks before the picture shows;
#   - a viewer or a large file card opened in the live Markdown split ends the split;
#   - a restored draft stays when the app starts with a file, and undo never makes it "saved";
#   - a reload shows in both panes of one file; a file sent during a question opens elsewhere;
#   - Follow tail shows new rows of a CSV; PDF Save asks about an outside change;
#   - Save of an image with no edits writes nothing; undo during a curve drops only it;
#   - "Keep mine" makes a text unsaved, also after undo;
#   - typing in the second pane of one file reaches the session; a binary file is read-only in both;
#   - the end of the live split leaves each tab in its editor;
#   - the session gives back the chosen encoding and the active tab;
#   - Cancel of "create the file?" from a second start keeps the window;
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
  [DllImport("user32.dll", CharSet=CharSet.Unicode, EntryPoint="SendMessageW")] public static extern IntPtr SetText(IntPtr h, uint m, IntPtr w, string s);
  public static long Ms;
  public static void Open(IntPtr h, string path) {
    var b = System.Text.Encoding.UTF8.GetBytes(path); var ms = new System.IO.MemoryStream(); ms.WriteByte(1); ms.WriteByte(0);
    ms.Write(BitConverter.GetBytes(1u), 0, 4); ms.Write(BitConverter.GetBytes((uint)b.Length), 0, 4); ms.Write(b, 0, b.Length);
    var bytes = ms.ToArray(); var mem = Marshal.AllocHGlobal(bytes.Length); Marshal.Copy(bytes, 0, mem, bytes.Length);
    var c = new CDS { dwData = (IntPtr)0x52454E50, cbData = bytes.Length, lpData = mem };
    var t = System.Diagnostics.Stopwatch.StartNew(); SendMessageW(h, 0x4A, IntPtr.Zero, ref c); Ms = t.ElapsedMilliseconds; Marshal.FreeHGlobal(mem);
    var n = new CDS(); SendMessageW(h, 0, IntPtr.Zero, ref n); // the app answers first and opens then: wait for that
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
function Shown-Edits($main) {
  $script:edits = @(); [Q]::EnumChildWindows($main, { param($h, $l) $c = New-Object Text.StringBuilder 64; [void][Q]::GetClassNameW($h, $c, 64)
    if ("$c" -eq 'Edit' -and ([Q]::GetWindowLongPtrW($h, -16).ToInt64() -band 0x10000000)) { $script:edits += $h }; $true }, [IntPtr]::Zero) | Out-Null
  $script:edits
}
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

  # A PDF that needs its password ("user"): Save says at once that it cannot, and the page stays.
  $f = Join-Path $Dir 'password.pdf'; [IO.File]::WriteAllBytes($f, [Convert]::FromBase64String('JVBERi0xLjMKJeLjz9MKMSAwIG9iago8PAovUHJvZHVjZXIgPDVjOTJmYzJjZmM+Cj4+CmVuZG9iagoyIDAgb2JqCjw8Ci9UeXBlIC9QYWdlcwovQ291bnQgMQovS2lkcyBbIDQgMCBSIF0KPj4KZW5kb2JqCjMgMCBvYmoKPDwKL1R5cGUgL0NhdGFsb2cKL1BhZ2VzIDIgMCBSCj4+CmVuZG9iago0IDAgb2JqCjw8Ci9UeXBlIC9QYWdlCi9SZXNvdXJjZXMgPDwKPj4KL01lZGlhQm94IFsgMC4wIDAuMCAzMDAgMzAwIF0KL1BhcmVudCAyIDAgUgo+PgplbmRvYmoKNSAwIG9iago8PAovViAyCi9SIDMKL0xlbmd0aCAxMjgKL1AgNDI5NDk2NzI5MgovRmlsdGVyIC9TdGFuZGFyZAovTyA8Y2U2OWU0NGZkNDcxNzU4MjA3NmI4MTA5MTQ4MjllNTc3MTUyYzMxMTBlZTU4MWQ2NWU1M2M2NGE0ZThmNTc4ZD4KL1UgPGYxNmQ4ZDg4NjgxYzIxZWM2NGM2NzM2MjY4NTI0MDc1MjhiZjRlNWU0ZTc1OGE0MTY0MDA0ZTU2ZmZmYTAxMDg+Cj4+CmVuZG9iagp4cmVmCjAgNgowMDAwMDAwMDAwIDY1NTM1IGYgCjAwMDAwMDAwMTUgMDAwMDAgbiAKMDAwMDAwMDA1OSAwMDAwMCBuIAowMDAwMDAwMTE4IDAwMDAwIG4gCjAwMDAwMDAxNjcgMDAwMDAgbiAKMDAwMDAwMDI2MSAwMDAwMCBuIAp0cmFpbGVyCjw8Ci9TaXplIDYKL1Jvb3QgMyAwIFIKL0luZm8gMSAwIFIKL0lEIFsgPDY0MzAzOTYzNjI2MzMzMzQzNDY1NjYzMzY1NjU2MjMwNjE2MzM4NjEzMDMyMzA2MjM4MzgzMzY0MzEzODM2NjY+IDw2NDMwMzk2MzYyNjMzMzM0MzQ2NTY2MzM2NTY1NjIzMDYxNjMzODYxMzAzMjMwNjIzODM4MzM2NDMxMzgzNjY2PiBdCi9FbmNyeXB0IDUgMCBSCj4+CnN0YXJ0eHJlZgo0NzYKJSVFT0YK'))
  Settings 0; $h = Hash $f; $m = Open $null; Show-Ghost $m; [Ipc]::Open($m, $f); $d = Dialog
  [void][Ipc]::SetText([T.VR]::Find($d, 'Edit', $false), 0xC, [IntPtr]::Zero, 'user'); Answer $d 1; [void](Wait-View $m 'pdf'); Use-Pdf $m
  V 1 2 | Out-Null; Drag 10 100 60 200 120
  Cmd $m 4; $d = Dialog 30
  Check 'password PDF: Save shows its message' ($d -ne [IntPtr]::Zero) $true
  Check 'password PDF: Save does not ask for the password' ([T.VR]::Find($d, 'Edit', $false)) 0
  Answer $d 1; Check 'password PDF: one message, then the page' (Dialog 5) 0
  Check 'password PDF: the edit stays' (V 6) 1
  Check 'password PDF: the file is as it was' (Hash $f) $h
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

  # Each viewer as the first one in the split, and a card.
  [IO.File]::WriteAllBytes((Join-Path $Fix 'data-small.bin'), [byte[]](0..255))
  foreach ($k in @(@{ F = 'docx-small.docx'; V = 'preview' }, @{ F = 'csv-small.csv'; V = 'table'; Raw = 1 }, @{ F = 'pdf-small.pdf'; V = 'pdf' }, @{ F = 'data-small.bin'; V = 'gate' })) {
    Settings 0; $m = Open $md; Show-Ghost $m; Cmd $m 80; [Ipc]::Open($m, (Copy-Fixture $k.F))
    Check "live split, then $($k.F): its viewer" (Wait-View $m $k.V) $k.V
    Check "live split, then $($k.F): no empty editor" ([Q]::VisibleEdit($m)) 0
    if ($k.V -ne 'preview') { Check "live split, then $($k.F): no stray preview" ([T.VR]::Find($m, 'RICHEDIT50W', $false)) 0 }
    else { Check 'live split, then DOCX: its text shows' ((Text ([T.VR]::Find($m, 'RICHEDIT50W', $true))).Length -gt 100) $true }
    if ($k.Raw) { Cmd $m 54; Check 'live split, then CSV: the text shows' (Wait-View $m 'text') 'text' }
    Close-App
  }
  # RTF stays in the split, as RTF.
  Settings 0; $m = Open $md; Show-Ghost $m; Cmd $m 80; [Ipc]::Open($m, (Copy-Fixture 'rtf-small.rtf')); Start-Sleep -Milliseconds 500
  $t = Text ([T.VR]::Find($m, 'RICHEDIT50W', $true)); Check 'live split, then RTF: the preview is not its code' "$($t.Length -gt 20) $($t.Contains('\rtf1'))" 'True False'
  Close-App

  # A draft from the session, and a start with another file.
  Settings 1; $f = Join-Path $Dir 'draft.txt'; $g = Join-Path $Dir 'other.txt'; [IO.File]::WriteAllText($f, 'disk'); [IO.File]::WriteAllText($g, 'other')
  $m = Open $f; Show-Ghost $m; Type-Text (Editor $m) 'draft '; [void](Close-Quiet $m); Close-App
  $m = Open $g; Show-Ghost $m; Check 'a start with a file shows the file' (Text ([Q]::VisibleEdit($m))) 'other'
  $tabs = [int64][Q]::SendMessageW($m, 0x8000 + 71, [IntPtr]3, [IntPtr]0); Check 'a start with a file keeps the draft in its tab' $tabs 2
  [Ipc]::Open($m, $f); Start-Sleep -Milliseconds 500; $e = [Q]::VisibleEdit($m); Check 'the draft is there' (Text $e) 'draft disk'
  Type-Text $e 'x'; Cmd $m 16; Check 'undo gives the draft back' (Text $e) 'draft disk'
  Check 'the draft keeps its unsaved mark after undo' ((Title $m).StartsWith('*')) $true
  # A second start sends a file while the close question shows.
  [Q]::PostMessageW($m, $WM_COMMAND, [IntPtr]10, [IntPtr]0) | Out-Null; $d = Dialog 30
  [Ipc]::Open($m, (Copy-Fixture 'csv-small.csv')); Answer $d $YES
  Check 'the question saves the tab that asked' ([IO.File]::ReadAllText($f)) 'draft disk'
  Close-App

  # One file in two panes: a reload shows in both.
  Settings 0; $f = Join-Path $Dir 'both.txt'; [IO.File]::WriteAllText($f, 'old'); $m = Open $f; Show-Ghost $m; Cmd $m 81; Cmd $m 60
  $g = Join-Path $Dir 'both-new.txt'; [IO.File]::WriteAllText($g, 'new text'); Replace-File $f $g; Start-Sleep -Milliseconds 1800
  $texts = Shown-Edits $m | % { Text $_ }
  Check 'two panes of one file: both show the new text' ($texts -join '|') 'new text|new text'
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
  # The middle button in a stroke: the stroke stays one edit.
  V 1 2 | Out-Null; $a = V 17 (100 -bor (90 -shl 16)); $b = V 17 (160 -bor (90 -shl 16)); Mouse 0x201 $a; Mouse 0x200 $b; Mouse 0x207 $b; Mouse 0x202 $b; Mouse 0x202 $b; Start-Sleep -Milliseconds 300
  Check 'image: a middle click in a stroke keeps the edit' ((Title $m).StartsWith('*')) $true
  Cmd $m 4; Cancel-All
  # The right button in a stroke: the stroke goes on.
  $c = V 17 (160 -bor (30 -shl 16)); $a = V 17 (100 -bor (30 -shl 16)); $b = V 17 (120 -bor (30 -shl 16)); $was = V 14 (150 -bor (30 -shl 16))
  Mouse 0x201 $a; Mouse 0x200 $b; [Q]::SendMessageW($script:v, 0x204, [IntPtr]3, [IntPtr]$b) | Out-Null; [Q]::SendMessageW($script:v, 0x205, [IntPtr]1, [IntPtr]$b) | Out-Null; Mouse 0x200 $c; Mouse 0x202 $c; Start-Sleep -Milliseconds 200
  Check 'image: a right click in a stroke keeps the stroke' ((V 14 (150 -bor (30 -shl 16))) -ne $was) $true
  Cmd $m 4; Cancel-All
  # Another program writes the file, and the user keeps this picture.
  $o = Join-Path $Dir 'other.jpg'; Copy-Item (Join-Path $Fix 'image-small.png') $o; Replace-File $f $o; $h = Hash $f
  [Q]::PostMessageW($m, 0x1C, [IntPtr]1, [IntPtr]::Zero) | Out-Null; $d = Dialog 30; Answer $d $NO
  Check 'image: Keep mine is an unsaved picture' (Close-Asks $m) $true
  Cmd $m 4; Cancel-All; Check 'image: Save after Keep mine writes it' ((Hash $f) -ne $h) $true
  Close-App

  # A text that another program changed, and the user keeps this one.
  Settings 0; $f = Join-Path $Dir 'keep.txt'; $g = Join-Path $Dir 'keep-new.txt'; [IO.File]::WriteAllText($f, 'mine'); [IO.File]::WriteAllText($g, 'theirs')
  $m = Open $f; Show-Ghost $m; Replace-File $f $g
  [Q]::PostMessageW($m, 0x1C, [IntPtr]1, [IntPtr]::Zero) | Out-Null; $d = Dialog 30; Answer $d $NO
  Check 'Keep mine: the text is unsaved' ((Title $m).StartsWith('*')) $true
  Type-Text (Editor $m) 'x'; Cmd $m 16; Check 'Keep mine: undo keeps the mark' "$(Text (Editor $m)) $((Title $m).StartsWith('*'))" 'mine True'
  Check 'Keep mine: closing asks' (Close-Asks $m) $true
  Close-App

  # Typing in the second pane only, then the process dies.
  Settings 1; $f = Join-Path $Dir 'pane.txt'; [IO.File]::WriteAllText($f, 'text'); $m = Open $f; Show-Ghost $m; Start-Sleep -Milliseconds 2500; $first = Editor $m; Cmd $m 81
  $second = @(Shown-Edits $m | ? { $_ -ne $first }); Check 'one file in two panes' $second.Count 1; $second = $second[0]
  Type-Text $second 'typed '; Start-Sleep -Milliseconds 3000; Close-App
  $m = Open $null; Show-Ghost $m; Check 'the text typed in the second pane is back after a crash' (Text ([Q]::VisibleEdit($m))) 'typed text'
  Close-App

  # A binary file as text, in two panes.
  Settings 0; $m = Open $f; Show-Ghost $m; Cmd $m 81; [Ipc]::Open($m, (Join-Path $Fix 'data-small.bin')); [void](Wait-View $m 'gate')
  [Q]::PostMessageW($m, 0x8008, [T.VR]::Find($m, 'RENotepadGate', $true), [IntPtr]::Zero) | Out-Null; [void](Wait-View $m 'text')
  $ro = @(Shown-Edits $m | % { [bool]([Q]::GetWindowLongPtrW($_, -16).ToInt64() -band 0x800) }); Check 'a binary file is read-only in each pane' (($ro -contains $false) -or $ro.Count -eq 0) $false
  Close-App

  # Two tabs in the live split, then its end.
  foreach ($off in 80, 82, 54) {
    Settings 0; $m = Open $md; Show-Ghost $m; Cmd $m 80; [Ipc]::Open($m, $f); Start-Sleep -Milliseconds 400; Cmd $m $off; [Ipc]::Open($m, $md); Start-Sleep -Milliseconds 400
    Check "live split ended by command ${off}: the first tab shows its editor" "$([Q]::VisibleEdit($m) -ne [IntPtr]::Zero) $([T.VR]::Find($m, 'RICHEDIT50W', $true))" 'True 0'
    Close-App
  }

  # The session: a chosen encoding, and the active tab after an empty one.
  Settings 1; $f = Join-Path $Dir 'accent.txt'; [IO.File]::WriteAllText($f, "caf$([char]0xE9)"); $m = Open $f '/A'; Show-Ghost $m; $want = Text (Editor $m)
  Check 'the file is read as ANSI' ($want.Length) 5
  [void](Close-Quiet $m); Close-App; $m = Open $null; Show-Ghost $m
  Check 'the session gives the chosen encoding back' ((Text ([Q]::VisibleEdit($m))) -ceq $want) $true
  Close-App
  Settings 1; foreach ($n in 'a', 'b', 'c') { [IO.File]::WriteAllText((Join-Path $Dir "$n.txt"), $n) }
  $m = Open (Join-Path $Dir 'a.txt'); Show-Ghost $m; Cmd $m 1; [Ipc]::Open($m, (Join-Path $Dir 'a.txt')); foreach ($n in 'b', 'c', 'b') { [Ipc]::Open($m, (Join-Path $Dir "$n.txt")) }
  Start-Sleep -Milliseconds 400; [void](Close-Quiet $m); Close-App; $m = Open $null; Show-Ghost $m
  Check 'the session gives the active tab back' (Text ([Q]::VisibleEdit($m))) 'b'
  # A second start with a file that is not there.
  [Ipc]::Open($m, (Join-Path $Dir 'missing.txt')); $d = Dialog 30; Check 'a missing file asks' ($d -ne [IntPtr]::Zero) $true; Answer $d $CANCEL
  Check 'Cancel keeps the window' $script:p.HasExited $false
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
