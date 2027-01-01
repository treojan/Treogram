# From Windows PowerShell at the repository root, run .\build-installer.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$started = (Get-Date).AddSeconds(-1)
$target = 'target'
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

& "$PSScriptRoot\tools\build.ps1" -Smoke
$appHash = Test-BuildArtifact $app
$setupHash = Test-BuildArtifact $setup
if ((Get-BuildDigest $app) -ne $appHash) { throw 'The app changed during packaging.' }

New-Item -ItemType Directory -Force dist | Out-Null
$portable = Join-Path $PSScriptRoot 'dist\treogram.exe'
Copy-Item -LiteralPath $app -Destination $portable -Force
if ((Test-BuildArtifact $portable) -ne $appHash) { throw 'The portable copy differs from the build.' }
$output = Join-Path $PSScriptRoot 'dist\Treogram-Setup.exe'
Copy-Item -LiteralPath $setup -Destination $output -Force
if ((Test-BuildArtifact $output) -ne $setupHash) { throw 'The installer copy differs from the build.' }
Write-Host "Installer at $output" -ForegroundColor Green
Write-Host "SHA-256 $setupHash"
