# NoxtiCord uninstaller (PowerShell) — retire le loader natif de Discord Phoenix
# Usage: .\uninstall.ps1 [-Purge] [-NoKill]
#
# Phoenix n'est jamais modifie (aucun fichier Discord touche) : on retire
# simplement les fichiers NoxtiCord + le raccourci.
#   -Purge  supprime aussi settings/ et themes/ (donnees utilisateur)
param(
    [switch]$Purge,
    [switch]$NoKill
)
$ErrorActionPreference = "Stop"

$NoxDir = Join-Path $env:LOCALAPPDATA "Noxticord"
$Lnk    = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\NoxtiCord (Phoenix).lnk"

# Fermer le lanceur (il peut attendre un Phoenix en cours).
if (-not $NoKill) {
    Stop-Process -Name "noxtcord" -Force -ErrorAction SilentlyContinue
    Start-Sleep -Seconds 1
}

if (Test-Path $Lnk) {
    Remove-Item $Lnk -Force
    Write-Host "raccourci supprime"
}

if (-not (Test-Path $NoxDir)) {
    Write-Host "Rien a desinstaller ($NoxDir absent)."
    exit 0
}

foreach ($f in "noxticord.dll", "noxtcord.exe", "install.json", "loader.log", "launcher.log") {
    $p = Join-Path $NoxDir $f
    if (Test-Path $p) {
        Remove-Item $p -Force
        Write-Host "supprime: $f"
    }
}

if ($Purge) {
    foreach ($d in "settings", "themes") {
        $p = Join-Path $NoxDir $d
        if (Test-Path $p) { Remove-Item $p -Recurse -Force; Write-Host "supprime: $d/" }
    }
    Remove-Item $NoxDir -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host "dossier $NoxDir supprime"
} else {
    Write-Host "conserves: settings\ et themes\ (utilisez -Purge pour tout supprimer)"
}

Write-Host ""
Write-Host "NoxtiCord desinstalle. Discord Phoenix n'a jamais ete modifie : il fonctionne comme avant."
