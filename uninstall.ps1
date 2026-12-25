#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'birdnest')
)

$ErrorActionPreference = 'Stop'

Get-Process birdnest -ErrorAction SilentlyContinue | Stop-Process -Force -PassThru | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue

Remove-Item (Join-Path ([Environment]::GetFolderPath('Programs')) 'BirdNest.lnk') -Force -ErrorAction SilentlyContinue
foreach ($name in 'birdnest.exe', 'tor.exe', 'tor-version.txt') {
    $file = Join-Path $InstallDir $name
    # Windows can hold a program for a moment after it has ended, and Tor ends after BirdNest.
    for ($try = 1; Test-Path $file; $try++) {
        try { Remove-Item $file -Force }
        catch { if ($try -ge 80) { throw }; Start-Sleep -Milliseconds 250 }
    }
}
if ((Test-Path $InstallDir) -and -not (Get-ChildItem $InstallDir -Force)) {
    Remove-Item $InstallDir
}

Write-Host 'BirdNest removed.'
$data = Join-Path $env:USERPROFILE '.config\aea\.birdnest'
if (Test-Path $data) {
    Write-Host "Your accounts and chats were kept in $data. Delete this folder if you do not need them any more. They cannot be recovered."
}
