#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'birdnest'),
    [switch]$FromSource,
    # Without Tor, only people on the same network are reached.
    [switch]$NoTor
)

$ErrorActionPreference = 'Stop'
$exe = Join-Path $InstallDir 'birdnest.exe'
$tor = Join-Path $InstallDir 'tor.exe'
# To update: take version and checksum from https://dist.torproject.org/torbrowser/
$torVersion = '16.0.4'
$torHash = 'a604c095282582fb7a466a47c945715f0ea148cbe8bbfe71a070970c702dbbd9'
$torMark = Join-Path $InstallDir 'tor-version.txt'
$ProgressPreference = 'SilentlyContinue'

# Windows can hold a program for a moment after it has ended, and Tor ends after BirdNest.
function Copy-Program($from, $to) {
    for ($try = 1; ; $try++) {
        try { Copy-Item $from $to -Force; return }
        catch { if ($try -ge 80) { throw }; Start-Sleep -Milliseconds 250 }
    }
}

if ($FromSource) {
    $root = $PSScriptRoot
    if (-not (Test-Path (Join-Path $root 'Cargo.toml'))) {
        throw 'Cargo.toml not found next to install.ps1.'
    }
    Push-Location $root
    # Cargo reports progress on stderr; only its exit code decides.
    $ErrorActionPreference = 'Continue'
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) { throw 'cargo build failed.' }
    } finally {
        $ErrorActionPreference = 'Stop'
        Pop-Location
    }
    $new = Join-Path $root 'target\release\birdnest.exe'
} else {
    $new = Join-Path ([IO.Path]::GetTempPath()) 'birdnest-new.exe'
    $url = 'https://github.com/akiciemir/birdnest/releases/latest/download/birdnest.exe'
    Invoke-WebRequest -Uri $url -OutFile $new -UseBasicParsing
}

$hasTor = (Test-Path $tor) -and (Test-Path $torMark) -and ((Get-Content $torMark) -eq $torVersion)
$newTor = $null
if (-not $NoTor -and -not $hasTor) {
    $work = Join-Path ([IO.Path]::GetTempPath()) "birdnest-tor-$([guid]::NewGuid())"
    New-Item -ItemType Directory -Path $work | Out-Null
    $bundle = Join-Path $work 'tor.tar.gz'
    $url = "https://dist.torproject.org/torbrowser/$torVersion/tor-expert-bundle-windows-x86_64-$torVersion.tar.gz"
    Invoke-WebRequest -Uri $url -OutFile $bundle -UseBasicParsing
    if ((Get-FileHash $bundle -Algorithm SHA256).Hash -ne $torHash) {
        Remove-Item -Recurse -Force $work
        throw 'The Tor download is not the expected file. Nothing was installed.'
    }
    & "$env:SystemRoot\System32\tar.exe" -xzf $bundle -C $work tor/tor.exe
    if ($LASTEXITCODE -ne 0) { throw 'Unpacking Tor failed.' }
    $newTor = Join-Path $work 'tor\tor.exe'
}

# Only now: if a download or the build fails, the old version goes on running.
Get-Process birdnest -ErrorAction SilentlyContinue | Stop-Process -Force -PassThru | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Program $new $exe
if (-not $FromSource) { Remove-Item $new -ErrorAction SilentlyContinue }
if ($newTor) {
    Copy-Program $newTor $tor
    Set-Content -Path $torMark -Value $torVersion
    Remove-Item -Recurse -Force $work
}

$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'BirdNest.lnk'))
$link.TargetPath = $exe
$link.WorkingDirectory = $InstallDir
$link.Description = 'Messenger without a server'
$link.Save()

Start-Process $exe

Write-Host "BirdNest installed at $exe"
Write-Host 'If Windows asks about the firewall, allow access. Without it others cannot find you.'
