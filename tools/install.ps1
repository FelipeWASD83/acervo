# Installs Acervo for the current user, without admin:
#   %LOCALAPPDATA%\Programs\Acervo\<version>\  (acervo.exe, acervo-tray.exe; one folder per version, the
#   in-app updater adds the next one beside it)
#   Start Menu shortcut "Acervo" with the app's own icon
#   the tray watcher starts now and with Windows (unless that setting was turned off)
#   -NoStart: does not open the app window at the end
# Your hours, settings and art live in %USERPROFILE%\.acervo and are never touched here.
#
# From the source folder:      powershell -ExecutionPolicy Bypass -File tools\install.ps1
# From an unpacked release zip: powershell -ExecutionPolicy Bypass -File install.ps1 -From .
# Uninstall:                    powershell -ExecutionPolicy Bypass -File tools\install.ps1 -Remove
param(
    [string]$From = "",
    [switch]$Remove,
    [switch]$NoStart
)
$ErrorActionPreference = "Stop"

$root = Join-Path $env:LOCALAPPDATA "Programs\Acervo"
$menu = Join-Path ([Environment]::GetFolderPath("Programs")) "Acervo.lnk"

function Stop-Acervo {
    Get-ChildItem -Path $root -Filter "acervo-tray.exe" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1 | ForEach-Object {
        & $_.FullName --quit
        Start-Sleep -Milliseconds 500
    }
    Get-Process -Name "acervo", "acervo-tray" -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($root, [StringComparison]::OrdinalIgnoreCase) } | Stop-Process -Force
}

if ($Remove) {
    Stop-Acervo
    Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "Acervo" -ErrorAction SilentlyContinue
    Remove-Item -Force $menu -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
    Write-Host "Acervo removido. Suas horas continuam em $env:USERPROFILE\.acervo"
    exit 0
}

if (-not $From -and (Test-Path (Join-Path $PSScriptRoot "acervo.exe"))) {
    # running from an unpacked release zip
    $From = $PSScriptRoot
}
if (-not $From) {
    $source = Split-Path -Parent $PSScriptRoot
    $From = Join-Path $source "target\release"
    if (-not (Test-Path (Join-Path $From "acervo.exe"))) {
        & (Join-Path $PSScriptRoot "build.ps1")
    }
}
foreach ($f in "acervo.exe", "acervo-tray.exe") {
    if (-not (Test-Path (Join-Path $From $f))) { throw "$f not found in $From" }
}

$version = (Get-Item (Join-Path $From "acervo.exe")).VersionInfo.ProductVersion
if (-not ($version -match '^\d+\.\d+\.\d+$')) { throw "could not read the version of acervo.exe" }
$dest = Join-Path $root $version

Stop-Acervo
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item (Join-Path $From "acervo.exe"), (Join-Path $From "acervo-tray.exe") $dest -Force

$shell = New-Object -ComObject WScript.Shell
$lnk = $shell.CreateShortcut($menu)
$lnk.TargetPath = Join-Path $dest "acervo.exe"
$lnk.WorkingDirectory = $dest
$lnk.IconLocation = (Join-Path $dest "acervo.exe") + ",0"
$lnk.Description = "Acervo: todos os seus jogos numa estante"
$lnk.Save()

# count hours from sign-in (the app's setting turns this off again when you switch it off)
$settings = Join-Path $env:USERPROFILE ".acervo\settings.json"
$startup = $true
if (Test-Path $settings) {
    try { $s = Get-Content -Raw $settings | ConvertFrom-Json; if ($s.startWithWindows -eq $false) { $startup = $false } } catch {}
}
if ($startup) {
    Set-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "Acervo" -Value ('"' + (Join-Path $dest "acervo-tray.exe") + '"')
}

# other version folders (older installs) go
Get-ChildItem -Path $root -Directory -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^\d+\.\d+\.\d+' -and $_.Name -ne $version } | ForEach-Object {
    Remove-Item -Recurse -Force $_.FullName -ErrorAction SilentlyContinue
}

Write-Host "Instalado em $dest"
Write-Host "Atalho: $menu"
Start-Process (Join-Path $dest "acervo-tray.exe")
if (-not $NoStart) {
    Start-Process (Join-Path $dest "acervo.exe")
}
