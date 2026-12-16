# Noxtcord — injection native pour Discord Phoenix

NoxtiCord est un mod pour **Discord Phoenix**, le client natif **Rust/GPUI** de Discord
(accès anticipé Nitro : **Réglages → Phoenix**).

> **Phoenix seulement.** L'Electron Discord (Stable / Canary / PTB / Development) n'est
> **plus supporté** : il n'y a plus d'`app.asar` à patcher ni de runtime JavaScript où
> charger un payload. Si vous n'avez pas Phoenix, l'installateur s'arrête avec une
> explication.

## Comment ça marche

Phoenix ne charge aucun fichier tiers à côté de son exécutable (ses imports viennent
uniquement de System32). NoxtiCord utilise donc une injection **classique et prouvée** :

1. `noxtcord.exe` détecte l'installation Phoenix
   (`%LOCALAPPDATA%\Discord\phoenix-<version>\` ou `%LOCALAPPDATA%\DiscordPhoenix\app\`,
   repérée par `discord-packaging.json` / `discord_media.exe`) ;
2. il crée le processus **en suspendu** (`CreateProcess` + `CREATE_SUSPENDED`) ;
3. il écrit le chemin de `noxticord.dll` dans sa mémoire (`VirtualAllocEx`) et met
   `LoadLibraryW(noxticord.dll)` en file d'attente sur le thread principal
   (`QueueUserAPC`) — l'APC est servi **avant le premier octet de code de Discord** ;
4. il reprend le processus et attend sa fin.

**Aucun fichier Discord n'est modifié** : une mise à jour de Phoenix ne désinstalle rien,
et le désinstalleur ne touche qu'à `%LOCALAPPDATA%\Noxticord`.

| Fichier                          | Rôle                                                        |
| -------------------------------- | ----------------------------------------------------------- |
| `bin/noxticord.dll`              | Loader natif (Rust) : journalise son chargement, crée les dossiers de données |
| `noxtcord.exe`                   | Lanceur + interface graphique (C#) : installe, injecte, désinstalle |
| `%LOCALAPPDATA%\Noxticord\loader.log` | Preuve d'injection (ligne par lancement)              |
| `%LOCALAPPDATA%\Noxticord\launcher.log` | Journal du lanceur (détection, injection, code de sortie) |

## Installation

> **Zéro avertissement Windows** : préférez la **commande PowerShell** (« one-liner »).
> Elle ne lance aucun exécutable au préalable → pas de SmartScreen. L'exécutable
> `noxtcord.exe` (double-clic) n'étant **pas signé**, Windows peut afficher
> « Microsoft Defender SmartScreen a empêché le démarrage » sur un PC tiers
> (voir [SmartScreen](#windows-bloque-noxtcordexe-microsoft-defender-smartscreen)).

### A : Exécutable `noxtcord.exe` (double-clic)

1. Téléchargez [`noxtcord.exe`](https://github.com/NayzDevFN/NoxtiCord/raw/main/noxtcord.exe) ;
2. double-cliquez — la fenêtre **NoxtiCord** s'ouvre : état de Phoenix, état de
   l'installation, boutons **Installer** / **Lancer Phoenix avec NoxtiCord** /
   **Désinstaller**, journal en direct ;
3. **tout est embarqué** : le loader `noxticord.dll` est inclus dans l'exe
   (installation hors-ligne, aucun téléchargement).

### B : One-liner PowerShell (sans clone)

```powershell
irm https://github.com/NayzDevFN/NoxtiCord/raw/main/install.ps1 | iex
```

Le script détecte Phoenix, télécharge `noxticord.dll` + `noxtcord.exe`, crée le raccourci
« NoxtiCord (Phoenix) » dans le menu Démarrer, puis vous invite à le lancer.

### C : Dépôt cloné (CLI Node.js ou PowerShell)

```powershell
.\install.ps1              # detecte Phoenix + installe + raccourci
.\install.ps1 -Relaunch    # et lance Phoenix avec le loader
.\uninstall.ps1            # retire NoxtiCord (Phoenix reste intact)
.\uninstall.ps1 -Purge     # + supprime settings/ et themes/
```

```powershell
node installer.mjs install    # idem, en Node.js
node installer.mjs status     # etat de Phoenix + de l'installation
node installer.mjs uninstall  # retire NoxtiCord
node installer.mjs repair     # re-copie les fichiers (apres un rebuild)
```

Options : `--no-kill` (ne ferme pas le lanceur en cours), `--no-relaunch`.

### Lancer Phoenix

- double-clic sur le raccourci **« NoxtiCord (Phoenix) »** (menu Démarrer) ;
- ou **Lancer Phoenix avec NoxtiCord** dans la fenêtre `noxtcord.exe` ;
- ou en ligne de commande : `noxtcord.exe --launch`.

> Ouvrir Phoenix avec son propre raccourci Discord le lance **sans** le loader : c'est
> voulu, le choix vous appartient.

## Développement / rebuild

| Fichier                    | Rôle                                                                  |
| -------------------------- | --------------------------------------------------------------------- |
| `loader/`                  | Projet Rust du loader (`cargo build` → `noxticord.dll`)                |
| `scripts/build-loader.ps1` | Build du loader → `bin/noxticord.dll`                                  |
| `scripts/build-launcher.ps1` | Compile `noxtcord.cs` (csc.exe .NET 4.x, déjà présent sur Windows) et ** embarque `bin/noxticord.dll` ** |
| `installer.mjs`            | CLI Node.js (install / status / uninstall / repair)                   |
| `install.ps1` / `uninstall.ps1` | Installateur / désinstalleur PowerShell                         |
| `.github/workflows/build-sign-launcher.yml` | CI : build loader (Rust+MSVC) + lanceur, signature SignPath |

### Compiler localement

```powershell
.\scripts\build-loader.ps1     # Rust -> bin\noxticord.dll
.\scripts\build-launcher.ps1   # noxtcord.cs -> noxtcord.exe (DLL embarquee)
.\scripts\build-launcher.ps1 -Version 1.2.0
```

Prérequis du loader : [rustup](https://rustup.rs) + MinGW
(`winget install Rustlang.Rustup` puis `winget install BrechtSanders.WinLibs.POSIX.MSVCRT`).
Aucun Visual Studio requis (cible `x86_64-pc-windows-gnu`, auto-suffisante).
Le lanceur n'a besoin que du `csc.exe` présent sur tout Windows.

> Pousser une modification de `noxtcord.cs`, de `loader/**` ou de `bin/noxticord.dll`
> déclenche le workflow **Build + Sign noxtcord.exe**, qui recompile et republie un
> `noxtcord.exe` **signé** (dès que les secrets SignPath sont configurés).

## Diagnostic

```powershell
node installer.mjs status        # Phoenix vu ? installation presente ? derniere injection ?
Get-Content "$env:LOCALAPPDATA\Noxticord\loader.log" -Tail 20
Get-Content "$env:LOCALAPPDATA\Noxticord\launcher.log" -Tail 20
```

- **`loader.log` contient une ligne** → le DLL est bien chargé dans le processus
  Phoenix (c'est la preuve d'injection : le journal est écrit *depuis* Phoenix) ;
- **`launcher.log` s'arrête à « APC LoadLibraryW en file d'attente »** → le processus
  n'a pas démarré, regardez le code d'erreur affiché ;
- **« Discord Phoenix est déjà ouvert »** → fermez Phoenix avant de relancer.

### Dépannage

| Symptôme                                            | Solution                                                                       |
| --------------------------------------------------- | ------------------------------------------------------------------------------ |
| « Aucune installation Discord Phoenix trouvee »     | Installez Phoenix : Discord → **Réglages → Phoenix → Passer à Phoenix**        |
| « Microsoft Defender SmartScreen a empêché… »        | Voir [SmartScreen](#windows-bloque-noxtcordexe-microsoft-defender-smartscreen) |
| Le loader ne se charge plus après une MAJ Phoenix    | `node installer.mjs repair` puis relancez via le raccourci NoxtiCord            |
| La GUI ne s'ouvre pas (erreur « Jeton inattendu »)   | `installer-gui.ps1` n'existe plus : utilisez `noxtcord.exe`                     |
| Phoenix ne démarre pas du tout                       | Lancez-le une fois avec son raccourci Discord pour vérifier qu'il fonctionne    |
| Tout remettre d'origine                              | `.\uninstall.ps1 -Purge`                                                       |

## Windows bloque noxtcord.exe (Microsoft Defender SmartScreen)

Sur un autre PC, Windows affiche :

> **Windows a protégé votre ordinateur**
> Microsoft Defender SmartScreen a empêché le démarrage d'une application non reconnue.

**Cause** : `noxtcord.exe` est un exécutable **non signé numériquement** *et* téléchargé
depuis Internet. Windows ajoute la marque « Mark of the Web », et SmartScreen bloque tout
exécutable non signé / sans réputation. Ce n'est pas un virus : c'est le comportement par
défaut de Windows pour tout binaire inconnu.

### Solution immédiate

Méthode 1 — depuis la fenêtre d'avertissement : **Plus d'informations** → **Exécuter quand même**.

Méthode 2 — débloquer le fichier une bonne fois pour toutes :

```powershell
Unblock-File -LiteralPath "C:\chemin\vers\noxtcord.exe"
```

ou : clic droit → **Propriétés** → cocher **Débloquer** → OK.

### Solution définitive

1. **Signer le code** — voir [SignPath](#signature-du-code-signpath) ;
2. **Soumettre le fichier à Microsoft** : <https://www.microsoft.com/wdsi/filesubmission>
   (gratuit, délai de quelques jours à quelques semaines, à refaire à chaque version
   majeure tant que le fichier n'est pas signé).

## Signature du code (SignPath)

Le dépôt est prêt pour la **signature gratuite** de la
[SignPath Foundation](https://signpath.org/apply) aux projets open source.

### Mise en route (une seule fois)

1. Déposez votre projet : <https://signpath.org/apply> (dépôt public GitHub requis) ;
2. créez un *Project* + une *Signing Policy* (ex. `release-signing`) ;
3. installez l'[application SignPath GitHub](https://github.com/apps/signpath) et
   autorisez l'accès à `NayzDevFN/NoxtiCord` ;
4. **Settings → Secrets and variables → Actions → New repository secret** : créez les
   4 secrets `SIGNPATH_API_TOKEN`, `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`,
   `SIGNPATH_SIGNING_POLICY_SLUG` ;
5. lancez **Actions → Build + Sign noxtcord.exe → Run workflow**.

La CI build d'abord le loader Rust, compile `noxtcord.cs`, fait signer l'artefact, puis
**commit `noxtcord.exe` signé** dans le dépôt.

> Un certificat OV/EV acheté donne le même résultat hors GitHub :
> `-CertificatePath` / `-CertificateThumbprint` de `scripts/build-launcher.ps1`.

## Après une mise à jour Discord / Phoenix

Rien à faire : NoxtiCord ne modifie aucun fichier Discord. Si le raccourci Discord vous
lance Phoenix sans loader, c'est normal — utilisez le raccourci **« NoxtiCord (Phoenix) »**.
Un rebuild du loader après une MAJ majeure : `node installer.mjs repair`.

## Limites et feuille de route

Le socle (détection, installation, injection prouvée, journaux) est en place.
Les **fonctionnalités** — thèmes, plugins, panneau de réglages dans Phoenix — demandent
des hooks dans le rendu **GPUI** de Phoenix (signatures par build, comme font Sunbird et
PhoeCord) : c'est la phase suivante, le `loader/` est le point d'accueil prévu pour ce
code. L'ancien payload JavaScript (patch `app.asar`, thèmes CSS, Monaco) a été retiré :
il n'a pas d'équivalent direct sans runtime JS.

## Contenu du dépôt

| Fichier                                       | Rôle                                                  |
| --------------------------------------------- | ----------------------------------------------------- |
| `loader/`                                     | Loader natif Rust (source + config cargo)             |
| `bin/noxticord.dll`                           | Loader compilé (embarqué dans `noxtcord.exe`)         |
| `noxtcord.cs` / `noxtcord.exe`                | Lanceur graphique : double-clic = GUI, `--launch` = injection |
| `installer.mjs`                               | CLI Node.js (install/status/uninstall/repair)         |
| `install.ps1` / `uninstall.ps1`               | Installeur / désinstalleur PowerShell                 |
| `Noxticord Installer.bat`                     | Double-clic → ouvre `noxtcord.exe`                    |
| `scripts/build-loader.ps1`                    | Build du loader Rust → `bin/noxticord.dll`            |
| `scripts/build-launcher.ps1`                  | Compile (et signe) `noxtcord.exe` avec le DLL embarqué |
| `.github/workflows/build-sign-launcher.yml`   | CI : loader + lanceur, signature SignPath             |

## Prérequis

-   **Discord Phoenix** installé (accès anticipé Nitro : Réglages → Phoenix)
-   Windows 10 / 11 **x64**
-   Aucune dépendance pour l'installation : PowerShell **ou** `noxtcord.exe`
    (Node.js ≥ 18 uniquement pour la CLI `installer.mjs`)

## Avertissement

Modifier Discord (y compris Phoenix) viole les conditions d'utilisation de Discord.
Usage à vos risques et périls. NoxtiCord n'est pas affilié à Discord Inc.
