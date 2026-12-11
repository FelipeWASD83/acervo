# Runs the native build (acervo-native.exe, no WebView) on a COPY of your data, to try it before deciding.
#   - the copy lives in %LOCALAPPDATA%\Acervo-teste-nativa; %USERPROFILE%\.acervo is only read, never written
#   - no shortcut, no Run entry, nothing installed; the installed Acervo and its tray watcher keep working as always
#   - a tray watcher of its own runs beside the installed one while the test window is open (a second Acervo icon in
#     the tray), so "close Acervo when a game starts" works in the test; it stops when the window closes
#   - your hours keep being counted by the installed watcher in your real data; what you change in the test
#     (collections, hidden games, own art, settings) stays only in the copy
#
#   powershell -ExecutionPolicy Bypass -File tools\testar-nativa.ps1              (reuses the copy if there is one)
#   powershell -ExecutionPolicy Bypass -File tools\testar-nativa.ps1 -NovaCopia   (copies your data again)
#   powershell -ExecutionPolicy Bypass -File tools\testar-nativa.ps1 -Apagar      (deletes the copy)
#   -Gpu: draws on the graphics card instead of WARP (more memory; only to compare)
param(
    [switch]$NovaCopia,
    [switch]$Apagar,
    [switch]$Gpu
)
$ErrorActionPreference = "Stop"

$repo = Split-Path $PSScriptRoot -Parent
$release = Join-Path $repo "target\release"
$app = Join-Path $release "acervo-native.exe"
$tray = Join-Path $release "acervo-tray.exe"
$real = Join-Path $env:USERPROFILE ".acervo"
$copy = Join-Path $env:LOCALAPPDATA "Acervo-teste-nativa"
$marker = Join-Path $copy ".copia-de-teste"

function Remove-Copy {
    if (-not (Test-Path $copy)) { return }
    # only a folder this script made is ever deleted
    if (-not (Test-Path $marker)) { throw "A pasta $copy existe mas não foi criada por este script; não vou apagar." }
    Remove-Item -Recurse -Force $copy
}

if (Get-Process -Name "acervo-native" -ErrorAction SilentlyContinue) {
    Write-Host "A versão nativa já está aberta. Feche ela antes." -ForegroundColor Yellow
    exit 1
}

if ($Apagar) {
    Remove-Copy
    Write-Host "Cópia de teste apagada."
    exit 0
}

if (-not (Test-Path $app) -or -not (Test-Path $tray)) {
    Write-Host "Compilando a versão nativa e o vigia (uma vez só)..."
    Push-Location $repo
    try { cargo build --release -j 12 -p acervo-native -p acervo-tray } finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw "A compilação falhou." }
}

if ($NovaCopia) { Remove-Copy }
if (-not (Test-Path $copy)) {
    if (-not (Test-Path $real)) { throw "Não achei seus dados em $real." }
    Write-Host "Copiando seus dados para $copy ..."
    New-Item -ItemType Directory -Force $copy | Out-Null
    Set-Content -Path $marker -Value "Cópia dos dados do Acervo para testar a versão nativa (tools\testar-nativa.ps1)." -Encoding utf8
    Get-ChildItem -Force $real | Where-Object { $_.Name -notin @("webview", "live.json", "acervo.db", "acervo.db-wal", "acervo.db-shm") } | ForEach-Object {
        Copy-Item -Recurse -Force $_.FullName (Join-Path $copy $_.Name)
    }
    # the database is in use by the installed watcher: SQLite's own backup gives a consistent copy; without Python,
    # the three files are copied together (SQLite finishes the journal when the copy opens)
    $db = Join-Path $real "acervo.db"
    $done = $false
    if (Get-Command python -ErrorAction SilentlyContinue) {
        $py = "import sqlite3,sys`na=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True)`nb=sqlite3.connect(sys.argv[2])`na.backup(b)`nb.close();a.close()"
        python -c $py $db (Join-Path $copy "acervo.db")
        $done = ($LASTEXITCODE -eq 0)
    }
    if (-not $done) {
        foreach ($f in @("acervo.db", "acervo.db-wal", "acervo.db-shm")) {
            $p = Join-Path $real $f
            if (Test-Path $p) { Copy-Item -Force $p (Join-Path $copy $f) }
        }
    }
}

$env:ACERVO_HOME = $copy
if ($Gpu) { $env:ACERVO_RENDER = "gpu" } else { Remove-Item Env:ACERVO_RENDER -ErrorAction SilentlyContinue }
Remove-Item Env:ACERVO_NO_TRAY -ErrorAction SilentlyContinue

Write-Host "Abrindo a versão nativa (dados em $copy)."
$watcher = Start-Process -FilePath $tray -PassThru
$p = Start-Process -FilePath $app -PassThru
$p.WaitForExit()
# the test watcher stops with the window (it only knows the copy)
& $tray --quit
Start-Sleep -Milliseconds 500
if (-not $watcher.HasExited) { Stop-Process -Id $watcher.Id -Force -ErrorAction SilentlyContinue }
Write-Host "Fechado. Seus dados de verdade não foram tocados."
