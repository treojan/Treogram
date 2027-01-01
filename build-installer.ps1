# From Windows PowerShell at the repository root, run .\build-installer.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
$started = (Get-Date).AddSeconds(-1)
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$app = Join-Path $target 'dist\treogram.exe'
$setup = Join-Path $target 'dist\Treogram-Setup.exe'

function Get-BuildDigest([string]$File) {
    $stream = [IO.File]::OpenRead((Get-Item -LiteralPath $File).FullName)
    $sha = [Security.Cryptography.SHA256]::Create()
    try { [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '') }
    finally { $sha.Dispose(); $stream.Dispose() }
}

function Test-BuildArtifact([string]$File) {
    $status = Get-MpComputerStatus
    if (!$status.AntivirusEnabled -or !$status.RealTimeProtectionEnabled) {
        throw 'This build requires active Microsoft Defender Antivirus and real-time protection.'
    }
    $path = (Get-Item -LiteralPath $File).FullName
    $before = Get-BuildDigest $path
    if ($before -eq '701C6075AE16B2F1E0A0DFB23275FD906FA9CEB02F3DD61083FAAD234DBF3858') {
        throw "This file matches the previously quarantined build. Do not use $path."
    }
    Write-Host "Scanning $path with Defender $($status.AntivirusSignatureVersion)"
    Start-MpScan -ScanType CustomScan -ScanPath $path -ErrorAction Stop
    Start-Sleep -Seconds 3
    $alerts = Get-MpThreatDetection -ErrorAction Stop | Where-Object {
        ($_.InitialDetectionTime -ge $started -or $_.LastThreatStatusChangeTime -ge $started) -and
        (($_.Resources -join ' ') -match [regex]::Escape($path))
    }
    if ($alerts -or !(Test-Path -LiteralPath $path) -or (Get-BuildDigest $path) -ne $before) {
        throw "Defender reported a detection or the file changed during scanning. Do not use $path."
    }
    return $before
}

Write-Host "Building Treogram..." -ForegroundColor Magenta
cargo build --locked --profile dist -p treogram
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$appHash = Test-BuildArtifact $app

Write-Host "Building the installer..." -ForegroundColor Magenta
cargo build --locked --profile dist -p treogram-setup
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$setupHash = Test-BuildArtifact $setup
if ((Get-BuildDigest $app) -ne $appHash) { throw 'The app changed during packaging.' }

New-Item -ItemType Directory -Force dist | Out-Null
$output = Join-Path $PSScriptRoot 'dist\Treogram-Setup.exe'
Copy-Item -LiteralPath $setup -Destination $output -Force
if ((Test-BuildArtifact $output) -ne $setupHash) { throw 'The installer copy differs from the build.' }
Write-Host "Installer at $output" -ForegroundColor Green
Write-Host "SHA-256 $setupHash"
