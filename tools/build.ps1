# Builds Acervo (release) and makes the package that goes into a GitHub release:
#   dist\Acervo-<version>-win-x64.zip  (acervo.exe, acervo-tray.exe, LICENSE, install.ps1)
#   dist\Acervo-<version>-win-x64.zip.sha256
# Usage: powershell -ExecutionPolicy Bypass -File tools\build.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
Write-Host "Acervo $version"

cargo build --release -p acervo -p acervo-tray
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$dist = Join-Path $root "dist"
$stage = Join-Path $dist "stage"
Remove-Item -Recurse -Force $stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item "target\release\acervo.exe", "target\release\acervo-tray.exe", "LICENSE", "tools\install.ps1" $stage

$zip = Join-Path $dist "Acervo-$version-win-x64.zip"
Remove-Item -Force $zip -ErrorAction SilentlyContinue
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip
Remove-Item -Recurse -Force $stage

$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
[IO.File]::WriteAllText("$zip.sha256", "$hash  $(Split-Path -Leaf $zip)`n")
Write-Host "package: $zip"
Write-Host "sha256:  $hash"
