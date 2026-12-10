# Publishes the current version as a GitHub release (the in-app updater reads it).
# Publishing is the owner's decision: run it by hand when you want the release out.
#   powershell -ExecutionPolicy Bypass -File tools\publicar-versao.ps1
# Needs: gh logged in to the account that owns the repository, the version commit already pushed.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
& (Join-Path $PSScriptRoot "build.ps1")
$zip = "dist\Acervo-$version-win-x64.zip"

# release notes: the CHANGELOG section of this version
$log = Get-Content -Raw -Encoding UTF8 "CHANGELOG.md"
$m = [regex]::Match($log, "(?ms)^## $([regex]::Escape($version)) .*?(?=^## |\z)")
$notes = if ($m.Success) { $m.Value.Trim() } else { "Acervo $version" }
$notesFile = Join-Path $env:TEMP "acervo-notes-$version.md"
[IO.File]::WriteAllText($notesFile, $notes)

gh release create "v$version" $zip "$zip.sha256" --title "Acervo $version" --notes-file $notesFile
Remove-Item $notesFile
