#Requires -Version 5.1
<#
.SYNOPSIS
    Compile le loader natif noxticord.dll (Rust) pour Discord Phoenix.

.DESCRIPTION
    Cargo build --release pour la cible x86_64-pc-windows-gnu (auto-suffisante :
    les bibliothèques d'import viennent de rust-std, seul MinGW/gcc sert de
    lien — aucun Visual Studio requis). Le DLL produit est copié dans bin\.

    Prérequis : rustup (winget install Rustlang.Rustup) + MinGW
    (winget install BrechtSanders.WinLibs.POSIX.MSVCRT).

.EXAMPLE
    .\scripts\build-loader.ps1
.EXAMPLE
    .\scripts\build-loader.ps1 -Target i686-pc-windows-gnu   # 32 bits
#>
[CmdletBinding()]
param(
    [string]$Target = "x86_64-pc-windows-gnu"
)

$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $false

$Root = Split-Path -Parent $PSScriptRoot
$Loader = Join-Path $Root "loader"

# ------------------------------------------------------------- toolchain ---
$cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargo) {
    $cargoPath = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
    if (Test-Path $cargoPath) { $cargo = $cargoPath }
    else { throw "cargo introuvable. Installez Rust : winget install Rustlang.Rustup" }
}

# gcc (MinGW) pour l'étape de lien de la cible windows-gnu.
$gcc = Get-Command gcc -ErrorAction SilentlyContinue
if (-not $gcc -and $Target -like "*-pc-windows-gnu") {
    $gcc = Get-ChildItem (Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages") -Recurse `
        -Filter "gcc.exe" -Depth 4 -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -like "*mingw64\bin*" } |
        Select-Object -First 1
    if ($gcc) {
        $gccDir = Split-Path $gcc.FullName
        $env:Path = "$gccDir;$env:Path"
    } else {
        throw "gcc introuvable. Installez MinGW : winget install BrechtSanders.WinLibs.POSIX.MSVCRT"
    }
}

# ------------------------------------------------------------------ build ---
Write-Host "Build du loader ($Target)..."
Push-Location $Loader
try {
    # cargo écrit sur stderr (warnings) : avec $ErrorActionPreference = Stop,
    # une redirection 2>&1 du script ferait échouer l'appel. On relâche
    # temporairement la politique d'erreur autour du natif.
    $eap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        & $cargo build --release --target $Target 2>&1 |
            ForEach-Object { Write-Host $_ }
    } finally {
        $ErrorActionPreference = $eap
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build echoue (code $LASTEXITCODE)" }
} finally {
    Pop-Location
}

$Built = Join-Path $Loader "target\$Target\release\noxticord.dll"
if (-not (Test-Path $Built)) { throw "sortie introuvable : $Built" }

$OutDir = Join-Path $Root "bin"
if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir -Force | Out-Null }
$Out = Join-Path $OutDir "noxticord.dll"
Copy-Item $Built $Out -Force

$info = [Diagnostics.FileVersionInfo]::GetVersionInfo($Out)
Write-Host ""
Write-Host "  Fichier : $Out"
Write-Host "  Taille  : $((Get-Item $Out).Length) octets"
Write-Host "  Version : $($info.FileVersion)"
return (Resolve-Path $Out).Path
