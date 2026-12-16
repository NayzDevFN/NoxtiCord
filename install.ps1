# NoxtiCord installer (PowerShell) — cible UNIQUE : Discord Phoenix
# Usage: .\install.ps1 [-Relaunch] [-NoKill]
#
# Phoenix est un client natif RUST (pas d'Electron, pas d'app.asar) :
# NoxtiCord s'y installe comme loader NATIF (noxticord.dll) injecte par le
# lanceur noxtcord.exe. L'ancien patch de app.asar n'existe plus.
param(
    [switch]$Relaunch,
    [switch]$NoKill
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
try { [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12 } catch {}

$Repo = "NayzDevFN/NoxtiCord"
$RawUrl = "https://raw.githubusercontent.com/$Repo/main/"

$NoxDir    = Join-Path $env:LOCALAPPDATA "Noxticord"
$Dll       = Join-Path $NoxDir "noxticord.dll"
$Exe       = Join-Path $NoxDir "noxtcord.exe"
$InstallJs = Join-Path $NoxDir "install.json"
$Lnk       = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\NoxtiCord (Phoenix).lnk"

$Markers = @("discord-packaging.json", "discord_media.exe")

function Invoke-Download([string]$Uri, [string]$OutFile) {
    Invoke-WebRequest -Uri $Uri -OutFile $OutFile -UseBasicParsing -TimeoutSec 180
    # Fichier venant d'Internet : on retire le Mark of the Web.
    Unblock-File -LiteralPath $OutFile -ErrorAction SilentlyContinue
}

# ------------------------------------------------------------- detection

function Get-PhoenixExe([string]$Dir) {
    $packaging = Join-Path $Dir "discord-packaging.json"
    if (Test-Path $packaging) {
        try {
            $pkg = Get-Content $packaging -Raw -Encoding UTF8 | ConvertFrom-Json
            $name = $pkg.runtime_executable
            if ($name -and (Split-Path $name -Leaf) -eq $name -and (Test-Path (Join-Path $Dir $name))) {
                return Join-Path $Dir $name
            }
        } catch {}
    }
    foreach ($n in "Discord.exe", "DiscordDevelopment.exe", "DiscordCanary.exe", "DiscordPTB.exe") {
        $p = Join-Path $Dir $n
        if (Test-Path $p) { return $p }
    }
    return $null
}

function Test-PhoenixDir([string]$Dir) {
    if (-not (Test-Path $Dir)) { return $false }
    if (Test-Path (Join-Path $Dir "Update.exe")) { return $false }              # Electron
    if (Test-Path (Join-Path $Dir "resources\app.asar")) { return $false }      # Electron
    foreach ($m in $Markers) { if (Test-Path (Join-Path $Dir $m)) { return $null -ne (Get-PhoenixExe $Dir) } }
    return $false
}

function Get-Phoenix {
    $found = @()
    $roots = Get-ChildItem $env:LOCALAPPDATA -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -like "Discord*" }
    foreach ($r in $roots) {
        $candidates = @()
        if ($r.Name -ieq "DiscordPhoenix") { $candidates += (Join-Path $r.FullName "app") }
        $candidates += (Get-ChildItem $r.FullName -Directory -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -like "phoenix-*" } | ForEach-Object { $_.FullName })
        foreach ($dir in $candidates) {
            if (Test-PhoenixDir $dir) {
                $ver = Split-Path $dir -Leaf
                if ($ver -like "phoenix-*") { $ver = $ver.Substring(8) } else { $ver = "local" }
                $found += [pscustomobject]@{ dir = $dir; exe = (Get-PhoenixExe $dir); version = $ver }
            }
        }
    }
    return $found | Sort-Object version -Descending
}

function Assert-Phoenix {
    $list = @(Get-Phoenix)
    if ($list.Count -eq 0) {
        Write-Host ""
        Write-Host "Aucune installation Discord Phoenix trouvee dans $env:LOCALAPPDATA" -ForegroundColor Red
        Write-Host ""
        Write-Host "NoxtiCord ne supporte plus l'Electron Discord (Stable/Canary/PTB classiques)."
        Write-Host "Phoenix est un client natif Rust sans runtime JavaScript."
        $electron = Get-ChildItem $env:LOCALAPPDATA -Directory -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -like "Discord*" } |
            ForEach-Object { Get-ChildItem $_.FullName -Directory -Filter "app-*" -ErrorAction SilentlyContinue } |
            Where-Object { Test-Path (Join-Path $_.FullName "resources\app.asar") } |
            Select-Object -First 1
        if ($electron) { Write-Host "(Un Discord Electron est installe, mais il n'est plus compatible.)" -ForegroundColor Yellow }
        Write-Host ""
        Write-Host "Pour obtenir Phoenix :"
        Write-Host "  1. ouvrez Discord -> Reglages -> Phoenix -> Passer a Phoenix ;"
        Write-Host "  2. ou installez le build Phoenix officiel, puis relancez cette commande."
        exit 1
    }
    return $list
}

# ------------------------------------------------------- fichiers d'install

function Get-File([string]$RelPath, [string]$OutPath) {
    # D'abord le depot local (clone), sinon GitHub. $PSScriptRoot est vide
    # en contexte `irm ... | iex` : dans ce cas on telecharge direct.
    $local = $null
    if ($PSScriptRoot) { $local = Join-Path $PSScriptRoot ($RelPath -replace "/", "\") }
    if ($local -and (Test-Path $local)) { Copy-Item $local $OutPath -Force; return }
    Write-Host "telechargement: $RelPath"
    Invoke-Download ($RawUrl + $RelPath) $OutPath
}

function Install-Files {
    if (-not (Test-Path $NoxDir)) { New-Item -ItemType Directory -Path $NoxDir -Force | Out-Null }
    foreach ($d in "settings", "themes") { $p = Join-Path $NoxDir $d; if (-not (Test-Path $p)) { New-Item -ItemType Directory -Path $p -Force | Out-Null } }
    Get-File "bin/noxticord.dll" $Dll
    Get-File "noxtcord.exe" $Exe
    if (-not (Test-Path $Dll)) { Write-Error "echec: $Dll absent"; exit 1 }
    if (-not (Test-Path $Exe)) { Write-Error "echec: $Exe absent"; exit 1 }
    Write-Host "installe: $NoxDir"

    # Anciens parametres (version Electron) : settings/ et themes/ sont
    # repris tels quels, sans ecraser un fichier deja present.
    $legacy = Join-Path $env:APPDATA "Noxticord"
    if (Test-Path $legacy) {
        $n = 0
        foreach ($sub in "settings", "themes") {
            $src = Join-Path $legacy $sub
            $dst = Join-Path $NoxDir $sub
            if (-not (Test-Path $src)) { continue }
            Get-ChildItem $src -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -notmatch "\.bak" } | ForEach-Object {
                $target = Join-Path $dst $_.Name
                if (-not (Test-Path $target)) { Copy-Item $_.FullName $target; $script:n++ }
            }
        }
        if ($n -gt 0) { Write-Host "parametres anterieurs migres: $n fichier(s) depuis $legacy" }
    }
}

function New-Shortcut {
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($Lnk)
    $s.TargetPath = $Exe
    $s.WorkingDirectory = $NoxDir
    $s.Description = "Discord Phoenix avec NoxtiCord"
    $s.Save()
    Write-Host "raccourci: $Lnk"
}

function Stop-Noxticord {
    if ($NoKill) { return }
    Stop-Process -Name "noxtcord" -Force -ErrorAction SilentlyContinue
    # Phoenix verrouille noxticord.dll en mémoire tant qu'il tourne :
    # on ne touche jamais a l'Electron Discord, seulement a Phoenix.
    Get-Process -ErrorAction SilentlyContinue | Where-Object {
        $_.Path -like "*\phoenix-*" -or $_.Path -like "*\DiscordPhoenix\app\*"
    } | ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Seconds 2
}

# ------------------------------------------------------------------ run

$phoenix = Assert-Phoenix
foreach ($p in $phoenix) { Write-Host "phoenix: $($p.version)  $($p.exe)" }

Stop-Noxticord
Install-Files
New-Shortcut

$phoenix | ForEach-Object {
    [pscustomobject]@{ version = $_.version; exe = $_.exe }
} | ConvertTo-Json | Set-Content -Path $InstallJs -Encoding UTF8

if ($Relaunch) {
    Write-Host "Lancement de Discord Phoenix avec NoxtiCord..."
    Start-Process -FilePath $Exe -ArgumentList "--launch"
} else {
    Write-Host "Fini. Ouvrez « NoxtiCord (Phoenix) » (menu Demarrer) pour lancer Phoenix avec NoxtiCord."
}
