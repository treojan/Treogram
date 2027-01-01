# Build and check both self-contained x64 executables.
[CmdletBinding()]
param([switch]$Smoke)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\setup-blood.ps1"
$build = Join-Path $project 'target\dist'
New-Item -ItemType Directory -Force -Path $build | Out-Null
$core = Join-Path $build 'treogram-core.exe'
$app = Join-Path $build 'treogram.exe'
$setup = Join-Path $build 'Treogram-Setup.exe'

function Invoke-TreogramCheck([string]$File, [string]$Arguments, [string]$Expect) {
    $out = Join-Path $build 'check.log'
    $err = Join-Path $build 'check-err.log'
    $p = Start-Process -FilePath $File -ArgumentList $Arguments -WorkingDirectory $PWD.Path -WindowStyle Hidden -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
    $null = $p.Handle
    if (!$p.WaitForExit(45000)) { $p.Kill(); throw "Timed out in $Arguments" }
    $log = "$(Get-Content -LiteralPath $out -Raw)".Trim()
    if ($p.ExitCode -ne 0 -or ($Expect -and !$log.EndsWith($Expect))) {
        throw "$Arguments exited $($p.ExitCode). $log $(Get-Content -LiteralPath $err -Raw)"
    }
    if ($Expect) { Write-Host $Expect }
}

Push-Location (Join-Path $project 'blood')
try {
    blood check
    if ($LASTEXITCODE) { throw 'Blood check failed' }
    blood lint
    if ($LASTEXITCODE) { throw 'Blood lint failed' }
    blood test
    if ($LASTEXITCODE) { throw 'Blood tests failed' }
    blood build treogram.main --release -o $core
    if ($LASTEXITCODE) { throw 'Blood build failed' }
    Invoke-TreogramCheck $core "--bundle ""$app"""
    Invoke-TreogramCheck $core "--bundle-setup ""$setup"""
    $manifest = Get-Content package.blood -Raw
    if ($manifest -notmatch 'version:\s*"([^"]+)"') { throw 'Missing package version' }
    $version = $Matches[1]
} finally { Pop-Location }

Push-Location $build
$originalTemp = $env:TEMP
$test = Join-Path $build ("smoke-" + [guid]::NewGuid().ToString('N'))
try {
    Invoke-TreogramCheck $app '--treogram-self-test' "treogram-self-test ok $version"
    if ($Smoke) {
        New-Item -ItemType Directory -Path $test | Out-Null
        $env:TEMP = $test
        Invoke-TreogramCheck $app '--webview-test' 'treogram-webview-test ok'
        Invoke-TreogramCheck $setup '--installer-test' 'treogram-installer-test ok'
        $installed = Get-Item "$test\treogram-test-*\test-install\Treogram.exe" -ErrorAction Stop
        if (!$installed -or (Get-FileHash $installed.FullName).Hash -ne (Get-FileHash $app).Hash) { throw 'Installer payload mismatch' }
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $installed.DirectoryName 'test.lnk'))
        if ($link.TargetPath -ne $installed.FullName) { throw 'Shortcut points to the wrong program' }
    }
} finally {
    $env:TEMP = $originalTemp
    Pop-Location
    if (Test-Path -LiteralPath $test) {
        $resolved = (Resolve-Path -LiteralPath $test).Path
        if ((Split-Path -Parent $resolved) -eq $build -and (Split-Path -Leaf $resolved) -match '^smoke-[0-9a-f]{32}$') {
            Start-Sleep -Milliseconds 600
            Remove-Item -LiteralPath $resolved -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}
Get-Item $app,$setup | Select-Object FullName,Length
