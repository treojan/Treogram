# Builds dist\Treogram-Setup.exe: the one file to send to friends.
#   powershell -ExecutionPolicy Bypass -File .\build-installer.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"

Write-Host "1/2  Building Treogram..." -ForegroundColor Magenta
cargo build --profile dist -p treogram
if ($LASTEXITCODE) { exit $LASTEXITCODE }

Write-Host "2/2  Building the installer..." -ForegroundColor Magenta
cargo build --profile dist -p treogram-setup
if ($LASTEXITCODE) { exit $LASTEXITCODE }

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\dist\Treogram-Setup.exe dist\Treogram-Setup.exe -Force
$mb = '{0:N1}' -f ((Get-Item dist\Treogram-Setup.exe).Length / 1MB)
Write-Host "`nDone: dist\Treogram-Setup.exe ($mb MB). Send this one file." -ForegroundColor Green
