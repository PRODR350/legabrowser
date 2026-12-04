# Démarre le serveur local (sans Docker) puis l'application Windows.
param([string]$Samples = "C:\Program Files\Image-Line\FL Studio 2026\Data\Patches\Packs")

$root = $PSScriptRoot
$server = "$root\target\release\legasplice-server.exe"
$app = "$root\target\release\legasplice-desktop.exe"

function Test-Server {
    try { (Invoke-WebRequest http://127.0.0.1:8787/health -TimeoutSec 2).StatusCode -eq 200 } catch { $false }
}

if (-not (Test-Path $server) -or -not (Test-Path $app)) {
    cargo build --release -p legasplice-server -p legasplice-desktop --manifest-path "$root\Cargo.toml"
    if ($LASTEXITCODE) { exit 1 }
}

if (-not (Test-Server)) {
    if (-not (Test-Path $Samples)) { Write-Error "Dossier de samples introuvable : $Samples"; exit 1 }
    $env:LS_LIBRARY_DIR = $Samples
    $env:LS_DATA_DIR = "$root\data"
    # Fermer la fenêtre réduite du serveur l'arrête.
    Start-Process $server -WindowStyle Minimized
    foreach ($i in 1..40) { if (Test-Server) { break }; Start-Sleep -Milliseconds 250 }
    if (-not (Test-Server)) { Write-Error "Le serveur n'a pas démarré (port 8787 déjà pris ?)"; exit 1 }
}

Start-Process $app
