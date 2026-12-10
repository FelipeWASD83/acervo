# Publishes the current version as a GitHub release (the in-app updater reads it).
# Publishing is the owner's decision: run it by hand when you want the release out.
#   powershell -ExecutionPolicy Bypass -File tools\publicar-versao.ps1
# Needs: gh logged in to the account that owns the repository, the version commit already pushed.
#
# -SoGerar <folder>: does not talk to GitHub. Builds Acervo-<version>-win-x64.zip (and its .sha256) into that folder
# from the last commit (work not committed yet stays out), the same package a release carries. The Desktop Glow
# setup uses it. The cargo target folder stays in <folder>\target, so the next run only rebuilds what changed.
param([string]$SoGerar = '')
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$version = (Select-String -Path "Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value

if ($SoGerar) {
    $out = [IO.Path]::GetFullPath($SoGerar)
    New-Item -ItemType Directory -Force $out | Out-Null
    $source = Join-Path $out 'source'
    if (Test-Path $source) { Remove-Item $source -Recurse -Force }
    New-Item -ItemType Directory -Force $source | Out-Null

    # the last commit, nothing that only exists in the folder (the Windows tar: Git Bash's would come first in its PATH)
    $tar = Join-Path $out 'source.tar'
    & git archive --format=tar -o $tar HEAD
    if ($LASTEXITCODE -ne 0) { throw "git archive failed" }
    & "$env:SystemRoot\System32\tar.exe" -xf $tar -C $source
    if ($LASTEXITCODE -ne 0) { throw "could not unpack the exported commit" }
    Remove-Item $tar -Force
    $committed = (Select-String -Path (Join-Path $source "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
    if ($committed -ne $version) { throw "Cargo.toml says $version but the last commit says $committed. Commit the version first." }

    # half the cores: a long build at 100% on every core is avoided on this PC
    $env:CARGO_TARGET_DIR = Join-Path $out 'target'
    $env:CARGO_BUILD_JOBS = [string][Math]::Max(1, [int]([Environment]::ProcessorCount / 2))
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $source "tools\build.ps1") | Out-Host
    if ($LASTEXITCODE -ne 0) { throw "the build failed (see above)" }

    $zipName = "Acervo-$version-win-x64.zip"
    foreach ($f in $zipName, "$zipName.sha256") {
        Move-Item -Force (Join-Path $source "dist\$f") (Join-Path $out $f)
    }
    Remove-Item $source -Recurse -Force
    Write-Host "package: $(Join-Path $out $zipName)"
    exit 0
}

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
