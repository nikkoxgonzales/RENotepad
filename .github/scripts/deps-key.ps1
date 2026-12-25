# The key of the dependency caches: the stable Rust of today, and what the
# dependencies come from. The version of the app itself does not count, or each
# release would build them again. No answer about Rust gives a key that is in no cache.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '../..')
try {
  $channel = (Invoke-WebRequest 'https://static.rust-lang.org/dist/channel-rust-stable.toml' -TimeoutSec 15 -MaximumRetryCount 2).Content
  if ($channel -is [byte[]]) { $channel = [Text.Encoding]::UTF8.GetString($channel) }
  $rust = [regex]::Match($channel, '(?m)^\[pkg\.rustc\]\r?\nversion = "([^"]+)"').Groups[1].Value
} catch { $rust = '' }
if (-not $rust) { $rust = "unknown-$env:GITHUB_RUN_ID" }
$toml = (Get-Content Cargo.toml -Raw) -replace "\r"
$own = [regex]::Match($toml, '(?m)^version = ".+"').Value
$text = $toml.Replace($own, '') + ((Get-Content Cargo.lock -Raw) -replace "\r").Replace("name = `"renotepad`"`n$own", 'name = "renotepad"')
$sha = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($text))).ToLower().Substring(0, 16)
"$($rust -replace '[^\w.]+', '-')$sha"
