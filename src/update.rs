//! Update check and durable one-click in-app updater.
//!
//! Update check resolves the latest release tag first via an HTTPS HEAD/GET
//! redirect check on `https://github.com/<repo>/releases/latest` (avoiding
//! GitHub's 60 req/hr REST API rate limit on shared IPs), with automatic
//! fallback to `https://api.github.com/repos/<repo>/releases/latest`.
//!
//! When the user chooses "Update now", the updater detects the current install
//! mode (per-user Inno Setup, all-users Inno Setup / Program Files, or
//! portable), writes a self-contained PowerShell script plus a .cmd fallback
//! under `%TEMP%`, and launches it via `pwsh` -> `powershell` -> `cmd` ->
//! browser fallback (`ShellExecuteW`).

use crate::wide;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM, WPARAM};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::Win32::System::Registry::{
    RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_APP};

pub const REPO: &str = "nikkoxgonzales/RENotepad";
const TRUSTED_REPO_PREFIX: &str = "https://github.com/nikkoxgonzales/RENotepad/";
const INNO_UNINSTALL_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{9562D408-3BDB-4707-8F3C-5AD893972561}_is1";
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// Posted to the main window: wParam = 1 for a check the user asked for,
/// lParam = Box<Outcome> to take back with `Box::from_raw`.
pub const WM_UPDATE_RESULT: u32 = WM_APP + 1;

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases/latest")
}

pub enum Outcome {
    UpToDate,
    Available { version: String, tag: String, url: String },
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    PerUserInstaller,
    AllUsersInstaller,
    Portable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Arch {
    X64,
    Arm64,
}

pub fn current_arch() -> Arch {
    #[cfg(target_arch = "aarch64")]
    {
        Arch::Arm64
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        Arch::X64
    }
}

/// Start a check; the answer arrives as WM_UPDATE_RESULT.
pub fn check_async(hwnd: HWND, manual: bool) {
    let target = hwnd as usize;
    std::thread::spawn(move || {
        // A test hook: point the check at another repo.
        let repo = std::env::var("RENOTEPAD_UPDATE_REPO").unwrap_or_else(|_| REPO.to_string());
        let outcome = match latest(&repo) {
            Ok((tag, url)) if is_newer(&tag, current()) => Outcome::Available {
                version: tag.trim_start_matches(['v', 'V']).to_string(),
                tag,
                url,
            },
            Ok(_) => Outcome::UpToDate,
            Err(e) => Outcome::Failed(e),
        };
        let ptr = Box::into_raw(Box::new(outcome));
        if unsafe { PostMessageW(target as HWND, WM_UPDATE_RESULT, manual as WPARAM, ptr as LPARAM) } == 0 {
            drop(unsafe { Box::from_raw(ptr) }); // the window is gone
        }
    });
}

fn is_valid_repo(repo: &str) -> bool {
    let mut parts = repo.split('/');
    let (Some(owner), Some(name), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let valid_part = |s: &str| {
        !s.is_empty()
            && s != "."
            && s != ".."
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    valid_part(owner) && valid_part(name)
}

/// (tag, release page) of the latest release of `repo`.
/// Tries the zero-rate-limit `/releases/latest` redirect first, then falls back
/// to the GitHub REST API.
pub fn latest(repo: &str) -> Result<(String, String), String> {
    if !is_valid_repo(repo) {
        return Err("Invalid update repository name.".into());
    }
    if let Ok(found) = latest_via_redirect(repo) {
        return Ok(found);
    }
    latest_via_api(repo)
}

fn latest_via_redirect(repo: &str) -> Result<(String, String), String> {
    let path = format!("/{repo}/releases/latest");
    // Prefer HEAD to minimize bytes transferred; fall back to GET if HEAD is rejected.
    let loc = match head_or_get_redirect("github.com", &path, "HEAD") {
        Ok(Some(loc)) => Some(loc),
        Ok(None) | Err(_) => head_or_get_redirect("github.com", &path, "GET")?,
    };
    let loc = loc.ok_or_else(|| "No redirect location header found.".to_string())?;
    parse_redirect_location(&loc, repo).ok_or_else(|| "Redirect did not point to a release tag.".to_string())
}

fn latest_via_api(repo: &str) -> Result<(String, String), String> {
    let body = get("api.github.com", &format!("/repos/{repo}/releases/latest"))?;
    let tag = json_string(&body, "tag_name").ok_or("The reply had no version in it.")?;
    Ok((tag, release_url(json_string(&body, "html_url"))))
}

/// Parse a GitHub `Location` header from `/<repo>/releases/latest` into
/// `(tag, release_page_url)`. Accepts either an absolute `https://github.com/...`
/// URL or a relative `/<repo>/releases/tag/<tag>` path.
pub fn parse_redirect_location(location: &str, repo: &str) -> Option<(String, String)> {
    let loc = location.trim();
    if loc.is_empty() || loc.chars().any(|c| c.is_control() || matches!(c, '"' | ' ')) {
        return None;
    }

    let path = if let Some(rest) = loc.strip_prefix("https://github.com/") {
        rest
    } else {
        let rest = loc.strip_prefix('/')?;
        // Reject protocol-relative URLs like //evil.example/...
        if rest.starts_with('/') {
            return None;
        }
        rest
    };

    // Strip query string and fragment before extracting the tag segment.
    let clean_path = path.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    let marker = "/releases/tag/";
    let idx = clean_path.find(marker)?;
    let path_repo = &clean_path[..idx];
    if !path_repo.eq_ignore_ascii_case(repo) {
        return None;
    }
    let tag = &clean_path[idx + marker.len()..];
    if !is_valid_tag(tag) {
        return None;
    }
    let url = release_url(Some(format!("https://github.com/{path_repo}/releases/tag/{tag}")));
    Some((tag.to_string(), url))
}

fn is_valid_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 128
        && !tag.contains("..")
        && !tag.contains(['/', '\\', '"', '\'', ' ', '\t', '\r', '\n', '?','#', '&', '|', ';', '$', '`'])
        && !tag.chars().any(|c| c.is_control())
}

/// The page the release link / browser fallback opens. It goes to ShellExecute,
/// so anything that isn't a GitHub web address falls back to the releases page.
pub fn release_url(html_url: Option<String>) -> String {
    html_url
        .filter(|u| u.starts_with("https://github.com/") && !u.chars().any(|c| c.is_control() || matches!(c, '"' | ' ')))
        .unwrap_or_else(releases_page)
}

/// Strict allow-list for binary/checksum downloads performed by the updater.
pub fn is_trusted_download_url(url: &str) -> bool {
    url.starts_with(TRUSTED_REPO_PREFIX)
        && !url.contains("..")
        && !url.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | ' ' | '`' | ';' | '|' | '&'))
}

/// Is release tag `latest` ("v1.2.3") newer than `current` ("1.2.0")?
pub fn is_newer(latest: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        let v = v.trim().trim_start_matches(['v', 'V']);
        let core = v.split(['-', '+']).next().unwrap_or("");
        core.split('.').map(|p| p.parse().unwrap_or(0)).collect()
    }
    let (mut a, mut b) = (parts(latest), parts(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Release asset filename matching `scripts/package.ps1`.
pub fn asset_name(mode: InstallMode, version: &str, arch: Arch) -> String {
    let ver = version.trim().trim_start_matches(['v', 'V']);
    let suffix = match arch {
        Arch::X64 => "",
        Arch::Arm64 => "-arm64",
    };
    match mode {
        InstallMode::Portable => format!("RENotepad-{ver}{suffix}-portable.zip"),
        InstallMode::PerUserInstaller | InstallMode::AllUsersInstaller => {
            format!("RENotepad-{ver}{suffix}-setup.exe")
        }
    }
}

/// Build and validate the `(asset_name, asset_url, sums_url)` tuple for the
/// official repository only.
pub fn download_urls(tag: &str, version: &str, mode: InstallMode, arch: Arch) -> Result<(String, String, String), String> {
    let tag = tag.trim();
    if !is_valid_tag(tag) {
        return Err("Invalid release tag.".into());
    }
    let ver = version.trim().trim_start_matches(['v', 'V']);
    if !is_valid_tag(ver) {
        return Err("Invalid release version.".into());
    }
    let asset = asset_name(mode, ver, arch);
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    let asset_url = format!("{base}/{asset}");
    let sums_url = format!("{base}/SHA256SUMS.txt");
    if !is_trusted_download_url(&asset_url) || !is_trusted_download_url(&sums_url) {
        return Err("Download URL failed repository validation.".into());
    }
    Ok((asset, asset_url, sums_url))
}

fn normalize_win_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

fn is_same_or_child_dir(dir: &str, parent: &str) -> bool {
    if parent.is_empty() {
        return false;
    }
    dir == parent || (dir.starts_with(parent) && dir.as_bytes().get(parent.len()) == Some(&b'\\'))
}

/// Pure install-mode classifier for testability.
pub fn detect_install_mode_from(
    exe_path: &Path,
    hkcu_install_dir: Option<&Path>,
    hklm_install_dir: Option<&Path>,
    program_files_dirs: &[PathBuf],
) -> InstallMode {
    let Some(exe_dir_raw) = exe_path.parent() else {
        return InstallMode::Portable;
    };
    let exe_dir = normalize_win_path(exe_dir_raw);
    if exe_dir.is_empty() {
        return InstallMode::Portable;
    }
    if let Some(hkcu) = hkcu_install_dir {
        if exe_dir == normalize_win_path(hkcu) {
            return InstallMode::PerUserInstaller;
        }
    }
    if let Some(hklm) = hklm_install_dir {
        if exe_dir == normalize_win_path(hklm) {
            return InstallMode::AllUsersInstaller;
        }
    }
    for pf in program_files_dirs {
        let pf_norm = normalize_win_path(pf);
        if is_same_or_child_dir(&exe_dir, &pf_norm) {
            return InstallMode::AllUsersInstaller;
        }
    }
    InstallMode::Portable
}

fn read_reg_string(root: HKEY, subkey: &str, value_name: &str) -> Option<PathBuf> {
    let subkey_w = wide(subkey);
    let value_w = wide(value_name);
    let mut bytes = 0u32;
    let status = unsafe {
        RegGetValueW(
            root,
            subkey_w.as_ptr(),
            value_w.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut bytes,
        )
    };
    if status != 0 || bytes < 2 {
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            root,
            subkey_w.as_ptr(),
            value_w.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]);
    let trimmed = s.trim();
    if trimmed.is_empty() { None } else { Some(PathBuf::from(trimmed)) }
}

pub fn detect_install_mode() -> InstallMode {
    // The portable swap replaces only the exe: portable.ini and the session stay.
    if crate::portable::on() {
        return InstallMode::Portable;
    }
    let Ok(exe_path) = std::env::current_exe() else {
        return InstallMode::Portable;
    };
    let hkcu = read_reg_string(HKEY_CURRENT_USER, INNO_UNINSTALL_KEY, "InstallLocation");
    let hklm = read_reg_string(HKEY_LOCAL_MACHINE, INNO_UNINSTALL_KEY, "InstallLocation");
    let mut pf_dirs = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Ok(val) = std::env::var(var) {
            if !val.trim().is_empty() {
                pf_dirs.push(PathBuf::from(val));
            }
        }
    }
    detect_install_mode_from(&exe_path, hkcu.as_deref(), hklm.as_deref(), &pf_dirs)
}

/// Parameters needed to render the self-contained updater scripts.
#[derive(Debug, Clone)]
pub struct UpdaterPlan {
    pub pid: u32,
    pub mode: InstallMode,
    pub version: String,
    pub exe_path: PathBuf,
    pub asset_name: String,
    pub asset_url: String,
    pub sums_url: String,
    pub release_page_url: String,
    pub ps1_path: PathBuf,
    pub cmd_path: PathBuf,
}

/// Escape a string as a PowerShell single-quoted literal.
pub fn ps_single_quote(s: &str) -> String {
    let clean = s.replace(['\r', '\n', '\0'], "");
    format!("'{}'", clean.replace('\'', "''"))
}

/// Escape a string for safe assignment inside `set "VAR=..."` in a .cmd script.
pub fn cmd_escape_value(s: &str) -> String {
    s.replace(['\r', '\n', '\0', '"'], "").replace('%', "%%")
}

/// Generate the self-contained PowerShell updater script (`%TEMP%\renotepad-update-<pid>.ps1`).
pub fn build_ps1_script(plan: &UpdaterPlan) -> String {
    let mode_str = match plan.mode {
        InstallMode::PerUserInstaller => "per-user",
        InstallMode::AllUsersInstaller => "all-users",
        InstallMode::Portable => "portable",
    };
    let exe_q = ps_single_quote(&plan.exe_path.to_string_lossy());
    let ver_q = ps_single_quote(&plan.version);
    let asset_q = ps_single_quote(&plan.asset_name);
    let asset_url_q = ps_single_quote(&plan.asset_url);
    let sums_url_q = ps_single_quote(&plan.sums_url);
    let rel_url_q = ps_single_quote(&plan.release_page_url);
    let cmd_q = ps_single_quote(&plan.cmd_path.to_string_lossy());
    let trusted_q = ps_single_quote(TRUSTED_REPO_PREFIX);

    format!(
        r#"# RE:Notepad self-contained updater
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$TargetPid      = {pid}
$Mode           = '{mode_str}'
$TargetVersion  = {ver_q}
$ExePath        = {exe_q}
$AssetName      = {asset_q}
$AssetUrl       = {asset_url_q}
$SumsUrl        = {sums_url_q}
$ReleasePageUrl = {rel_url_q}
$CmdScriptPath  = {cmd_q}
$TrustedPrefix  = {trusted_q}

$Host.UI.RawUI.WindowTitle = "RE:Notepad Updater v$TargetVersion"

try {{
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
}} catch {{}}

function Write-Step([string]$Msg) {{ Write-Host "[RENotepad] $Msg" -ForegroundColor Cyan }}
function Write-Ok([string]$Msg)   {{ Write-Host "[RENotepad] $Msg" -ForegroundColor Green }}
function Write-Err([string]$Msg)  {{ Write-Host "[RENotepad] ERROR: $Msg" -ForegroundColor Red }}

function Assert-TrustedUrl([string]$Url) {{
  if (-not $Url.StartsWith($TrustedPrefix, [System.StringComparison]::Ordinal)) {{
    throw "Refusing to download from untrusted URL: $Url"
  }}
}}

{progress}
function Get-ExpectedHash([string]$SumsPath, [string]$Name) {{
  foreach ($line in (Get-Content -LiteralPath $SumsPath)) {{
    if ($line -match '^\s*([0-9a-fA-F]{{64}})\s+\*?(.+?)\s*$') {{
      if ($Matches[2].Trim() -ieq $Name) {{
        return $Matches[1].ToUpperInvariant()
      }}
    }}
  }}
  return $null
}}

$tmpDir = Join-Path $env:TEMP ("renotepad-upd-$TargetPid-" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
$bakPath = "$ExePath.bak"
$movedToBak = $false
$ui = New-Progress $TargetVersion

# After an error or Ctrl+C between the two moves of the exe: the old one is back.
function Restore-OldExe {{
  if ($movedToBak -and (Test-Path -LiteralPath $bakPath) -and -not (Test-Path -LiteralPath $ExePath)) {{
    Move-Item -LiteralPath $bakPath -Destination $ExePath -Force -ErrorAction SilentlyContinue
  }}
}}

try {{
  if (-not $ui.On) {{ Write-Step "Updating RE:Notepad to v$TargetVersion ($Mode)..." }}
  Assert-TrustedUrl $AssetUrl
  Assert-TrustedUrl $SumsUrl

  New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null
  $assetPath = Join-Path $tmpDir $AssetName
  $sumsPath  = Join-Path $tmpDir 'SHA256SUMS.txt'

  Set-Step $ui 'Downloading' "Downloading $AssetName..."
  Save-Download $ui $AssetUrl $assetPath -ShowAmount

  Set-Step $ui 'Verifying' "Downloading SHA256SUMS.txt..."
  Save-Download $ui $SumsUrl $sumsPath

  $expectedHash = Get-ExpectedHash $sumsPath $AssetName
  if (-not $expectedHash) {{
    throw "Checksum entry for $AssetName not found in SHA256SUMS.txt."
  }}
  $actualHash = (Get-FileHash -LiteralPath $assetPath -Algorithm SHA256).Hash.ToUpperInvariant()
  if ($actualHash -ne $expectedHash) {{
    throw "SHA-256 verification failed for $AssetName (expected $expectedHash, got $actualHash)."
  }}
  $ui.Detail = 'SHA-256'
  if (-not $ui.On) {{ Write-Ok "SHA-256 verified." }}

  Set-Step $ui 'Closing RE:Notepad' "Waiting for RE:Notepad (PID $TargetPid) to close..."
  $deadline = (Get-Date).AddSeconds(30)
  while ((Get-Date) -lt $deadline) {{
    $proc = Get-Process -Id $TargetPid -ErrorAction SilentlyContinue
    if (-not $proc) {{ break }}
    Update-Progress $ui
    Start-Sleep -Milliseconds 30
  }}
  if (Get-Process -Id $TargetPid -ErrorAction SilentlyContinue) {{
    throw "Timed out waiting for RE:Notepad (PID $TargetPid) to exit."
  }}
  Start-Sleep -Milliseconds 300

  if ($Mode -eq 'per-user') {{
    Set-Step $ui 'Installing' "Installing update silently..."
    $innoArgs = @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-', '/CURRENTUSER')
    $code = Invoke-Setup $ui @{{ FilePath = $assetPath; ArgumentList = $innoArgs }}
    if ($code -ne 0) {{
      throw "Installer exited with code $code."
    }}
    Set-Step $ui 'Starting RE:Notepad' "Update installed. Relaunching RE:Notepad..." Green
    $launchExe = if (Test-Path -LiteralPath $ExePath) {{ $ExePath }} else {{ Join-Path $env:LOCALAPPDATA 'Programs\RENotepad\RENotepad.exe' }}
    if (Test-Path -LiteralPath $launchExe) {{
      Start-Process -FilePath $launchExe
    }}
  }} elseif ($Mode -eq 'all-users') {{
    Set-Step $ui 'Installing' "Launching installer (elevation may be requested)..."
    $code = Invoke-Setup $ui @{{ FilePath = $assetPath; ArgumentList = @('/SP-', '/NORESTART'); Verb = 'RunAs' }}
    if ($code -ne 0) {{
      throw "Installer exited with code $code."
    }}
    Set-Step $ui 'Starting RE:Notepad' "Update installed. Relaunching RE:Notepad..." Green
    if (Test-Path -LiteralPath $ExePath) {{
      Start-Process -FilePath $ExePath
    }}
  }} else {{
    Set-Step $ui 'Installing' "Extracting portable archive..."
    $extractDir = Join-Path $tmpDir 'extract'
    Expand-Archive -LiteralPath $assetPath -DestinationPath $extractDir -Force
    $srcExe = Get-ChildItem -LiteralPath $extractDir -Filter 'RENotepad.exe' -Recurse | Select-Object -First 1
    if (-not $srcExe) {{
      throw "RENotepad.exe not found inside $AssetName."
    }}
    Set-Step $ui 'Installing' "Backing up current executable and swapping in v$TargetVersion..."
    if (Test-Path -LiteralPath $bakPath) {{
      Remove-Item -LiteralPath $bakPath -Force
    }}
    $swapped = $false
    for ($attempt = 1; $attempt -le 10; $attempt++) {{
      try {{
        Move-Item -LiteralPath $ExePath -Destination $bakPath -Force
        $movedToBak = $true
        $swapped = $true
        break
      }} catch {{
        if ($attempt -eq 10) {{ throw }}
        Start-Sleep -Milliseconds 300
      }}
    }}
    if (-not $swapped) {{
      throw "Could not back up $ExePath."
    }}
    Move-Item -LiteralPath $srcExe.FullName -Destination $ExePath -Force
    $movedToBak = $false
    Remove-Item -LiteralPath $bakPath -Force -ErrorAction SilentlyContinue
    $licenseFile = Get-ChildItem -LiteralPath $extractDir -Filter 'LICENSE*' -Recurse | Select-Object -First 1
    if ($licenseFile) {{
      $targetDir = Split-Path -Parent $ExePath
      Copy-Item -LiteralPath $licenseFile.FullName -Destination (Join-Path $targetDir $licenseFile.Name) -Force -ErrorAction SilentlyContinue
    }}
    Set-Step $ui 'Starting RE:Notepad' "Portable update complete. Relaunching RE:Notepad..." Green
    Start-Process -FilePath $ExePath
  }}
  Stop-Progress $ui
  if ($ui.On) {{
    Write-Host ''
    Write-Host "  RE:Notepad v$TargetVersion is ready." -ForegroundColor Green
    Write-Host "  Place: $ExePath"
    # The app runs already. This window closes after a moment to read.
    Start-Sleep -Milliseconds 1500
  }}
}} catch {{
  $failure = $_.Exception.Message
  Restore-OldExe
  try {{ Stop-Progress $ui $failure }} catch {{}}
  if (-not $ui.On) {{ Write-Err $failure }}
  Write-Host "[RENotepad] Opening GitHub Releases page in your browser..." -ForegroundColor Yellow
  try {{
    Start-Process -FilePath $ReleasePageUrl
  }} catch {{}}
  Start-Sleep -Seconds 6
  exit 1
}} finally {{
  Restore-OldExe
  Restore-Console $ui
  Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
  if ($CmdScriptPath -and (Test-Path -LiteralPath $CmdScriptPath)) {{
    Remove-Item -LiteralPath $CmdScriptPath -Force -ErrorAction SilentlyContinue
  }}
  if ($PSCommandPath -and (Test-Path -LiteralPath $PSCommandPath)) {{
    Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
  }}
}}
"#,
        pid = plan.pid,
        progress = progress_functions()
    )
}

/// The functions of install.ps1 that show the logo and the live line. The
/// updater script gets the same text, so that there is one source.
fn progress_functions() -> &'static str {
    const INSTALL_PS1: &str = include_str!("../install.ps1");
    const END: &str = "#endregion progress display";
    let from = INSTALL_PS1.find("#region progress display").expect("the region in install.ps1");
    let to = INSTALL_PS1.find(END).expect("its end") + END.len();
    &INSTALL_PS1[from..to]
}

/// Generate the pure `cmd.exe` fallback script (`%TEMP%\renotepad-update-<pid>.cmd`).
pub fn build_cmd_script(plan: &UpdaterPlan) -> String {
    let mode_str = match plan.mode {
        InstallMode::PerUserInstaller => "per-user",
        InstallMode::AllUsersInstaller => "all-users",
        InstallMode::Portable => "portable",
    };
    let ver = cmd_escape_value(&plan.version);
    let asset = cmd_escape_value(&plan.asset_name);
    let asset_url = cmd_escape_value(&plan.asset_url);
    let sums_url = cmd_escape_value(&plan.sums_url);
    let rel_url = cmd_escape_value(&plan.release_page_url);

    format!(
        r#"@echo off
rem ASCII only: cmd.exe reads a script by its byte offset, so another letter in it
rem can send it to a wrong line. The paths come in the environment (cmd_env).
setlocal EnableExtensions
title RE:Notepad Updater v{ver}

set "TARGET_PID={pid}"
set "MODE={mode_str}"
set "TARGET_VERSION={ver}"
set "EXE_PATH=%RENOTEPAD_UPDATE_EXE%"
set "ASSET_NAME={asset}"
set "ASSET_URL={asset_url}"
set "SUMS_URL={sums_url}"
set "RELEASE_PAGE_URL={rel_url}"
set "PS1_PATH=%RENOTEPAD_UPDATE_PS1%"
set "TMP_DIR=%TEMP%\renotepad-upd-%TARGET_PID%"
set "BAK_PATH=%EXE_PATH%.bak"
set "MOVED_BAK=0"
set "ERR_MSG=Update failed."

echo [RENotepad] Updating RE:Notepad to v%TARGET_VERSION% (%MODE%)...

echo %ASSET_URL% | findstr /B /C:"{trusted}" >nul || (
  set "ERR_MSG=Refusing to download from untrusted asset URL."
  goto :fail
)
echo %SUMS_URL% | findstr /B /C:"{trusted}" >nul || (
  set "ERR_MSG=Refusing to download from untrusted checksum URL."
  goto :fail
)

where curl.exe >nul 2>&1 || (
  set "ERR_MSG=curl.exe is not available."
  goto :fail
)

echo [RENotepad] Waiting for RE:Notepad (PID %TARGET_PID%) to close...
set /a WAIT_TRIES=0
:wait_loop
tasklist /FI "PID eq %TARGET_PID%" 2>nul | findstr /R /C:" %TARGET_PID% " >nul
if errorlevel 1 goto :wait_done
set /a WAIT_TRIES+=1
if %WAIT_TRIES% GEQ 30 (
  set "ERR_MSG=Timed out waiting for RE:Notepad to exit."
  goto :fail
)
timeout /t 1 /nobreak >nul
goto :wait_loop
:wait_done

if exist "%TMP_DIR%" rmdir /s /q "%TMP_DIR%" >nul 2>&1
mkdir "%TMP_DIR%" || (
  set "ERR_MSG=Could not create temporary directory."
  goto :fail
)

set "ASSET_PATH=%TMP_DIR%\%ASSET_NAME%"
set "SUMS_PATH=%TMP_DIR%\SHA256SUMS.txt"

echo [RENotepad] Downloading %ASSET_NAME%...
curl.exe -fSL --retry 2 -o "%ASSET_PATH%" "%ASSET_URL%" || (
  set "ERR_MSG=Failed to download %ASSET_NAME%."
  goto :fail
)

echo [RENotepad] Downloading SHA256SUMS.txt...
curl.exe -fSL --retry 2 -o "%SUMS_PATH%" "%SUMS_URL%" || (
  set "ERR_MSG=Failed to download SHA256SUMS.txt."
  goto :fail
)

set "EXPECTED_HASH="
for /f "usebackq tokens=1,2" %%A in ("%SUMS_PATH%") do (
  if /i "%%B"=="%ASSET_NAME%" set "EXPECTED_HASH=%%A"
  if /i "%%B"=="*%ASSET_NAME%" set "EXPECTED_HASH=%%A"
)
if not defined EXPECTED_HASH (
  set "ERR_MSG=Checksum entry for %ASSET_NAME% not found in SHA256SUMS.txt."
  goto :fail
)

set "ACTUAL_HASH="
for /f "skip=1 tokens=1" %%H in ('certutil -hashfile "%ASSET_PATH%" SHA256 2^>nul') do (
  if not defined ACTUAL_HASH set "ACTUAL_HASH=%%H"
)
if /i not "%ACTUAL_HASH%"=="%EXPECTED_HASH%" (
  set "ERR_MSG=SHA-256 verification failed for %ASSET_NAME%."
  goto :fail
)
echo [RENotepad] SHA-256 verified.

if /i "%MODE%"=="per-user" (
  echo [RENotepad] Installing update silently...
  "%ASSET_PATH%" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /CURRENTUSER
  if errorlevel 1 (
    set "ERR_MSG=Installer failed."
    goto :fail
  )
  if exist "%EXE_PATH%" start "" "%EXE_PATH%"
  goto :cleanup_ok
)

if /i "%MODE%"=="all-users" (
  echo [RENotepad] Launching installer...
  "%ASSET_PATH%" /SP- /NORESTART
  if errorlevel 1 (
    set "ERR_MSG=Installer failed."
    goto :fail
  )
  if exist "%EXE_PATH%" start "" "%EXE_PATH%"
  goto :cleanup_ok
)

where tar.exe >nul 2>&1 || (
  set "ERR_MSG=tar.exe is not available to extract portable archive."
  goto :fail
)
mkdir "%TMP_DIR%\extract" >nul 2>&1
tar.exe -xf "%ASSET_PATH%" -C "%TMP_DIR%\extract" || (
  set "ERR_MSG=Failed to extract %ASSET_NAME%."
  goto :fail
)

set "NEW_EXE="
for /r "%TMP_DIR%\extract" %%F in (RENotepad.exe) do (
  if exist "%%F" if not defined NEW_EXE set "NEW_EXE=%%F"
)
if not defined NEW_EXE (
  set "ERR_MSG=RENotepad.exe not found inside %ASSET_NAME%."
  goto :fail
)

if exist "%BAK_PATH%" del /f /q "%BAK_PATH%" >nul 2>&1
move /y "%EXE_PATH%" "%BAK_PATH%" >nul || (
  set "ERR_MSG=Could not back up current RENotepad.exe."
  goto :fail
)
set "MOVED_BAK=1"
move /y "%NEW_EXE%" "%EXE_PATH%" >nul || (
  set "ERR_MSG=Could not replace RENotepad.exe."
  goto :fail
)
set "MOVED_BAK=0"
del /f /q "%BAK_PATH%" >nul 2>&1
echo [RENotepad] Portable update complete. Relaunching RE:Notepad...
start "" "%EXE_PATH%"
goto :cleanup_ok

:fail
if "%MOVED_BAK%"=="1" (
  if exist "%BAK_PATH%" if not exist "%EXE_PATH%" move /y "%BAK_PATH%" "%EXE_PATH%" >nul 2>&1
)
echo [RENotepad] ERROR: %ERR_MSG%
echo [RENotepad] Opening GitHub Releases page in your browser...
start "" "%RELEASE_PAGE_URL%"
timeout /t 6 /nobreak >nul
if exist "%TMP_DIR%" rmdir /s /q "%TMP_DIR%" >nul 2>&1
if exist "%PS1_PATH%" del /f /q "%PS1_PATH%" >nul 2>&1
(goto) 2>nul & del /f /q "%~f0" >nul 2>&1
exit /b 1

:cleanup_ok
if exist "%TMP_DIR%" rmdir /s /q "%TMP_DIR%" >nul 2>&1
if exist "%PS1_PATH%" del /f /q "%PS1_PATH%" >nul 2>&1
(goto) 2>nul & del /f /q "%~f0" >nul 2>&1
exit /b 0
"#,
        pid = plan.pid,
        trusted = TRUSTED_REPO_PREFIX,
    )
}

/// The paths for the .cmd script: a folder can have any letter in its name.
fn cmd_env(plan: &UpdaterPlan) -> [(&'static str, &std::path::Path); 2] {
    [("RENOTEPAD_UPDATE_EXE", &plan.exe_path), ("RENOTEPAD_UPDATE_PS1", &plan.ps1_path)]
}

fn open_url_shell(hwnd: HWND, url: &str) {
    let verb = wide("open");
    let target = wide(url);
    unsafe {
        ShellExecuteW(hwnd, verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

fn spawn_console(program: &str, args: &[&str], env: &[(&str, &std::path::Path)]) -> bool {
    let mut cmd = Command::new(program);
    cmd.args(args).envs(env.iter().copied()).creation_flags(CREATE_NEW_CONSOLE);
    cmd.spawn().is_ok()
}

/// Write the updater scripts to `%TEMP%` and launch them through the shell
/// fallback chain (`pwsh` -> `powershell` -> `cmd`).
///
/// Returns `true` only if an external updater process was successfully started
/// (meaning the caller should now close this `RENotepad.exe` window).
/// On any failure, opens the GitHub Releases page directly via `ShellExecuteW`
/// and returns `false` so the current window stays open.
pub fn launch_updater(hwnd: HWND, tag: &str, version: &str, release_page: &str) -> bool {
    let safe_release_page = release_url(Some(release_page.to_string()));
    let mode = detect_install_mode();
    let arch = current_arch();
    let Ok((asset_name, asset_url, sums_url)) = download_urls(tag, version, mode, arch) else {
        open_url_shell(hwnd, &safe_release_page);
        return false;
    };
    let Ok(exe_path) = std::env::current_exe() else {
        open_url_shell(hwnd, &safe_release_page);
        return false;
    };
    let pid = std::process::id();
    let temp_dir = std::env::temp_dir();
    let ps1_path = temp_dir.join(format!("renotepad-update-{pid}.ps1"));
    let cmd_path = temp_dir.join(format!("renotepad-update-{pid}.cmd"));

    let plan = UpdaterPlan {
        pid,
        mode,
        version: version.trim().trim_start_matches(['v', 'V']).to_string(),
        exe_path,
        asset_name,
        asset_url,
        sums_url,
        release_page_url: safe_release_page.clone(),
        ps1_path: ps1_path.clone(),
        cmd_path: cmd_path.clone(),
    };

    let ps1_body = format!("\u{FEFF}{}", build_ps1_script(&plan));
    let cmd_body = build_cmd_script(&plan);

    let ps1_written = std::fs::write(&ps1_path, ps1_body.as_bytes()).is_ok();
    let cmd_written = std::fs::write(&cmd_path, cmd_body.as_bytes()).is_ok();

    if ps1_written {
        let ps1_str = ps1_path.to_string_lossy();
        if spawn_console("pwsh.exe", &["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1_str], &[]) {
            return true;
        }
        if spawn_console("powershell.exe", &["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", &ps1_str], &[]) {
            return true;
        }
    }

    if cmd_written {
        let cmd_str = cmd_path.to_string_lossy();
        if spawn_console("cmd.exe", &["/c", &cmd_str], &cmd_env(&plan)) {
            return true;
        }
    }

    // All shell launches failed: clean up temp scripts and open Releases page.
    let _ = std::fs::remove_file(&ps1_path);
    let _ = std::fs::remove_file(&cmd_path);
    open_url_shell(hwnd, &safe_release_page);
    false
}

/// The string value of the first `"key": "..."` in a JSON text. Enough for
/// GitHub's release object; not a general JSON parser.
pub fn json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut rest = &json[json.find(&needle)? + needle.len()..];
    rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?).unwrap_or('\u{fffd}'));
                }
                other => out.push(other), // \" \\ \/
            },
            c => out.push(c),
        }
    }
    None
}

/// Closes a WinHTTP handle when dropped.
struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn head_or_get_redirect(host: &str, path: &str, method: &str) -> Result<Option<String>, String> {
    let fail = |what: &str| format!("{what} failed (error {}).", unsafe { GetLastError() });
    unsafe {
        let agent = wide(&format!("RENotepad/{}", current()));
        let session = Handle(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0));
        if session.0.is_null() {
            return Err(fail("Starting WinHTTP"));
        }
        WinHttpSetTimeouts(session.0, 5000, 5000, 10000, 10000);
        let host_w = wide(host);
        let conn = Handle(WinHttpConnect(session.0, host_w.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if conn.0.is_null() {
            return Err(fail("Connecting"));
        }
        let verb = wide(method);
        let path_w = wide(path);
        let req = Handle(WinHttpOpenRequest(
            conn.0,
            verb.as_ptr(),
            path_w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ));
        if req.0.is_null() {
            return Err(fail("Opening the request"));
        }
        let disable = WINHTTP_DISABLE_REDIRECTS;
        if WinHttpSetOption(req.0, WINHTTP_OPTION_DISABLE_FEATURE, (&disable as *const u32).cast(), 4) == 0 {
            return Err(fail("Disabling redirects"));
        }
        if WinHttpSendRequest(req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return Err(fail("Reaching GitHub"));
        }
        let mut status = 0u32;
        let mut size = 4u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            std::ptr::null_mut(),
        );
        if !matches!(status, 301 | 302 | 303 | 307 | 308) {
            return Ok(None);
        }
        let mut loc_bytes = 0u32;
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_LOCATION, std::ptr::null(), std::ptr::null_mut(), &mut loc_bytes, std::ptr::null_mut());
        if loc_bytes < 2 {
            return Ok(None);
        }
        let mut buf = vec![0u16; (loc_bytes as usize).div_ceil(2)];
        if WinHttpQueryHeaders(req.0, WINHTTP_QUERY_LOCATION, std::ptr::null(), buf.as_mut_ptr().cast(), &mut loc_bytes, std::ptr::null_mut()) == 0
        {
            return Ok(None);
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Ok(Some(String::from_utf16_lossy(&buf[..len])))
    }
}

fn get(host: &str, path: &str) -> Result<String, String> {
    let fail = |what: &str| format!("{what} failed (error {}).", unsafe { GetLastError() });
    unsafe {
        let agent = wide(&format!("RENotepad/{}", current()));
        let session = Handle(WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0));
        if session.0.is_null() {
            return Err(fail("Starting WinHTTP"));
        }
        WinHttpSetTimeouts(session.0, 5000, 5000, 10000, 10000);
        let host_w = wide(host);
        let conn = Handle(WinHttpConnect(session.0, host_w.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if conn.0.is_null() {
            return Err(fail("Connecting"));
        }
        let verb = wide("GET");
        let path_w = wide(path);
        let req = Handle(WinHttpOpenRequest(conn.0, verb.as_ptr(), path_w.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return Err(fail("Opening the request"));
        }
        let headers = wide("Accept: application/vnd.github+json\r\n");
        WinHttpAddRequestHeaders(req.0, headers.as_ptr(), u32::MAX, WINHTTP_ADDREQ_FLAG_ADD);
        if WinHttpSendRequest(req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0 {
            return Err(fail("Reaching GitHub"));
        }
        let mut status = 0u32;
        let mut size = 4u32;
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(), (&mut status as *mut u32).cast(), &mut size, std::ptr::null_mut());
        let mut body = Vec::new();
        loop {
            let mut buf = [0u8; 8192];
            let mut got = 0u32;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut got) == 0 {
                return Err(fail("Reading the reply"));
            }
            if got == 0 || body.len() > 4 << 20 {
                break;
            }
            body.extend_from_slice(&buf[..got as usize]);
        }
        match status {
            200 => Ok(String::from_utf8_lossy(&body).into_owned()),
            404 => Err(crate::i18n::tr().upd_no_release.into()),
            403 | 429 => Err(crate::i18n::tr().upd_rate_limited.into()),
            s => Err(crate::i18n::tr().upd_http.replace("{n}", &s.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions() {
        assert!(is_newer("v0.3.1", "0.3.0"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("v0.10.0", "0.9.0"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("0.3", "0.3.0"));
        assert!(!is_newer("v0.2.9", "0.3.0"));
        assert!(!is_newer("v0.3.0-beta", "0.3.0"));
    }

    #[test]
    fn reads_release_json() {
        let j = r#"{"url":"x","html_url":"https://github.com/a/b/releases/tag/v1.2.0","id":1,"tag_name" : "v1.2.0","name":"Say \"hi\"\u00e9"}"#;
        assert_eq!(json_string(j, "tag_name").as_deref(), Some("v1.2.0"));
        assert_eq!(json_string(j, "html_url").as_deref(), Some("https://github.com/a/b/releases/tag/v1.2.0"));
        assert_eq!(json_string(j, "name").as_deref(), Some("Say \"hi\"\u{e9}"));
        assert_eq!(json_string(j, "missing"), None);
    }

    #[test]
    fn download_link_is_always_github() {
        let ok = "https://github.com/a/b/releases/tag/v1.2.0";
        assert_eq!(release_url(Some(ok.into())), ok);
        assert_eq!(release_url(Some(r"C:\Windows\System32\calc.exe".into())), releases_page());
        assert_eq!(release_url(Some("https://github.com.evil.example/x".into())), releases_page());
        assert_eq!(release_url(None), releases_page());
    }

    #[test]
    fn redirect_location_parsing_and_validation() {
        // Standard absolute GitHub redirect
        let parsed = parse_redirect_location(
            "https://github.com/nikkoxgonzales/RENotepad/releases/tag/v0.20.0",
            REPO,
        );
        assert_eq!(
            parsed,
            Some((
                "v0.20.0".to_string(),
                "https://github.com/nikkoxgonzales/RENotepad/releases/tag/v0.20.0".to_string()
            ))
        );

        // Relative path with query/fragment and case-insensitive repo match
        let parsed_rel = parse_redirect_location(
            "/NikkoXGonzales/renotepad/releases/tag/v1.2.3?utm=1#notes",
            REPO,
        );
        assert_eq!(
            parsed_rel,
            Some((
                "v1.2.3".to_string(),
                "https://github.com/NikkoXGonzales/renotepad/releases/tag/v1.2.3".to_string()
            ))
        );

        // Alternate repo (RENOTEPAD_UPDATE_REPO hook)
        let parsed_alt = parse_redirect_location(
            "https://github.com/microsoft/terminal/releases/tag/v1.22.0",
            "microsoft/terminal",
        );
        assert_eq!(
            parsed_alt,
            Some((
                "v1.22.0".to_string(),
                "https://github.com/microsoft/terminal/releases/tag/v1.22.0".to_string()
            ))
        );

        // Invalid / missing / spoofed headers
        assert_eq!(parse_redirect_location("", REPO), None);
        assert_eq!(parse_redirect_location("https://github.com/nikkoxgonzales/RENotepad/releases", REPO), None);
        assert_eq!(parse_redirect_location("https://github.com/nikkoxgonzales/RENotepad/releases/tag/", REPO), None);
        assert_eq!(parse_redirect_location("https://github.com.evil.example/nikkoxgonzales/RENotepad/releases/tag/v1.0.0", REPO), None);
        assert_eq!(parse_redirect_location("//evil.example/nikkoxgonzales/RENotepad/releases/tag/v1.0.0", REPO), None);
        assert_eq!(parse_redirect_location("https://github.com/other/repo/releases/tag/v1.0.0", REPO), None);
        assert_eq!(parse_redirect_location("https://github.com/nikkoxgonzales/RENotepad/releases/tag/v1.0.0;calc", REPO), None);
        assert_eq!(parse_redirect_location("https://github.com/nikkoxgonzales/RENotepad/releases/tag/..\\evil", REPO), None);
    }

    #[test]
    fn trusted_download_url_enforces_official_repo() {
        assert!(is_trusted_download_url("https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.20.0/RENotepad-0.20.0-setup.exe"));
        assert!(is_trusted_download_url("https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.20.0/SHA256SUMS.txt"));
        assert!(!is_trusted_download_url("https://github.com/microsoft/terminal/releases/download/v1.0/x.exe"));
        assert!(!is_trusted_download_url("https://github.com.evil.example/nikkoxgonzales/RENotepad/x.exe"));
        assert!(!is_trusted_download_url("https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.20.0/../evil.exe"));
        assert!(!is_trusted_download_url("https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.20.0/a b.exe"));

        let (asset, url, sums) = download_urls("v0.20.0", "0.20.0", InstallMode::Portable, Arch::Arm64).unwrap();
        assert_eq!(asset, "RENotepad-0.20.0-arm64-portable.zip");
        assert_eq!(url, "https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.20.0/RENotepad-0.20.0-arm64-portable.zip");
        assert_eq!(sums, "https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.20.0/SHA256SUMS.txt");
        assert!(download_urls("v0.20.0;calc", "0.20.0", InstallMode::Portable, Arch::X64).is_err());
    }

    #[test]
    fn install_mode_detection_and_asset_naming() {
        let pf = vec![
            PathBuf::from(r"C:\Program Files"),
            PathBuf::from(r"C:\Program Files (x86)"),
        ];

        // Per-user Inno Setup install
        let per_user_dir = PathBuf::from(r"D:\LocalAppData\Programs\RENotepad\");
        let per_user_exe = PathBuf::from(r"d:\localappdata\programs\renotepad\RENotepad.exe");
        assert_eq!(
            detect_install_mode_from(&per_user_exe, Some(&per_user_dir), None, &pf),
            InstallMode::PerUserInstaller
        );

        // All-users via HKLM Inno key
        let hklm_dir = PathBuf::from(r"D:\Apps\RENotepad");
        let hklm_exe = PathBuf::from(r"D:\Apps\RENotepad\RENotepad.exe");
        assert_eq!(
            detect_install_mode_from(&hklm_exe, None, Some(&hklm_dir), &pf),
            InstallMode::AllUsersInstaller
        );

        // All-users via Program Files path even without registry key
        let pf_exe = PathBuf::from(r"C:\Program Files\RENotepad\RENotepad.exe");
        assert_eq!(
            detect_install_mode_from(&pf_exe, None, None, &pf),
            InstallMode::AllUsersInstaller
        );

        // Portable in arbitrary folder (not matching Inno keys or Program Files)
        let portable_exe = PathBuf::from(r"D:\Portable Apps\RENotepad\RENotepad.exe");
        assert_eq!(
            detect_install_mode_from(&portable_exe, Some(&per_user_dir), Some(&hklm_dir), &pf),
            InstallMode::Portable
        );

        // Folder starting with "Program Files" prefix but not actually inside it -> Portable
        let tricky_exe = PathBuf::from(r"C:\Program Files Custom\RENotepad\RENotepad.exe");
        assert_eq!(
            detect_install_mode_from(&tricky_exe, None, None, &pf),
            InstallMode::Portable
        );

        // Asset names for x64 and arm64
        assert_eq!(asset_name(InstallMode::PerUserInstaller, "v0.20.0", Arch::X64), "RENotepad-0.20.0-setup.exe");
        assert_eq!(asset_name(InstallMode::AllUsersInstaller, "0.20.0", Arch::Arm64), "RENotepad-0.20.0-arm64-setup.exe");
        assert_eq!(asset_name(InstallMode::Portable, "0.20.0", Arch::X64), "RENotepad-0.20.0-portable.zip");
        assert_eq!(asset_name(InstallMode::Portable, "v0.20.0", Arch::Arm64), "RENotepad-0.20.0-arm64-portable.zip");
    }

    #[test]
    fn script_generation_escapes_special_paths_and_preserves_fallbacks() {
        let tricky_exe = PathBuf::from(r"D:\My Tools (v2)\Bob's $App & 100%\RENotepad.exe");
        let plan = UpdaterPlan {
            pid: 4242,
            mode: InstallMode::Portable,
            version: "0.20.0".into(),
            exe_path: tricky_exe,
            asset_name: "RENotepad-0.20.0-portable.zip".into(),
            asset_url: "https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.20.0/RENotepad-0.20.0-portable.zip".into(),
            sums_url: "https://github.com/nikkoxgonzales/RENotepad/releases/download/v0.20.0/SHA256SUMS.txt".into(),
            release_page_url: "https://github.com/nikkoxgonzales/RENotepad/releases/tag/v0.20.0".into(),
            ps1_path: PathBuf::from(r"D:\Temp Dir\Bob's Temp\renotepad-update-4242.ps1"),
            cmd_path: PathBuf::from(r"D:\Temp Dir\Bob's Temp\renotepad-update-4242.cmd"),
        };

        // PowerShell single-quote escaping doubles apostrophes and prevents $ expansion
        assert_eq!(ps_single_quote("Bob's $App"), "'Bob''s $App'");
        let ps1 = build_ps1_script(&plan);
        assert!(ps1.contains(r"'D:\My Tools (v2)\Bob''s $App & 100%\RENotepad.exe'"));
        assert!(ps1.contains("$TargetPid      = 4242"));
        assert!(ps1.contains("$Mode           = 'portable'"));
        assert!(ps1.contains("SHA256SUMS.txt"));
        assert!(ps1.contains(r"^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$"));
        assert!(ps1.contains("https://github.com/nikkoxgonzales/RENotepad/"));
        assert!(ps1.contains("Start-Process -FilePath $ReleasePageUrl"));
        assert!(ps1.contains("$bakPath"));
        assert!(ps1.contains("function New-Progress("));
        assert!(!ps1.contains("Get-HostArch"), "only the region of install.ps1");

        // CMD escaping doubles % and keeps fallback browser launch
        assert_eq!(cmd_escape_value("100% \"ok\""), "100%% ok");
        let cmd = build_cmd_script(&plan);
        assert!(!cmd.contains("EnableDelayedExpansion"));
        assert!(cmd.contains(r#"if exist "%%F" if not defined NEW_EXE set "NEW_EXE=%%F""#));
        // Any letter in the path: it is not in the script, which stays ASCII.
        let plan = UpdaterPlan { exe_path: PathBuf::from("D:\\caf\u{E9} \u{65E5}\\RENotepad.exe"), ..plan };
        let cmd = build_cmd_script(&plan);
        assert!(cmd.is_ascii());
        assert!(cmd.contains(r#"set "EXE_PATH=%RENOTEPAD_UPDATE_EXE%""#));
        assert_eq!(cmd_env(&plan)[0], ("RENOTEPAD_UPDATE_EXE", plan.exe_path.as_path()));
        assert!(cmd.contains(r#"set "RELEASE_PAGE_URL=https://github.com/nikkoxgonzales/RENotepad/releases/tag/v0.20.0""#));
        assert!(cmd.contains(r#"start "" "%RELEASE_PAGE_URL%""#));
        assert!(cmd.contains("SHA256SUMS.txt"));
    }

    /// Network: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn fetches_a_real_release() {
        let (tag, url) = latest("microsoft/terminal").expect("fetch");
        assert!(tag.starts_with('v'), "{tag}");
        assert!(url.starts_with("https://github.com/microsoft/terminal/releases/"), "{url}");
        assert!(latest("nikkoxgonzales/this-repo-does-not-exist").is_err());
        // Our own releases: the tag must be a version the check can compare.
        let (tag, url) = latest(REPO).expect("fetch our latest release");
        assert!(tag.starts_with('v') && tag[1..].split('.').all(|p| p.parse::<u64>().is_ok()), "{tag}");
        assert_eq!(release_url(Some(url.clone())), url);
    }
}
