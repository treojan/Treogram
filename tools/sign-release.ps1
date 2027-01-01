<#
.SYNOPSIS
  Makes and signs the update assets for a manual (non-CI) release, the same way
  .github/workflows/release.yml does.

.DESCRIPTION
  Run build-installer.ps1 first (it builds target\dist\treogram.exe and Treogram-Setup.exe). This script then:
    1. self-tests target\dist\treogram.exe (the updater rejects builds that fail it),
    2. copies the release files to dist\release\,
    3. writes update-manifest.json and signs it with the Ed25519 release key
       (openssl pkeyutl -sign -rawin, OpenSSL 3 from Git for Windows),
    4. verifies the signature against the public key compiled into the app (src\updater.rs),
    5. writes SHA256SUMS.txt and prints the commands to publish.
  The private key never leaves your machine and is never copied anywhere.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File .\tools\sign-release.ps1
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File .\tools\sign-release.ps1 -Key D:\keys\release-key.pem
#>
[CmdletBinding()]
param(
  # Ed25519 private key (PEM). Keep it out of the repository.
  [string]$Key = (Join-Path $env:USERPROFILE '.treogram-signing\release-key.pem'),
  # Folder with the dist build (treogram.exe, Treogram-Setup.exe).
  [string]$Dist,
  # Where the release files go.
  [string]$OutDir,
  # Version to release; defaults to [workspace.package] version in Cargo.toml.
  [string]$Version,
  # Raw 32-byte public key (hex) the signature must verify against; defaults to the
  # key embedded in src\updater.rs. Only override this to test the script with a throwaway key.
  [string]$PublicKeyHex,
  # Windows build the release needs at minimum (1809 = 17763, WebView2's floor).
  [int]$MinWindowsBuild = 17763,
  # Skip running the exe with --treogram-self-test.
  [switch]$SkipSelfTest
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Dist) { $Dist = Join-Path $root 'target\dist' }
if (-not $OutDir) { $OutDir = Join-Path $root 'dist\release' }
$utf8 = New-Object System.Text.UTF8Encoding($false)

function Fail([string]$msg) { Write-Host "`n$msg" -ForegroundColor Red; exit 1 }

# ── version
if (-not $Version) {
  $toml = Get-Content (Join-Path $root 'Cargo.toml') -Raw
  if ($toml -notmatch '(?ms)^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"') { Fail 'Cargo.toml has no [workspace.package] version.' }
  $Version = $Matches[1]
}
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') { Fail "'$Version' is not a version like 1.2.3 or 1.2.3-beta.1." }
$tag = "v$Version"

# ── inputs
$exeIn = Join-Path $Dist 'treogram.exe'
$setupIn = Join-Path $Dist 'Treogram-Setup.exe'
if (-not (Test-Path $exeIn)) { Fail "$exeIn not found. Run .\build-installer.ps1 first." }
if (-not (Test-Path $setupIn)) { Fail "$setupIn not found. Run .\build-installer.ps1 first." }
if (-not (Test-Path $Key)) { Fail "Signing key not found at $Key (see docs\RELEASING.md)." }

# OpenSSL 3 is needed for Ed25519 -rawin; Git for Windows ships it.
$openssl = $null
$candidates = @("$env:ProgramFiles\Git\usr\bin\openssl.exe", "$env:ProgramFiles\Git\mingw64\bin\openssl.exe") +
  @(Get-Command openssl -All -ErrorAction SilentlyContinue | ForEach-Object { $_.Source })
foreach ($c in $candidates) {
  if ($c -and (Test-Path $c) -and ((& $c version) -match '^OpenSSL 3')) { $openssl = $c; break }
}
if (-not $openssl) { Fail 'OpenSSL 3 not found. Install Git for Windows (it includes OpenSSL 3).' }

# ── self-test
if (-not $SkipSelfTest) {
  $outFile = [IO.Path]::GetTempFileName()
  try {
    $p = Start-Process $exeIn -ArgumentList '--treogram-self-test' -WindowStyle Hidden -PassThru -RedirectStandardOutput $outFile
    $null = $p.Handle
    if (-not $p.WaitForExit(30000)) { $p.Kill(); Fail 'Self-test hung. Is updater::handle_cli() the first thing main() calls?' }
    $line = "$(Get-Content $outFile -Raw)".Trim()
  } finally {
    Remove-Item -LiteralPath $outFile -Force -ErrorAction SilentlyContinue
  }
  if ($p.ExitCode -ne 0 -or $line -cne "treogram-self-test ok $Version") {
    Fail "Self-test failed: exit $($p.ExitCode), output '$line' (expected 'treogram-self-test ok $Version'). Was the build made from this version?"
  }
  Write-Host "Self-test: $line" -ForegroundColor DarkGray
}

# ── assets
New-Item -ItemType Directory -Force $OutDir | Out-Null
$exeOut = Join-Path $OutDir 'treogram-x64.exe'
Copy-Item -LiteralPath $exeIn -Destination $exeOut -Force
Copy-Item -LiteralPath $setupIn -Destination (Join-Path $OutDir 'Treogram-Setup.exe') -Force
$assets = @('Treogram-Setup.exe', 'treogram-x64.exe', 'update-manifest.json', 'update-manifest.json.sig', 'SHA256SUMS.txt')

$exeItem = Get-Item $exeOut
$manifest = [ordered]@{
  version           = $Version
  exe               = 'treogram-x64.exe'
  sha256            = (Get-FileHash $exeOut -Algorithm SHA256).Hash.ToLowerInvariant()
  size              = $exeItem.Length
  min_windows_build = $MinWindowsBuild
  published         = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ')
}
$manifestPath = Join-Path $OutDir 'update-manifest.json'
$sigPath = Join-Path $OutDir 'update-manifest.json.sig'
# Exact bytes are signed: UTF-8 without BOM, no trailing newline.
[IO.File]::WriteAllText($manifestPath, ($manifest | ConvertTo-Json -Compress), $utf8)

# ── sign
& $openssl pkeyutl -sign -rawin -inkey $Key -in $manifestPath -out $sigPath
if ($LASTEXITCODE) { Fail 'openssl could not sign the manifest. Is the key an Ed25519 private key in PEM form?' }
if ((Get-Item $sigPath).Length -ne 64) { Fail 'The signature is not 64 bytes; is the key Ed25519?' }

# ── verify against the key the app trusts
if (-not $PublicKeyHex) {
  $src = Get-Content (Join-Path $root 'src\updater.rs') -Raw
  if ($src -notmatch 'const PUBLIC_KEY: \[u8; 32\] = hex32\("([0-9a-fA-F]{64})"\)') { Fail 'PUBLIC_KEY not found in src\updater.rs.' }
  $PublicKeyHex = $Matches[1]
}
$prefix = [byte[]](0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00)
$raw = [byte[]](0..31 | ForEach-Object { [Convert]::ToByte($PublicKeyHex.Substring($_ * 2, 2), 16) })
$pubPem = [IO.Path]::GetTempFileName()
try {
  $b64 = [Convert]::ToBase64String([byte[]]($prefix + $raw))
  [IO.File]::WriteAllText($pubPem, "-----BEGIN PUBLIC KEY-----`n$b64`n-----END PUBLIC KEY-----`n", $utf8)
  & $openssl pkeyutl -verify -pubin -inkey $pubPem -rawin -in $manifestPath -sigfile $sigPath | Out-Null
  $verified = ($LASTEXITCODE -eq 0)
} finally {
  Remove-Item $pubPem -Force -ErrorAction SilentlyContinue
}
if (-not $verified) {
  Remove-Item $sigPath -Force
  Fail "The signature does not verify with the app's public key ($PublicKeyHex). $Key is not the Treogram release key."
}

# ── checksums
$lines = $assets | Where-Object { $_ -ne 'SHA256SUMS.txt' } | ForEach-Object {
  '{0}  {1}' -f (Get-FileHash -LiteralPath (Join-Path $OutDir $_) -Algorithm SHA256).Hash.ToLowerInvariant(), $_
}
[IO.File]::WriteAllText((Join-Path $OutDir 'SHA256SUMS.txt'), (($lines -join "`n") + "`n"), $utf8)

# ── next steps
$pre = if ($Version.Contains('-')) { ' --prerelease' } else { '' }
$files = ($assets | ForEach-Object { "`"$OutDir\$_`"" }) -join ' '
Write-Host "`nSigned Treogram $Version in $OutDir" -ForegroundColor Green
Get-Content (Join-Path $OutDir 'update-manifest.json') | Write-Host -ForegroundColor DarkGray
Write-Host @"

Next steps:
  1. Make sure Cargo.toml's version ($Version) is committed and tagged:
       git tag $tag
       git push origin $tag
     (Pushing the tag also starts the Release workflow. To publish these files by hand
      instead, cancel that run in the Actions tab.)
  2. Publish the files:
       gh release create $tag $files --title "Treogram $Version" --generate-notes --verify-tag --draft$pre
     or, if an unpublished draft already exists:
       gh release upload $tag $files --clobber
  3. Check the draft lists all of: $($assets -join ', '), then publish it:
       gh release edit $tag --draft=false
"@
