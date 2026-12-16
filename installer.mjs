#!/usr/bin/env node
// NoxtiCord installer CLI — install / status / uninstall / repair
//
// Cible UNIQUE : Discord Phoenix (le client natif Rust de Discord).
// L'ancien payload Electron (patch mini app.asar) a été retiré : Phoenix
// n'a ni Electron, ni app.asar, ni runtime JavaScript. NoxtiCord s'y
// injecte désormais en natif via le lanceur noxtcord.exe + noxticord.dll.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync, spawn } from "node:child_process";

const ROOT = path.dirname(fileURLToPath(import.meta.url));
const LOCALAPPDATA = process.env.LOCALAPPDATA;

// Où NoxtiCord s'installe (indépendant de Discord).
const NOXTI_DIR = path.join(LOCALAPPDATA, "Noxticord");
const INSTALLED_DLL = path.join(NOXTI_DIR, "noxticord.dll");
const INSTALLED_EXE = path.join(NOXTI_DIR, "noxtcord.exe");
const LOADER_LOG = path.join(NOXTI_DIR, "loader.log");
const INSTALL_JSON = path.join(NOXTI_DIR, "install.json");

// Fichiers sources du dépôt (builds à produire via scripts/).
const SRC_DLL = path.join(ROOT, "bin", "noxticord.dll");
const SRC_EXE = path.join(ROOT, "noxtcord.exe");

// Marqueurs d'un build Phoenix (et non Electron).
const MARKERS = ["discord-packaging.json", "discord_media.exe"];
const CLIENT_NAMES = ["Discord.exe", "DiscordDevelopment.exe", "DiscordCanary.exe", "DiscordPTB.exe"];

// ---------------------------------------------------------------- détection

function readPackaging(dir) {
  try {
    return JSON.parse(fs.readFileSync(path.join(dir, "discord-packaging.json"), "utf8"));
  } catch {
    return null;
  }
}

/** Exécutable Phoenix dans `dir` : celui du packaging, sinon le premier connu. */
function phoenixExe(dir) {
  const pkg = readPackaging(dir);
  const name = pkg && pkg.runtime_executable;
  if (name && path.basename(name) === name && fs.existsSync(path.join(dir, name))) return name;
  for (const n of CLIENT_NAMES) if (fs.existsSync(path.join(dir, n))) return n;
  return null;
}

/** `dir` contient-il un build Phoenix (et pas l'Electron Discord) ? */
function isPhoenixDir(dir) {
  if (!fs.existsSync(dir)) return false;
  if (fs.existsSync(path.join(dir, "Update.exe"))) return false; // Electron (Squirrel)
  if (fs.existsSync(path.join(dir, "resources", "app.asar"))) return false; // Electron
  if (!MARKERS.some((m) => fs.existsSync(path.join(dir, m)))) return false;
  return !!phoenixExe(dir);
}

function channelOf(rootName) {
  const n = rootName.toLowerCase();
  if (n === "discordphoenix") return "stable";
  if (n.includes("canary")) return "canary";
  if (n.includes("ptb")) return "ptb";
  if (n.includes("development")) return "dev";
  return "stable";
}

/**
 * Toutes les installations Phoenix du poste, quel que soit le layout :
 *   - early access : %LOCALAPPDATA%\Discord\phoenix-<version>\   (+ DiscordCanary…)
 *   - dédié       : %LOCALAPPDATA%\DiscordPhoenix\app\
 */
function detectPhoenix() {
  const out = [];
  let roots = [];
  try {
    roots = fs.readdirSync(LOCALAPPDATA).filter((n) => /^Discord/i.test(n));
  } catch {
    return out;
  }
  for (const rootName of roots) {
    const root = path.join(LOCALAPPDATA, rootName);
    let entries = [];
    try {
      entries = fs.readdirSync(root, { withFileTypes: true });
    } catch {
      continue;
    }
    const candidates = [];
    if (rootName.toLowerCase() === "discordphoenix") candidates.push({ dir: path.join(root, "app"), label: "DiscordPhoenix" });
    for (const e of entries) {
      if (e.isDirectory() && e.name.startsWith("phoenix-")) candidates.push({ dir: path.join(root, e.name), label: rootName });
    }
    for (const c of candidates) {
      if (!isPhoenixDir(c.dir)) continue;
      const exe = phoenixExe(c.dir);
      const ver = path.basename(c.dir).startsWith("phoenix-") ? path.basename(c.dir).slice("phoenix-".length) : (readPackaging(c.dir)?.host_version ?? "local");
      out.push({
        dir: c.dir,
        exe: path.join(c.dir, exe),
        exeName: exe,
        channel: channelOf(c.label),
        version: String(ver),
      });
    }
  }
  // Le plus récent en premier.
  out.sort((a, b) => (a.version < b.version ? 1 : -1));
  return out;
}

/** Présence d'un Discord Electron (pour le message de refus). */
function hasElectronDiscord() {
  let roots = [];
  try {
    roots = fs.readdirSync(LOCALAPPDATA).filter((n) => /^Discord/i.test(n));
  } catch {
    return false;
  }
  for (const r of roots) {
    const root = path.join(LOCALAPPDATA, r);
    let entries = [];
    try {
      entries = fs.readdirSync(root);
    } catch {
      continue;
    }
    for (const e of entries) {
      if (e.startsWith("app-") && fs.existsSync(path.join(root, e, "resources", "app.asar"))) return true;
    }
  }
  return false;
}

function noPhoenixError() {
  console.error("Aucune installation Discord Phoenix trouvee dans " + LOCALAPPDATA);
  console.error("");
  console.error("NoxtiCord ne supporte plus l'Electron Discord (Stable/Canary/PTB classiques) :");
  console.error("Phoenix est un client natif Rust sans runtime JavaScript.");
  if (hasElectronDiscord()) {
    console.error("");
    console.error("Un Discord Electron est bien installe sur ce poste, mais il n'est plus compatible.");
  }
  console.error("");
  console.error("Pour obtenir Phoenix :");
  console.error("  1. ouvrez Discord (Electron) -> Reglages -> Phoenix -> Passer a Phoenix ;");
  console.error("  2. ou installez le build Phoenix officiel, puis relancez cette commande.");
  process.exit(1);
}

// ------------------------------------------------------- raccourcis / etat

function makeShortcut(lnk, target, args = "") {
  const ps = [
    `$s=(New-Object -ComObject WScript.Shell).CreateShortcut(${JSON.stringify(lnk)});`,
    `$s.TargetPath=${JSON.stringify(target)};`,
    `$s.Arguments=${JSON.stringify(args)};`,
    `$s.WorkingDirectory=${JSON.stringify(path.dirname(target))};`,
    `$s.Description='Discord Phoenix avec NoxtiCord';`,
    `$s.Save()`,
  ].join("");
  spawnSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore", windowsHide: true });
  return fs.existsSync(lnk);
}

function shortcutPath() {
  return path.join(
    process.env.APPDATA,
    "Microsoft",
    "Windows",
    "Start Menu",
    "Programs",
    "NoxtiCord (Phoenix).lnk"
  );
}

function isInstalled() {
  return fs.existsSync(INSTALLED_DLL) && fs.existsSync(INSTALLED_EXE);
}

function installedState() {
  return {
    dir: NOXTI_DIR,
    dll: fs.existsSync(INSTALLED_DLL),
    exe: fs.existsSync(INSTALLED_EXE),
    log: fs.existsSync(LOADER_LOG),
    logLines: fs.existsSync(LOADER_LOG)
      ? fs.readFileSync(LOADER_LOG, "utf8").trim().split(/\r?\n/).slice(-3)
      : [],
  };
}

// --------------------------------------------------------------- commandes

function killPhoenix() {
  // Seuls les processus Phoenix (jamais l'Electron Discord) : le DLL est
  // verrouillé en mémoire tant que Phoenix tourne, impossible de le remplacer.
  const ps =
    "Get-Process | Where-Object { $_.Path -like '*\\phoenix-*' -or $_.Path -like '*\\DiscordPhoenix\\app\\*' } " +
    "| ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }";
  spawnSync("powershell", ["-NoProfile", "-Command", ps], { stdio: "ignore", windowsHide: true });
}

// Migre les parametres de l'ancienne version (Electron, %APPDATA%\Noxticord)
// vers le nouveau dossier (%LOCALAPPDATA%\Noxticord) : settings/ et themes/
// sont conserves, les fichiers deja presents ne sont jamais ecrases.
function migrateLegacySettings() {
  const legacy = path.join(process.env.APPDATA || "", "Noxticord");
  if (!fs.existsSync(legacy)) return 0;
  let n = 0;
  for (const sub of ["settings", "themes"]) {
    const src = path.join(legacy, sub);
    const dst = path.join(NOXTI_DIR, sub);
    if (!fs.existsSync(src)) continue;
    for (const f of fs.readdirSync(src)) {
      if (/\.bak/i.test(f)) continue; // sauvegardes d'anciennes versions : non migrées
      const target = path.join(dst, f);
      if (fs.existsSync(target)) continue;
      fs.copyFileSync(path.join(src, f), target);
      n++;
    }
  }
  return n;
}

function cmdInstall(opts) {
  const list = detectPhoenix();
  if (!list.length) noPhoenixError();

  if (!fs.existsSync(SRC_DLL)) {
    console.error("introuvable: " + SRC_DLL);
    console.error("Build d'abord le loader : .\\scripts\\build-loader.ps1");
    process.exit(1);
  }
  if (!fs.existsSync(SRC_EXE)) {
    console.error("introuvable: " + SRC_EXE);
    console.error("Build d'abord le lanceur : .\\scripts\\build-launcher.ps1");
    process.exit(1);
  }

  if (!opts.noKill) killPhoenix();

  fs.mkdirSync(NOXTI_DIR, { recursive: true });
  fs.mkdirSync(path.join(NOXTI_DIR, "settings"), { recursive: true });
  fs.mkdirSync(path.join(NOXTI_DIR, "themes"), { recursive: true });
  fs.copyFileSync(SRC_DLL, INSTALLED_DLL);
  fs.copyFileSync(SRC_EXE, INSTALLED_EXE);
  console.log("installe: " + NOXTI_DIR);

  const migrated = migrateLegacySettings();
  if (migrated) console.log("parametres anterieurs migres: " + migrated + " fichier(s) depuis %APPDATA%\\Noxticord");

  const lnk = shortcutPath();
  if (makeShortcut(lnk, INSTALLED_EXE)) console.log("raccourci: " + lnk);

  fs.writeFileSync(
    INSTALL_JSON,
    JSON.stringify(
      { installedAt: new Date().toISOString(), phoenix: list.map((p) => ({ channel: p.channel, version: p.version, exe: p.exe })) },
      null,
      2
    )
  );

  for (const p of list) console.log(`phoenix: ${p.channel.padEnd(7)} ${p.version.padEnd(14)} ${p.exe}`);
  console.log("NoxtiCord est pret. Lancez « NoxtiCord (Phoenix) » (ou noxtcord.exe).");
}

function cmdStatus() {
  const list = detectPhoenix();
  if (!list.length) {
    console.log("Phoenix: ABSENT dans " + LOCALAPPDATA);
    if (hasElectronDiscord()) console.log("Discord Electron: present (non supporte par NoxtiCord)");
  } else {
    for (const p of list) console.log(`phoenix  ${p.channel.padEnd(7)} ${p.version.padEnd(14)} ${p.exe}`);
  }
  const st = installedState();
  console.log(
    `noxticord ${st.dll && st.exe ? "INSTALLE" : "non installe"}  (${st.dir})` +
      (st.log ? `  loader.log: ${st.logLines.length} ligne(s) derniere(s)` : "")
  );
  for (const l of st.logLines) console.log("  " + l);
}

function cmdUninstall(opts) {
  const lnk = shortcutPath();
  if (fs.existsSync(lnk)) {
    fs.unlinkSync(lnk);
    console.log("raccourci supprime");
  }
  if (!fs.existsSync(NOXTI_DIR)) {
    console.log("rien a desinstaller (" + NOXTI_DIR + " absent)");
    return;
  }
  if (!opts.noKill) spawnSync("taskkill", ["/F", "/IM", "noxtcord.exe"], { stdio: "ignore" });
  // On garde settings/ et themes/ : ils ne contiennent que des donnees utilisateur.
  for (const f of ["noxticord.dll", "noxtcord.exe", "install.json", "loader.log"]) {
    try {
      fs.unlinkSync(path.join(NOXTI_DIR, f));
    } catch {}
  }
  console.log("desinstalle (settings/ et themes/ conserves dans " + NOXTI_DIR + ")");
}

export { detectPhoenix, isPhoenixDir };

const invokedDirectly = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invokedDirectly) {
  const [, , cmd, ...rest] = process.argv;
  const opts = { noKill: false, relaunch: true };
  for (let i = 0; i < rest.length; i++) {
    const a = rest[i];
    if (a === "--no-kill") opts.noKill = true;
    else if (a === "--no-relaunch") opts.relaunch = false;
  }
  switch (cmd) {
    case "install":
    case "repair":
      cmdInstall(opts);
      break;
    case "status":
      cmdStatus();
      break;
    case "uninstall":
      cmdUninstall(opts);
      break;
    default:
      console.log("Usage: node installer.mjs <install|status|uninstall|repair> [--no-kill] [--no-relaunch]");
  }
}
