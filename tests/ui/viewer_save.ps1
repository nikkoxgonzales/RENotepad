# Save never damages the file of a viewer tab. RE:Notepad 0.24.3 and older
# wrote the hidden, empty text editor of a spreadsheet, Word or ZIP tab over
# the file. For each kind of file that a viewer shows, on throwaway copies,
# each way to write must leave the file byte-identical: Save, Save all, Save As,
# Save in a split view, the Save button of the close question, a session
# restore, the "open anyway?" card, /A and /W, and a file that its viewer
# cannot read. Then: real edits of text, CSV and RTF still save.
# Then the features that can reach a file or an editor another way: Command
# search, Reopen closed tab, trim on save with .editorconfig, Convert indentation
# and Tab, the pane headers, a tab or a file shown in a split pane.
# (PDF and image edits: pdf_ribbon.ps1 and image_edit.ps1. Reload: viewer_reload.ps1.)
# Usage: pwsh tests/ui/viewer_save.ps1 [-Exe target\release\RENotepad.exe] [-Only XLSX] [-Shard 2/10]
# -Shard k/n: part k of n of the kinds of files, for parts that run side by side.
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$Only = '*', [string]$Shard = '1/1')
. "$PSScriptRoot\lib.ps1"
. "$PSScriptRoot\viewer_lib.ps1"
$script:failed = $false
$at, $of = $Shard -split '/' | ForEach-Object { [int]$_ }

# Small real files of formats that PowerShell cannot write (raw deflate, base64).
$Packed = @{
  'packed.xls'  = '7VhNaBNBFP5mk21+aNOkpkIrhFCwau1FvXipq9VaBG2rHhQp6LZZMWx+SpJLPWi15igInhQvhV68VL34gx705kGo6EEQhERvehIUPLRZ37xsaqo5NKBFZb4wb968ed/Oy868md19uRgpzd3rLuMn7IEHFSeAljqboBKoNcKgfseRaq32U3EU/ikE/DSRLToet73wyTmU812GhrveZySB91TGMYWRbMaKryMGOQZTyBgGSArcIksIXRxVB8tJlhtY3mHPJyz3suUqywHyLYlTWDRG+na7q/ik1sN9IcjrPmDOW7bsQCeey1V88Zqo+urYl0uaqb+zI+ZtxTxo3oatjJUzUyVEaQLn8dWJA19qmfo0ruzraxcg+7fVdl8D+3XNC8zAOcMLvEgL8qOnmoSjuYSVyy9hSM4uF/I8VLDSVO1PFqZ14HghO2nTdnzAytvxlJmeItto3rRNsg1ms3b+nJU6S+6Hk2kzKHduzvTwqkxv4wxoJZlAO+sRzoMw7eVLtz+/OjIxZpxmywzv7tUzYLMMGw4uSQaRQ9zjWZF9zNjO8jJfdRPr3SyjtHqp7h3rdJWDs+xzhXt7aZxdjNfGljp9K+nFT0cfxoofjG2kLwyXz0cX3hhz6KEzKUF8+ZtFv+gXN29IPDJqtXD3i3csu37ZO/xa2I3dcQ+6diwjyGqEZbUl745YaWnuvZJs0YAtmO1x/QWz5X27oMmWZO902VoDtsZs3WVXZ6bFZWvMjslTWuvAfelKe94PBKGgoKCgoKCgoKDQGIKfZKvP7fLpVHffDHzud51lKhX1meS/xTFk6VegF9MhZKjOYbqp9bMRuqhdS6yRU/teKHGCRs/BxgTHYTe9funNTtT/nzUTw78vhZodv9JMnH94/O8='
  'packed.webp' = 'C/J0c1NhYGAId3UKCAuw8BEHsvXtD3AzsAcsmSSy/j+jguKfeH23L/ZfmRkA'
  'packed.tif'  = '8/TUYhBiZGBo4ORk7xARYmdtcXwYkJGiJs3d7pIkaFETpirW5fo4cMaTJFvp/uMpQpYi05zVJ3mpXJqZsi5Wa4Z3mtHPKdcyzWeeS7u88si7WtsF/hrBv2TZOt0XB2Vs2eVqNNV3RfCrkFdL3VYHrw7LFt21t2xr3LrwN2HSqk1nkzffzBXbHbrtcv62GN3r0kvPvS3aE5tvXn3128/6vQ/yb+iw8fO2Hkk0jKiJU5cEWl6406YtWHXqmdTPkTnP0q1nn88okbL5N9112aXMr1Fz0xbHrr7+ukzadtr15O238sxuz332vnbXg/wK63/i4p3HH36quLPOXX/u2RfFVjH/5ruvBKqt2rvvePHWux/K/8S+V28//fhzVVGAABcDAyMzAzBIGByAmBHKNgBiJiCbGUhPAAowQ8VZgZgNymYCYkFGFjCbA4hFoeIgPWJI5ohD1XABCRmoOAgzgPWBIAA='
  'packed.heic' = 'Y2BgkEkrqSzISM1MZgCC3Mw0QxA7NzMxjYGBsTY3tSSRAQIUM1JyiqBshoLM5BIGNKCUmZMPNsTFgYERCIGAcSGEBgIZIFbOzMxLA/NAoqJATioTlJdRlmwIYvIVZJbkwpX8zSwoKgDSdzMLkvOBdBlQmTMjM0hoAliR3AeGP39//GBg4GdOAOqQcGDkYfz/H6SAGaSCGYTkdjE5JAIltZwYGdFkFig0sk579WTZzh0cGQYKQCFmEMGgmARUzubCeLD4QCfQEuHk/JyivOScCqAoLwNbA1BIJLO4IBXqMwco1kjOSSyAskGON4DSIMD0////DyAaiAUKMisyQYLMHBwcQEoisyAXFsjAcGNtZGJmbQGyVXJTEkGBLKHBuF644at6o/3/p3Nd6/f0rf/REv58vq4/AA=='
}
function Unpack($name, $out) {
  $in = New-Object IO.MemoryStream (, [Convert]::FromBase64String($Packed[$name])); $ms = New-Object IO.MemoryStream
  (New-Object IO.Compression.DeflateStream $in, ([IO.Compression.CompressionMode]::Decompress)).CopyTo($ms); [IO.File]::WriteAllBytes($out, $ms.ToArray())
}
function Make-Ods($out) {
  $z = [IO.Compression.ZipFile]::Open($out, 'Create')
  foreach ($e in @(@('mimetype', 'application/vnd.oasis.opendocument.spreadsheet'), @('META-INF/manifest.xml', '<?xml version="1.0"?><manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0"><manifest:file-entry manifest:full-path="/" manifest:media-type="application/vnd.oasis.opendocument.spreadsheet"/><manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/></manifest:manifest>'),
    @('content.xml', '<?xml version="1.0"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet><table:table table:name="Orders"><table:table-row><table:table-cell office:value-type="string"><text:p>Item</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="string"><text:p>Desk lamp</text:p></table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>'))) {
    $w = New-Object IO.StreamWriter $z.CreateEntry($e[0]).Open(); $w.Write($e[1]); $w.Dispose()
  }
  $z.Dispose()
}

# One feature, on a new window: `$do` runs it, then the hidden editor, the view and the file are as before.
function Hidden($main) { Text ([T.VR]::Find($main, 'Edit', $false)) }
function Feature($name, $do) {
  $script:m = Open $script:file $script:switches; Show-Ghost $m; if ($script:hex) { Cmd $m 54 }
  $v = $script:view; Check "$($script:kind): ${name}: starts in its view" (Wait-View $m $v) $v; $t = Hidden $m
  & $do; Cancel-All
  $want = if ($name -like 'reopen*') { $k.V } else { $v } # a reopened tab opens as the file does
  Check "$($script:kind): ${name}: the view stays" (Wait-View $m $want) $want
  if ($name -notmatch 'pane|reopen') { Check "$($script:kind): ${name}: the text behind the view stays" ((Hidden $m) -ceq $t) $true }
  [T.VR]::Modified($m, $true); Send $m 4; Same "$name, then Save" $script:switches
  Close-App
}
function Tab-Hook($what, $tab = 0) { [Q]::PostMessageW($m, 0x8000 + 71, [IntPtr]$what, [IntPtr]$tab) | Out-Null; Start-Sleep -Milliseconds 500 }
function Header($pane, $op) { [int64][Q]::SendMessageW($m, 0x8000 + 64, [IntPtr]$pane, [IntPtr]$op) }
function Click($at) { foreach ($msg in 0x201, 0x202) { [Q]::PostMessageW($m, $msg, [IntPtr]0, [IntPtr]$at) | Out-Null }; Start-Sleep -Milliseconds 400 }
# View > Command search, the query, Enter on the first row.
function Search-Run($query) {
  [Q]::PostMessageW($m, $WM_COMMAND, [IntPtr]168, [IntPtr]::Zero) | Out-Null
  $box = Wait-Top $script:p.Id 'RENotepadQuickOpen' ([NullString]::Value); Start-Sleep -Milliseconds 300
  $q = [Q]::GetDlgItem($box, 201); [Q]::SendMessageW($q, 0x0C, [IntPtr]::Zero, $query) | Out-Null; Start-Sleep -Milliseconds 200
  $l = [Q]::GetDlgItem($box, 202); $n = [int][Q]::SendMessageW($l, 0x18A, [IntPtr]0, [IntPtr]::Zero); $sb = New-Object Text.StringBuilder ([math]::Max($n, 0) + 1)
  [Q]::SendMessageW($l, 0x189, [IntPtr]0, $sb) | Out-Null; $script:row = ($sb.ToString() -split "`t")[0]
  [Q]::PostMessageW($q, 0x100, [IntPtr]13, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 500
  if ([Q]::Top($script:p.Id, 'RENotepadQuickOpen', [NullString]::Value) -ne [IntPtr]::Zero) { [Q]::PostMessageW($q, 0x100, [IntPtr]27, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 300 }
}
function Features {
  Settings 0
  Feature 'Command search' {
    foreach ($c in 'Duplicate line', 'Time/Date', 'Convert indentation to tabs') { Search-Run ">$c" }
    Search-Run '>Save'; Check "$($script:kind): Command search found Save" $script:row 'Save'
  }
  Feature 'reopen a closed tab' { Cmd $m 1; Tab-Hook 1 0; Cmd $m 167; Cancel-All }
  Feature 'convert indentation and Tab' {
    foreach ($id in 164, 163, 158) { Cmd $m $id }
    $e = [T.VR]::Find($m, 'Edit', $false); [Q]::SendMessageW($e, 0xB1, [IntPtr]0, [IntPtr](-1)) | Out-Null
    if ($script:view -eq 'text') { [Q]::PostMessageW($e, 0x102, [IntPtr]9, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 300 }
    foreach ($id in 161, 160) { Cmd $m $id }
  }
  Feature 'pane headers' {
    Cmd $m 1; Cmd $m 83; Check "$($script:kind): two panes" ((Header 1 0) -ne 0) $true
    Click (Header 0 5); Click (Header 1 5) # each title takes the focus
    $at = 0; foreach ($i in 0, 1) { Click (Header $i 5); if ((Title $m) -like "*$([IO.Path]::GetFileName($script:file))*") { $at = 1 - $i } }
    Click (Header $at 0) # close the pane of the other tab
  }
  Feature 'a tab dropped on a pane' {
    Cmd $m 1; Cmd $m 83; $h = Header 1 5; $x = $h -band 0xFFFF; $y = ($h -shr 16) + 80
    [Q]::SendMessageW($m, 0x8000 + 63, [IntPtr](($y -shl 16) -bor $x), [IntPtr]0x100) | Out-Null; Start-Sleep -Milliseconds 400
    Cmd $m 82
  }
  if (-not $script:switches -and -not $script:hex) {
    # What a file drop on a pane does, by the folder pane's Display in split view.
    Feature 'a file opened in a pane' {
      Close-App; Settings 0; $d2 = Join-Path $Dir 'one'; Remove-Item $d2 -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $d2 | Out-Null
      $script:keep = $script:file; $script:file = Join-Path $d2 ([IO.Path]::GetFileName($keep)); Copy-Item $script:src $script:file
      $script:m = Open $d2; Show-Ghost $m; $tree = [T.VR]::Find($m, 'SysTreeView32', $true)
      $it = [Q]::SendMessageW($tree, 0x110A, [IntPtr]0, [IntPtr]::Zero); [Q]::SendMessageW($tree, 0x110B, [IntPtr]9, $it) | Out-Null
      Cmd $m 217
    }
    $script:file = $script:keep
  }
  # Trim on save by the setting and by .editorconfig, with a last line break asked for.
  Set-ItemProperty $TestKey fTrimOnSave 1 -Type DWord
  $ec = Join-Path (Split-Path $script:file) '.editorconfig'; [IO.File]::WriteAllText($ec, "root = true`n[*]`ntrim_trailing_whitespace = true`ninsert_final_newline = true`nend_of_line = lf`ncharset = utf-16le`n")
  Feature 'trim on save' { Send $m 4; Same 'trim on save' $script:switches }
  Remove-Item $ec
}

$script:src = $null; $script:file = $null; $script:switches = $null; $script:hex = $false; $script:view = $null
# Each check compares with the original bytes. After damage it puts them back and
# starts again: the app asks before it saves over a file that changed under it,
# and that question would hide damage by the next way to save.
function Same($name, $sw, [switch]$closed) {
  Check "$($script:kind): $name" (Hash $script:file) (Hash $script:src)
  if ((Hash $script:file) -ne (Hash $script:src)) {
    Close-App; Copy-Item $script:src $script:file -Force
    if (-not $closed) { $script:m = Open $script:file $sw; Cancel-All }
  }
}
function Settings($auto) {
  Remove-Item $SessionRoot -Recurse -Force -ErrorAction SilentlyContinue
  New-Item $TestKey -Force | Out-Null; Set-ItemProperty $TestKey fAutosave $auto -Type DWord
}
function Send($main, $id) { Cmd $main $id; Cancel-All }

# Save As in the system dialog, over $path: name, Save, Yes to the overwrite question.
Add-Type -Name FD -Namespace T -MemberDefinition @'
[DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr h);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);
[DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, D cb, IntPtr l);
delegate bool D(IntPtr h, IntPtr l);
public static IntPtr NameBox(IntPtr dlg) { IntPtr f = IntPtr.Zero; EnumChildWindows(dlg, (h, l) => { var c = new System.Text.StringBuilder(64); GetClassNameW(h, c, 64); if (c.ToString() == "Edit" && GetDlgCtrlID(h) == 1001) { f = h; return false; } return true; }, IntPtr.Zero); return f; }
'@
function Save-Over($main, $path) {
  [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]5, [IntPtr]::Zero) | Out-Null
  $d = Dialog 40 '#32770'; if ($d -eq [IntPtr]::Zero) { return 'no dialog' }
  Start-Sleep -Milliseconds 700
  $box = [T.FD]::NameBox($d); if ($box -eq [IntPtr]::Zero) { Cancel-All; return 'no name box' }
  [Q]::SendMessageW($box, 0x0C, [IntPtr]::Zero, $path) | Out-Null
  [Q]::PostMessageW($d, $WM_COMMAND, [IntPtr]1, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 900
  $q = Dialog 10 '#32770'
  if ($q -ne [IntPtr]::Zero -and $q -ne $d) { [Q]::PostMessageW($q, 0x466, [IntPtr]6, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 900 } # TDM_CLICK_BUTTON IDYES
  Cancel-All; 'done'
}

try {
  Make-Fixtures $Fix '*-small.*'
  foreach ($n in $Packed.Keys) { Unpack $n (Join-Path $Fix $n) }
  Make-Ods (Join-Path $Fix 'made.ods')
  Copy-Item (Join-Path $PSScriptRoot '..\..\assets\RENotepad.ico') (Join-Path $Fix 'app.ico')
  [IO.File]::WriteAllText((Join-Path $Fix 'broken.png'), 'not an image')
  # Spaces and tabs at the line ends are data in these two.
  [IO.File]::WriteAllText((Join-Path $Fix 'spaces.tsv'), "a`tb`tc`r`n1`t`t`r`n2`tx  `t`r`n   `t`t")
  [IO.File]::WriteAllText((Join-Path $Fix 'spaces.rtf'), "{\rtf1\ansi one `r`ntwo\par`r`n`tthree }")
  [IO.File]::WriteAllBytes((Join-Path $Fix 'data.bin'), [byte[]](0..255 + 0..255))
  $kinds = @(
    @{ N = 'XLSX'; F = 'xlsx-small.xlsx'; V = 'table'; Bin = 1 }, @{ N = 'XLS'; F = 'packed.xls'; V = 'table'; Bin = 1 }, @{ N = 'ODS'; F = 'made.ods'; V = 'table'; Bin = 1 }
    @{ N = 'DOCX'; F = 'docx-small.docx'; V = 'preview'; Bin = 1 }, @{ N = 'ZIP'; F = 'zip-small.zip'; V = 'table'; Bin = 1 }
    @{ N = 'CSV'; F = 'csv-small.csv'; V = 'table' }, @{ N = 'RTF'; F = 'rtf-small.rtf'; V = 'preview' }, @{ N = 'PDF'; F = 'pdf-small.pdf'; V = 'pdf' }
    @{ N = 'TSV'; F = 'spaces.tsv'; V = 'table'; Text = 1 }, @{ N = 'RTF spaces'; F = 'spaces.rtf'; V = 'preview'; Text = 1 }
    @{ N = 'SVG'; F = 'svg-small.svg'; V = 'image' }, @{ N = 'GIF'; F = 'image-small.gif'; V = 'image'; Bin = 1 }, @{ N = 'WEBP'; F = 'packed.webp'; V = 'image'; Bin = 1 }
    @{ N = 'TIFF'; F = 'packed.tif'; V = 'image'; Bin = 1 }, @{ N = 'ICO'; F = 'app.ico'; V = 'image'; Bin = 1 }, @{ N = 'HEIC'; F = 'packed.heic'; V = 'image'; Bin = 1 }
    @{ N = 'broken image'; F = 'broken.png'; V = 'image' }
    @{ N = 'binary'; F = 'data.bin'; V = 'gate'; Bin = 1 }
  )
  $mine = @($kinds) + @{ N = 'edits' } | ? { $_.N -like $Only }; $i = 0; $mine = @($mine | ? { $i++ % $of -eq $at - 1 })
  foreach ($k in $mine | ? { $_.N -ne 'edits' }) {
    $script:kind = $k.N; $script:src = Join-Path $Fix $k.F
    $script:file = Join-Path $Dir "t$([IO.Path]::GetExtension($k.F))"; Copy-Item $src $file -Force
    $ownsText = $k.N -in 'CSV', 'RTF' -or $k.Text # the editor behind the viewer holds the file's text

    Settings 0
    $m = Open $file
    Check "$($k.N): opens in its view" (Wait-View $m $k.V) $k.V
    Send $m 4; Same 'Save'
    foreach ($id in 27, 29) { Send $m $id } # F5 and Ctrl+D meet no hidden editor
    Send $m 4; Same 'Save after F5'
    [T.VR]::Modified($m, $true); Send $m 9; Same 'Save all'
    if (-not $ownsText) {
      # A PDF and a decoded image have a Save As of their own. HEIC decodes only with the HEVC codec.
      $own = $k.V -in 'image', 'pdf' -and $k.N -ne 'broken image'
      Cmd $m 5; $d = Dialog $(if ($own) { 50 } else { 6 }) '#32770'
      if ($k.N -eq 'HEIC') { "NOTE HEIC decodes here: $($d -ne [IntPtr]::Zero)" } else { Check "$($k.N): Save As opens a dialog" ($d -ne [IntPtr]::Zero) $own }
      Cancel-All; Same 'Save As'
    }
    Send $m 83
    if (-not $ownsText) { $e = [Q]::VisibleEdit($m); if ($e -ne [IntPtr]::Zero) { Type-Text $e 'x' } }
    Send $m 4; Same 'Save in a split view'
    [T.VR]::Modified($m, $true)
    [Q]::PostMessageW($m, 0x10, [IntPtr]0, [IntPtr]0) | Out-Null; $d = Dialog 10
    if ($d -ne [IntPtr]::Zero) { Answer $d 6 }
    Cancel-All; Same 'the Save button of the close question'
    Close-App

    Settings 1
    # A changed CSV or RTF text comes back as a draft, in its text: viewer_edits.ps1.
    $m = Open $file; Send $m 27; if ($k.N -notmatch '^(CSV|TSV|RTF)') { [T.VR]::Modified($m, $true) }; Start-Sleep -Milliseconds 2800
    [Q]::PostMessageW($m, 0x10, [IntPtr]0, [IntPtr]0) | Out-Null; [void]$p.WaitForExit(4000); Close-App; Same 'autosave and close' -closed
    $m = Open $null
    Check "$($k.N): the session restores its view" (Wait-View $m $k.V) $k.V
    [T.VR]::Modified($m, $true); Send $m 4; Same 'Save after a session restore'
    Close-App

    Settings 0
    $env:RENOTEPAD_LARGE_FILE_BYTES = '1'
    $m = Open $file; Send $m 4; Same 'Save on the large file card'
    $g = [T.VR]::Find($m, 'RENotepadGate', $true)
    if ($g -ne [IntPtr]::Zero) { [Q]::PostMessageW($m, 0x8008, $g, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 700; Send $m 4; Same 'Save after Open anyway' }
    Close-App

    if ($k.Bin) {
      # The same file cut short: its viewer fails, or the app says so.
      $good = $src; $script:src = Join-Path $Dir 'cut.bin'; $bytes = [IO.File]::ReadAllBytes($good)
      [IO.File]::WriteAllBytes($src, $bytes[0..([int]($bytes.Length / 2))]); Copy-Item $src $file -Force
      $m = Open $file; Cancel-All; Send $m 4; Same 'Save on the broken card'
      $g = [T.VR]::Find($m, 'RENotepadGate', $true)
      if ($g -ne [IntPtr]::Zero) { [Q]::PostMessageW($m, 0x8008, $g, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 700; Cancel-All; Send $m 4; Same 'Save after the viewer failed' }
      Close-App
      $env:RENOTEPAD_LARGE_FILE_BYTES = $null
      $m = Open $file; Cancel-All; Send $m 4; Same 'Save on a broken file'; Close-App
      $script:src = $good; Copy-Item $src $file -Force
      foreach ($sw in '/A', '/W') {
        $m = Open $file $sw; $e = [Q]::VisibleEdit($m)
        if ($e -ne [IntPtr]::Zero) { Type-Text $e 'x' }
        Send $m 4; Same "Save after $sw" $sw
        if ($sw -eq '/A' -and $k.N -in 'XLSX', 'binary') { Check "$($k.N): the Save As dialog ran" (Save-Over $m $file) 'done'; Same "Save As over itself after $sw" $sw }
        Close-App
      }
    }
    $env:RENOTEPAD_LARGE_FILE_BYTES = $null
    $script:view = $k.V; Features
    if ($k.N -eq 'XLSX') { $script:kind = 'XLSX /A'; $script:switches = '/A'; $script:view = 'text'; Features; $script:kind = $k.N; $script:switches = $null }
    if ($k.N -eq 'GIF') { $script:kind = 'GIF hex'; $script:hex = $true; $script:view = 'text'; Features; $script:kind = $k.N; $script:hex = $false }
    if ($k.N -eq 'binary') {
      $m = Open $file; $g = [T.VR]::Find($m, 'RENotepadGate', $true)
      [Q]::PostMessageW($m, 0x800B, $g, [IntPtr]::Zero) | Out-Null; Start-Sleep -Milliseconds 700
      Check 'hex: shown' ((Text ([Q]::VisibleEdit($m))).StartsWith('00000000  00 01 02')) $true
      Send $m 27; Send $m 4; Same 'Save in the hex view'
      [T.VR]::Modified($m, $true); Send $m 9; Same 'Save all in the hex view'
      Check 'hex: the Save As dialog ran' (Save-Over $m $file) 'done'; Same 'Save As over itself in the hex view'
      Close-App
    }
  }

  # What must still work.
  if ($mine.N -contains 'edits') {
    Settings 0
    foreach ($t in @(@{ N = 'text'; F = 'note.txt'; T = "one`r`ntwo`r`n" }, @{ N = 'CSV'; F = 'edit.csv'; T = "a,b`r`n1,2`r`n"; Raw = 1 }, @{ N = 'RTF'; F = 'edit.rtf'; T = '{\rtf1\ansi hello}'; Raw = 1 }, @{ N = 'SVG'; F = 'edit.svg'; T = '<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>'; Raw = 1 })) {
      $f = Join-Path $Dir $t.F; [IO.File]::WriteAllText($f, $t.T)
      $m = Open $f; if ($t.Raw) { Cmd $m 54 }
      Type-Text ([Q]::VisibleEdit($m)) 'X'; Cmd $m 4
      Check "$($t.N): a real edit still saves" ([IO.File]::ReadAllText($f)) ('X' + $t.T)
      if ($t.N -eq 'CSV') { Cmd $m 54; Cmd $m 4; Check 'CSV: Save in the table view keeps the edit' ([IO.File]::ReadAllText($f)) ('X' + $t.T) }
      if ($t.N -eq 'text') { Type-Text ([Q]::VisibleEdit($m)) 'Y'; Check 'text: the Save As dialog ran' (Save-Over $m $f) 'done'; Check 'text: Save As over itself still saves' ([IO.File]::ReadAllText($f)) "XY$($t.T)" }
      Close-App
    }
  }
} finally {
  $env:RENOTEPAD_LARGE_FILE_BYTES = $null
  Clean-Up
}
if ($script:failed) { exit 1 }
