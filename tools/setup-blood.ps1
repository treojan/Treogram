# Dot-source to use the project-local compiler in the current PowerShell session.
$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$cache = Join-Path $project 'target\devtools'
New-Item -ItemType Directory -Path $cache -Force | Out-Null

function Get-VerifiedArchive([string]$Name, [string]$Url, [string]$Digest) {
    $file = Join-Path $cache $Name
    if (!(Test-Path -LiteralPath $file)) {
        & curl.exe --fail --location --retry 3 --output "$file.partial" $Url
        if ($LASTEXITCODE) { throw "Unable to download $Name" }
        Move-Item -LiteralPath "$file.partial" -Destination $file
    }
    if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $Digest) {
        throw "Unexpected SHA-256 for $file. Check the download before retrying."
    }
    return $file
}

if (!(Test-Path "$cache\blood\bin\blood.exe")) {
    $archive = Get-VerifiedArchive 'blood-0.0.30-windows-x86_64.zip' 'https://github.com/anomalyco/blood/releases/download/v0.0.30/blood-0.0.30-windows-x86_64.zip' 'cd2afe5aeeb4a63d72cf7800b27bb349a99b069ddbae7592852778dbf9fddbec'
    Expand-Archive -LiteralPath $archive -DestinationPath "$cache\blood" -Force
}
$env:PATH = "$cache\blood\bin;$cache\llvm\bin;$env:PATH;$env:ProgramFiles\LLVM\bin"
$env:BLOOD_CPU = 'generic'
if (!(Get-Command clang.exe -ErrorAction SilentlyContinue) -or !(Get-Command lld-link.exe -ErrorAction SilentlyContinue)) {
    $sevenZip = Join-Path $env:ProgramFiles '7-Zip\7z.exe'
    if (!(Test-Path $sevenZip)) { throw 'Install LLVM (clang and lld-link) or 7-Zip to extract the portable LLVM tools.' }
    $llvm = Get-VerifiedArchive 'LLVM-22.1.8-win64.exe' 'https://github.com/llvm/llvm-project/releases/download/llvmorg-22.1.8/LLVM-22.1.8-win64.exe' '16e5709785fef73c854646241c4a92c5cd574318d1b33c63330dd7721903e55c'
    & $sevenZip x $llvm "-o$cache\llvm" 'bin\clang.exe' 'bin\lld-link.exe' 'bin\lld.exe' 'bin\llvm-ar.exe' 'bin\llvm-lib.exe' 'bin\llvm-nm.exe' 'lib\clang\22\*' -r -y
    if ($LASTEXITCODE) { throw 'Could not extract LLVM' }
}

$library = Join-Path $project 'blood\vendor\lib\WebView2LoaderStatic.lib'
if (!(Test-Path $library)) {
    $sdk = Get-VerifiedArchive 'webview.zip' 'https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.4443.33/microsoft.web.webview2.1.0.4443.33.nupkg' 'a570cb0767db31c525040c4f889aa32cedbd71ff92d5fc2e0e98b85f9530d44b'
    Expand-Archive -LiteralPath $sdk -DestinationPath "$cache\webview" -Force
    New-Item -ItemType Directory -Path (Split-Path -Parent $library) -Force | Out-Null
    Copy-Item -LiteralPath "$cache\webview\build\native\x64\WebView2LoaderStatic.lib" -Destination $library
}
if ((Get-FileHash -LiteralPath $library).Hash -ne '4CCDAB92261FFBA6CE6B83E00F73C8C7AB531385C9B2D7B5A6EF9FBC2D1C3AB4') {
    throw 'Unexpected WebView2 static loader'
}
blood --version
if ($LASTEXITCODE) { throw 'Blood failed to start' }
