# The seven languages in the menus, Settings, the status bar and the dialogs, light and
# dark: each menu has the items of the English one with its own words, no two items of
# one menu share an access key, the key names stay, no text is empty or has a "{" left,
# each menu fits on the screen, and each dialog opens in the language and the theme.
# -ShotDir gets one sheet for each language and theme: look at it for text that is cut.
# Usage: pwsh tests/ui/languages.ps1 [-Exe target\release\RENotepad.exe] [-ShotDir dir]
param([string]$Exe = (Join-Path $PSScriptRoot '..\..\target\debug\RENotepad.exe'), [string]$ShotDir = (Join-Path $env:TEMP 'renotepad-languages'))
if (-not $env:RENOTEPAD_HIDDEN) { & "$PSScriptRoot\hidden.ps1" $PSCommandPath -Exe $Exe -ShotDir $ShotDir; exit $LASTEXITCODE }
. "$PSScriptRoot\app_lib.ps1"
Add-Type @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Menus {
  [DllImport("user32.dll")] static extern int GetMenuItemCount(IntPtr m);
  [DllImport("user32.dll")] static extern IntPtr GetSubMenu(IntPtr m, int pos);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetMenuStringW(IntPtr m, uint id, StringBuilder s, int max, uint flags);
  // Each item as "level text"; the menus one after another, with "=" between them.
  public static string[] All(IntPtr m) { var l = new List<string>(); Add(m, l); return l.ToArray(); }
  static void Add(IntPtr m, List<string> l) {
    int n = GetMenuItemCount(m); var subs = new List<IntPtr>(); l.Add("=");
    for (int i = 0; i < n; i++) { var s = new StringBuilder(300); GetMenuStringW(m, (uint)i, s, 300, 0x400); if (s.Length > 0) l.Add(s.ToString()); var x = GetSubMenu(m, i); if (x != IntPtr.Zero) subs.Add(x); }
    foreach (var x in subs) Add(x, l);
  }
}
'@
$Bar = [ordered]@{ File = 10; Edit = 11; View = 12; Settings = 3 }
$Dialogs = [ordered]@{ goto = @(25, 'RENotepadDialog'); about = @(48, 'RENotepadDialog'); opacity = @(92, 'RENotepadDialog'); assoc = @(63, $null); image = @(150, 'RENotepadDialog'); find = @(21, '#32770'); replace = @(24, '#32770'); command = @(168, 'RENotepadQuickOpen'); outline = @(96, 'RENotepadOutline') }
function Add-Shot($h, $name) { $f = Join-Path $Dir "s$($script:shots.Count).png"; Snap $h $f; $script:shots += $f }
function Open-Menu($k) { $at = Button-At $main $Bar[$k]; [Q]::PostMessageW($main, 0x201, [IntPtr]1, $at) | Out-Null; Wait-For { $script:pop = [Q]::Top($p.Id, '#32768', [NullString]::Value); $pop -ne [IntPtr]::Zero -and [Q]::IsWindowVisible($pop) } 3; Start-Sleep -Milliseconds 250; [Q]::PostMessageW($main, 0x202, [IntPtr]::Zero, $at) | Out-Null }
function Close-Menu { [Q]::PostMessageW($main, 0x100, [IntPtr]0x1B, [IntPtr]::Zero) | Out-Null; [Q]::PostMessageW($main, 0x1F, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null; Wait-For { $x = [Q]::Top($p.Id, '#32768', [NullString]::Value); $x -eq [IntPtr]::Zero -or -not [Q]::IsWindowVisible($x) } 3; Start-Sleep -Milliseconds 100 }
# The pictures side by side in rows of at most 2600 px.
function Sheet($out) {
  $b = $script:shots | ForEach-Object { [Drawing.Bitmap]::new($_) }; $x = 0; $y = 0; $row = 0
  $at = foreach ($i in $b) { if ($x + $i.Width -gt 2600) { $x = 0; $y += $row + 10; $row = 0 }; , @($x, $y); $x += $i.Width + 10; $row = [Math]::Max($row, $i.Height) }
  $s = New-Object Drawing.Bitmap 2600, ($y + $row); $g = [Drawing.Graphics]::FromImage($s); $g.Clear([Drawing.Color]::Gray)
  for ($i = 0; $i -lt $b.Count; $i++) { $g.DrawImage($b[$i], $at[$i][0], $at[$i][1], $b[$i].Width, $b[$i].Height) }
  $g.Dispose(); $s.Save($out); $s.Dispose(); $b | ForEach-Object Dispose; Remove-Item $script:shots; $script:shots = @()
}
New-Item -ItemType Directory -Force $ShotDir | Out-Null
$script:shots = @(); $en = @{}; $enTitle = @{}
try {
  $md = File 'notes.md' "# One`r`n`r`ntext`r`n`r`n## Two`r`n"
  Start-App $md 1200 720
  $screen = New-Object int[] 4; [Q]::GetWindowRect($main, $screen) | Out-Null
  Add-Type -AssemblyName System.Windows.Forms; $high = [Windows.Forms.SystemInformation]::VirtualScreen.Height
  foreach ($theme in 'dark', 'light') {
    if ($theme -eq 'light') { Cmd $main 44 }
    foreach ($lang in $Langs.Keys) {
      Cmd $main $Langs[$lang]; Start-Sleep -Milliseconds 300; $n = "$lang $theme"
      Add-Shot $main
      Check "$($n): the window has the theme" (((Colors $main).Light -gt 128) -eq ($theme -eq 'light')) $true
      if ($lang -eq 'en') { $enStatus = Status }
      foreach ($k in $Bar.Keys) {
        Open-Menu $k
        $t = [Menus]::All([Q]::SendMessageW($pop, 0x1E1, [IntPtr]::Zero, [IntPtr]::Zero)); $r = New-Object int[] 4; [Q]::GetWindowRect($pop, $r) | Out-Null
        Add-Shot $pop
        Check "$($n): the $k menu fits on the screen" ($r[3] - $r[1] -gt 100 -and $r[3] - $r[1] -le $high) $true
        Check "$($n): the $k menu has the theme" (((Colors $pop).Light -gt 128) -eq ($theme -eq 'light')) $true
        Close-Menu
        if ($theme -eq 'light') { continue }
        if ($lang -eq 'en') { $en[$k] = $t }
        Check "$($n): the $k menu has the items of the English one" $t.Count $en[$k].Count
        Check "$($n): no '{' in $k" (@($t -match '[{}]').Count) 0
        $twice = foreach ($m in (($t -join "`n") -split '(?m)^=$')) { [regex]::Matches(($m -split "`n" | ForEach-Object { ($_ -split "`t")[0] } | Out-String), '&([^&\s])') | ForEach-Object { $_.Groups[1].Value.ToUpper() } | Group-Object | Where-Object Count -gt 1 | ForEach-Object Name }
        Check "$($n): no access key two times in one menu of $k" ($twice -join ',') ''
        if ($lang -ne 'en' -and $t.Count -eq $en[$k].Count) {
          $same = @(for ($i = 0; $i -lt $t.Count; $i++) { if ($t[$i] -match '\p{L}{4,}' -and ($t[$i] -split "`t")[0].Replace('&', '') -eq ($en[$k][$i] -split "`t")[0].Replace('&', '')) { ($t[$i] -split "`t")[0] } })
          Check "$($n): most of $k is in the language ($($same -join '; '))" ($same.Count -lt $t.Count * 0.3) $true
          Check "$($n): each shortcut of $k stays" (@($t -match "`t").Count) (@($en[$k] -match "`t").Count)
        }
      }
      if ($lang -ne 'en' -and $theme -eq 'dark') { Check "$($n): the status bar is in the language ($(Status))" ((Status) -ne $enStatus) $true }
      foreach ($k in $Dialogs.Keys) {
        [Q]::PostMessageW($main, $WM_COMMAND, [IntPtr]$Dialogs[$k][0], [IntPtr]::Zero) | Out-Null
        Wait-For { @([W]::Tops($p.Id)).Count -gt 0 } 4; Start-Sleep -Milliseconds 350
        $d = @([W]::Tops($p.Id))[0]
        Check "$($n): the $k dialog opens" ($null -ne $d) $true
        if (-not $d) { continue }
        Add-Shot $d
        $title = "$(Title $d) $((Kids 'Button' $d | ForEach-Object { $_ } | ForEach-Object { Title $_ }) -join ' ') $((Kids 'Static' $d | ForEach-Object { $_ } | ForEach-Object { Title $_ }) -join ' ')"
        if ($lang -eq 'en') { $enTitle[$k] = $title } elseif ($title.Trim() -and $k -ne 'about') { # About has a name as its title and draws its text
          Check "$($n): the $k dialog is in the language" ($title -ne $enTitle[$k]) $true }
        Check "$($n): the $k dialog has the theme" (((Colors $d).Light -gt 128) -eq ($theme -eq 'light')) $true
        [Q]::PostMessageW($d, $WM_CLOSE, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null
        Wait-For { @([W]::Tops($p.Id)).Count -eq 0 } 3
        if (@([W]::Tops($p.Id)).Count) { Key $d 0x1B; [Q]::PostMessageW($d, $WM_COMMAND, [IntPtr]2, [IntPtr]::Zero) | Out-Null; Wait-For { @([W]::Tops($p.Id)).Count -eq 0 } 3 }
        Check "$($n): and closes" (@([W]::Tops($p.Id)).Count) 0
      }
      Sheet (Join-Path $ShotDir "$lang-$theme.png")
      if ($p.HasExited) { throw "The window is gone at $n" }
    }
  }
} finally { Clean-Up }
if ($script:failed) { exit 1 }
