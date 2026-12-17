//! NoxtiCord — loader natif pour Discord Phoenix.
//!
//! Ce DLL est injecté dans le processus Phoenix par le lanceur
//! (`noxtcord.exe`) via `CreateProcess` en suspendu +
//! `QueueUserAPC(LoadLibraryW)`. Discord Phoenix est un client Rust/GPUI :
//! il n'y a ni Electron, ni runtime JavaScript, ni `app.asar` — d'où ce
//! loader natif qui remplace l'ancien payload JS.
//!
//! Phase 1 : preuve d'injection + journal + socle (répertoires de données).
//! Les hooks internes (thèmes/plugins) viendront par-dessus.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[allow(non_snake_case)]
extern "system" {
    fn DisableThreadLibraryCalls(hModule: isize) -> i32;
    #[allow(non_snake_case)]
    fn CreateThread(
        lpSecurityAttributes: isize,
        dwStackSize: usize,
        lpStartAddress: isize,
        lpParameter: isize,
        dwCreationFlags: u32,
        lpThreadId: *mut u32,
    ) -> isize;
    fn GetModuleFileNameW(hModule: isize, lpFilename: *mut u16, nSize: u32) -> u32;
    fn GetModuleHandleW(lpModuleName: *const u16) -> isize;
    fn VirtualQuery(
        lpAddress: isize,
        lpBuffer: *mut MemoryBasicInformation,
        dwLength: usize,
    ) -> usize;
    fn ReadProcessMemory(
        hProcess: isize,
        lpBaseAddress: isize,
        lpBuffer: *mut u8,
        nSize: usize,
        lpNumberOfBytesRead: *mut usize,
    ) -> i32;
    fn GetCurrentProcess() -> isize;
    fn VirtualProtect(
        lpAddress: isize,
        dwSize: usize,
        flNewProtect: u32,
        lpflOldProtect: *mut u32,
    ) -> i32;
}

const PAGE_READWRITE: u32 = 0x04;

/// `MEMORY_BASIC_INFORMATION` x64 (48 octets, compatible SDK ancien et récent :
/// `PartitionId` tombe dans le padding, `RegionSize` reste à l'offset 24).
#[repr(C)]
struct MemoryBasicInformation {
    base_address: isize,
    allocation_base: isize,
    allocation_protect: u32,
    _pad: u32,
    region_size: usize,
    state: u32,
    protect: u32,
    type_: u32,
}

const MEM_COMMIT: u32 = 0x1000;
const PAGE_GUARD: u32 = 0x100;
const PAGE_NOACCESS: u32 = 0x01;

/// Protections qui autorisent une lecture sans faute.
fn is_readable(protect: u32) -> bool {
    protect & PAGE_GUARD == 0
        && protect & PAGE_NOACCESS == 0
        && matches!(
            protect & 0xff,
            0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80
        )
}

const DLL_PROCESS_ATTACH: u32 = 1;

#[no_mangle]
pub unsafe extern "system" fn DllMain(h_module: isize, reason: u32, _reserved: isize) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        DisableThreadLibraryCalls(h_module);

        // Phase 2 — application du thème SYNCHRONEMENT, ici, et non dans le
        // worker : ce DLL est chargé par une APC sur le fil principal de
        // Phoenix, AVANT son point d'entrée. Phoenix parse son JSON de thèmes
        // built-in au démarrage de l'UI — en patchant avant, on gagne la
        // course par construction (une expérience a prouvé le contraire :
        // patch à +2 s depuis le worker = trop tard, l'UI restait d'origine).
        // Sous le loader lock : uniquement lecture de fichier, scan mémoire
        // et VirtualProtect — aucun appel de loader, aucun autre fil n'existe
        // encore à ce stade, donc pas de risque de blocage.
        let _ = std::panic::catch_unwind(|| {
            let home = env_dir("LOCALAPPDATA")
                .map(|p| p.join("Noxticord"))
                .unwrap_or_else(|| PathBuf::from(r"C:\Noxticord"));
            apply_theme(&home, &home.join("loader.log"));
        });

        // Le reste (journal d'injection, transparence des anciens réglages,
        // sondeur optionnel) part sur un thread dédié.
        // Signature réelle : (sec, stack, start, param, flags, threadId).
        CreateThread(
            0,
            0,
            worker as *const () as isize,
            h_module as isize,
            0,
            std::ptr::null_mut(),
        );
    }
    1
}

/// Point d'entrée du thread de travail.
unsafe extern "system" fn worker(h_module: isize) -> u32 {
    let result = std::panic::catch_unwind(|| run(h_module));
    if result.is_err() {
        // Dernier recours : on ne veut surtout pas planter Discord.
    }
    0
}

fn run(h_module: isize) {
    let home = env_dir("LOCALAPPDATA")
        .map(|p| p.join("Noxticord"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Noxticord"));

    let _ = fs::create_dir_all(home.join("settings"));
    let _ = fs::create_dir_all(home.join("themes"));

    let dll_path = module_path(h_module);
    let exe_path = std::env::current_exe().unwrap_or_default();
    let build = phoenix_build(&exe_path);

    let log = home.join("loader.log");
    let line = format!(
        "[{}] injecte pid={} build={} exe=\"{}\" dll=\"{}\"\r\n",
        timestamp(),
        std::process::id(),
        build.as_deref().unwrap_or("inconnu"),
        exe_path.display(),
        dll_path.display(),
    );
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log) {
        let _ = f.write_all(line.as_bytes());
    }

    // Le thème est déjà appliqué dans DllMain (avant l'entrée de Phoenix).
    // Ici : transparence sur les anciens réglages Electron/Vencord.
    report_legacy(&home, &log);

    // Sondeur de palette (diagnostic uniquement, coûteux) :
    //   set NOXTICORD_PROBE=1
    if std::env::var("NOXTICORD_PROBE").is_ok() {
        std::thread::sleep(std::time::Duration::from_secs(6));
        probe_palette(&log);
    }
}

/// Chemin complet du module chargé.
fn module_path(h_module: isize) -> PathBuf {
    let mut buf = vec![0u16; 4096];
    unsafe {
        let len = GetModuleFileNameW(h_module, buf.as_mut_ptr(), buf.len() as u32);
        if len == 0 {
            return PathBuf::new();
        }
        buf.truncate(len as usize);
    }
    PathBuf::from(String::from_utf16_lossy(&buf))
}

/// Version du build Phoenix, lue dans le dossier d'installation
/// (`phoenix-<version>`) ou à défaut dans `discord-packaging.json`.
fn phoenix_build(exe: &Path) -> Option<String> {
    let dir = exe.parent()?;
    // Layout early access : …\Discord\phoenix-2.0.101652\Discord.exe
    if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
        if let Some(rest) = name.strip_prefix("phoenix-") {
            return Some(rest.to_string());
        }
    }
    // Layout dédié : %LOCALAPPDATA%\DiscordPhoenix\app — version du packaging.
    let raw = fs::read_to_string(dir.join("discord-packaging.json")).ok()?;
    if let Some(v) = raw.split("\"version\"").nth(1) {
        if let Some(n) = v.split(':').nth(1) {
            let n = n
                .trim()
                .trim_end_matches(|c: char| !c.is_ascii_digit())
                .to_string();
            if !n.is_empty() {
                return Some(format!("packaging v{n}"));
            }
        }
    }
    None
}

fn env_dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).map(PathBuf::from)
}

/// Horodatage ISO-8601 (UTC).
fn timestamp() -> String {    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86400;
    let rem = secs % 86400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Conversion civil (algorithme de Howard Hinnant, sans dépendance).
    let z = days + 719468; // u64 : toujours >= 0
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!("{y:04}-{mth:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

// Évite un warning si OsStrExt devient inutilisé selon les cibles.
#[allow(dead_code)]
fn _keep(ext: &std::ffi::OsStr) -> Vec<u16> {
    ext.encode_wide().collect()
}

// ---------------------------------------------------- theme NoxtiCord -------

/// Normalise une couleur vers `#rrggbbaa` (9 caractères), le format unique
/// des 3 828 couleurs du JSON de thèmes built-in de Phoenix. Refuse tout ce
/// qui n'est pas un hexadécimal (#rgb, #rgba, #rrggbb, #rrggbbaa acceptés).
fn normalize_color(s: &str) -> Option<String> {
    let t = s.trim().strip_prefix('#')?;
    if t.is_empty() || !t.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let out = match t.len() {
        3 => format!("{}ff", t.chars().flat_map(|c| [c, c]).collect::<String>()),
        4 => t.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => format!("{t}ff"),
        8 => t.to_string(),
        _ => return None,
    };
    // Minuscules : le JSON built-in de Phoenix écrit toutes ses couleurs en
    // minuscules (`#5865f2ff`), on reste strictement dans son format.
    Some(format!("#{}", out.to_ascii_lowercase()))
}

/// Extrait les couples (jeton, couleur) du bloc `"colors"` d'un theme.json.
fn parse_theme_colors(json: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(ci) = json.find("\"colors\"") else {
        return out;
    };
    let Some(ob) = json[ci..].find('{') else {
        return out;
    };
    let start = ci + ob + 1;
    let b = json.as_bytes();
    let mut i = start;
    let mut depth = 1usize;
    while i < b.len() {
        match b[i] {
            b'{' => {
                depth += 1;
                i += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                i += 1;
            }
            b'"' => {
                let ks = i + 1;
                let Some(klen) = json[ks..].find('"') else {
                    break;
                };
                let key = json[ks..ks + klen].to_string();
                let mut j = ks + klen + 1;
                while j < b.len() && b[j] != b':' {
                    j += 1;
                }
                j += 1;
                while j < b.len() && b[j] != b'"' && b[j] != b'}' && b[j] != b',' {
                    j += 1;
                }
                if j >= b.len() || b[j] != b'"' {
                    i = j;
                    continue;
                }
                let vs = j + 1;
                let Some(vlen) = json[vs..].find('"') else {
                    break;
                };
                out.push((key, json[vs..vs + vlen].to_string()));
                i = vs + vlen + 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// Remplace, dans `doc`, toutes les valeurs `"jeton": "#xxxxxxxxx"` par
/// `color9` (longueur constante : aucune taille ne change). Renvoie le nombre
/// de remplacements effectués (0 = jeton absent de ce build).
fn patch_token(doc: &mut [u8], token: &str, color9: &[u8; 9]) -> usize {
    let key = format!("\"{token}\"");
    let mut count = 0usize;
    let mut from = 0usize;
    while let Some(rel) = find_bytes(&doc[from..], key.as_bytes()) {
        let mut p = from + rel + key.len();
        let limit = (p + 24).min(doc.len());
        // Espacement variable : on saute jusqu'au '#' de la valeur.
        while p < limit && doc[p] != b'#' {
            p += 1;
        }
        if p + 9 <= doc.len() && doc[p] == b'#' && doc[p + 1..p + 9].iter().all(u8::is_ascii_hexdigit) {
            doc[p..p + 9].copy_from_slice(color9);
            count += 1;
        }
        from = from + rel + key.len();
    }
    count
}

/// Applique `%LOCALAPPDATA%\Noxticord\settings\theme.json` au JSON de thèmes
/// built-in de Phoenix, en mémoire.
///
/// Phoenix embarque ses 4 thèmes (dark, light, midnight, darker) dans un JSON
/// de 223 Ko parsé au démarrage de l'UI. Ce DLL est chargé avant le main, donc
/// on remplace les couleurs en place — format `#rrggbbaa` = longueur
/// constante, aucune structure n'est modifiée. Aucun hook, aucune signature
/// d'instructions : si le format change, on n trouve pas et on abandonne
/// proprement (le client tourne normalement).
fn apply_theme(home: &Path, log: &Path) {
    let path = home.join("settings").join("theme.json");
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(_) => return, // pas de thème NoxtiCord : rien à faire
    };

    let mut valid: Vec<(String, [u8; 9])> = Vec::new();
    let mut invalid = 0usize;
    for (k, v) in parse_theme_colors(&raw) {
        match normalize_color(&v) {
            Some(c) => {
                let mut arr = [0u8; 9];
                arr.copy_from_slice(c.as_bytes());
                valid.push((k, arr));
            }
            None => invalid += 1,
        }
    }
    if valid.is_empty() {
        write_log(log, "[theme] theme.json : aucune couleur valide\r\n");
        return;
    }

    // Localisation du JSON built-in dans l'image du module principal.
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    if base == 0 {
        write_log(log, "[theme] module principal introuvable\r\n");
        return;
    }
    let image_size = unsafe { pe_image_size(base) };
    if image_size == 0 {
        write_log(log, "[theme] en-tête PE illisible\r\n");
        return;
    }
    let image = unsafe { std::slice::from_raw_parts(base as *const u8, image_size) };

    // Signature stable du document : son en-tête « generated ».
    let sig = b"\"generated\": \"mana-gpui/tools/gen_tokens.py";
    let Some(rel) = find_bytes(image, sig) else {
        write_log(log, "[theme] en-tête du fichier de thèmes introuvable (build Phoenix changé ?)\r\n");
        return;
    };
    // Début : la première accolade ouverte avant l'en-tête.
    let mut start = None;
    for i in (rel.saturating_sub(512)..rel).rev() {
        if image[i] == b'{' {
            start = Some(i);
            break;
        }
    }
    let Some(start) = start else {
        write_log(log, "[theme] début du fichier de thèmes introuvable\r\n");
        return;
    };
    // Fin : compteur d'accolades (hors chaînes).
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut end = None;
    for i in start..image.len() {
        let c = image[i];
        if esc {
            esc = false;
            continue;
        }
        if c == b'\\' {
            esc = true;
            continue;
        }
        if c == b'"' {
            in_str = !in_str;
            continue;
        }
        if in_str {
            continue;
        }
        if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                end = Some(i);
                break;
            }
        }
    }
    let Some(end) = end else {
        write_log(log, "[theme] fin du fichier de thèmes introuvable\r\n");
        return;
    };

    // Patch sur une copie, puis écriture protégée.
    let mut doc = image[start..=end].to_vec();
    let mut tokens_ok = 0usize;
    let mut replaced = 0usize;
    for (tok, color) in &valid {
        let n = patch_token(&mut doc, tok, color);
        if n > 0 {
            tokens_ok += 1;
            replaced += n;
        }
    }

    let addr = (base + start) as isize;
    let len = end - start + 1;
    let mut old = 0u32;
    if unsafe { VirtualProtect(addr, len, PAGE_READWRITE, &mut old) } == 0 {
        write_log(log, "[theme] VirtualProtect a échoué (page non modifiable)\r\n");
        return;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(doc.as_ptr(), addr as *mut u8, doc.len());
        let mut old2 = 0u32;
        VirtualProtect(addr, len, old, &mut old2);
    }

    let msg = format!(
        "[{}] theme: JSON built-in patché @0x{:x} ({} octets) : {}/{} jetons, {} couleurs remplacées ({} invalide(s))\r\n",
        timestamp(),
        start,
        len,
        tokens_ok,
        valid.len(),
        replaced,
        invalid,
    );
    write_log(log, &msg);
}

// ------------------------------------------- transparence anciens réglages --

/// Contenu d'un tableau JSON `"clé": [...]` (espacement toléré) ; `None` si
/// absent ou vide.
fn json_array_value(json: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":");
    let i = json.find(&pat)?;
    let rest = json[i + pat.len()..].trim_start().strip_prefix('[')?;
    let end = rest.find(']')?;
    let inner = rest[..end].trim();
    if inner.is_empty() {
        None
    } else {
        Some(inner.to_string())
    }
}

/// Noms des plugins Vencord dont `"enabled": true` — espacement variable
/// toléré (JSON pretty-printé de Vencord ou compact).
fn enabled_plugins(json: &str) -> Vec<String> {
    let mut out = Vec::new();
    let key = "\"enabled\"";
    let bytes = json.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = json[from..].find(key) {
        let pos = from + rel;
        let mut p = pos + key.len();
        while p < bytes.len() && bytes[p].is_ascii_whitespace() {
            p += 1;
        }
        if p < bytes.len() && bytes[p] == b':' {
            p += 1;
            while p < bytes.len() && bytes[p].is_ascii_whitespace() {
                p += 1;
            }
            if json[p..].starts_with("true") {
                // Nom de l'objet contenant ce « enabled » : la clé juste
                // avant le dernier « { » rencontré avant la position.
                if let Some(ob) = json[..pos].rfind('{') {
                    let before = json[..ob].trim_end();
                    if let Some(endq) = before.rfind('"') {
                        if let Some(startq) = before[..endq].rfind('"') {
                            out.push(before[startq + 1..endq].to_string());
                        }
                    }
                }
            }
        }
        from = pos + key.len();
    }
    out
}

/// Journalise ce que les anciens réglages Electron/Vencord n'ont PAS pu être
/// repris dans Phoenix (aucun moteur JS/CSS) — transparence de phase 2.
///
/// Le rapport s'exécute à chaque démarrage : si l'utilisateur réactive un
/// plugin dans ses anciens réglages, il le voit dans `loader.log`.
fn report_legacy(home: &Path, log: &Path) {
    let mut notes: Vec<String> = Vec::new();

    if let Ok(css) = fs::read_to_string(home.join("settings").join("quickCss.css")) {
        if !css.trim().is_empty() {
            notes.push(format!(
                "quickCss.css : {} octets de CSS — non applicable (Phoenix n'a aucun moteur CSS)",
                css.len()
            ));
        }
    }

    if let Ok(s) = fs::read_to_string(home.join("settings").join("settings.json")) {
        for key in ["themeLinks", "enabledThemes"] {
            if let Some(v) = json_array_value(&s, key) {
                notes.push(format!(
                    "{key} : {v} — thèmes Vencord non répliquables (pas de moteur CSS) ; \
                     utilisez %LOCALAPPDATA%\\Noxticord\\settings\\theme.json"
                ));
            }
        }
        let plugins = enabled_plugins(&s);
        if !plugins.is_empty() {
            notes.push(format!(
                "{} plugin(s) Vencord actif(s) : {} — non répliquables (Phoenix n'a pas de moteur JS)",
                plugins.len(),
                plugins.join(", ")
            ));
        }
    }

    if !notes.is_empty() {
        let mut out = String::from("[legacy] anciens réglages Electron/Vencord non repris :\r\n");
        for n in &notes {
            out.push_str(&format!("  - {n}\r\n"));
        }
        out.push_str(
            "  Applicable dans Phoenix : thème (theme.json), langue (compte Discord), \
             réglages natifs (prefs Phoenix).\r\n",
        );
        write_log(log, &out);
    }
}

// ------------------------------------------------------------ phase 2 -----

/// Jetons de palette officiels Phoenix (extraits des docs du client :
/// la palette en compte 749, on en sonde une représentative).
const PROBE_TOKENS: &[&str] = &[
    "background-base-lowest",
    "background-base-lower",
    "background-brand",
    "text-default",
    "text-muted",
    "status-online",
];

/// Cherche, en mémoire **du processus courant**, les références aux noms de
/// jetons de palette : chaque pointeur trouvé désigne probablement une
/// entrée de la table { nom -> couleur } que Phoenix utilise pour peindre.
///
/// Lecture seule uniquement : on ne modifie rien, on journalise les adresses
/// et le contexte (hex) pour la phase suivante (application d'un thème).
fn probe_palette(log: &Path) {
    let mut out = String::new();
    let base = unsafe { GetModuleHandleW(std::ptr::null()) } as usize;
    if base == 0 {
        out.push_str(&format!("[{}] probe: module principal introuvable\r\n", timestamp()));
        write_log(log, &out);
        return;
    }

    // 1. Adresse des chaînes de jetons DANS l'image du module (rdata).
    //    On lit l'en-tête PE pour connaître la taille de l'image.
    let image_size = unsafe { pe_image_size(base) };
    if image_size == 0 {
        out.push_str(&format!("[{}] probe: en-tete PE illisible\r\n", timestamp()));
        write_log(log, &out);
        return;
    }

    let mut token_addrs: Vec<(usize, &str)> = Vec::new();
    unsafe {
        let image = std::slice::from_raw_parts(base as *const u8, image_size);
        for tok in PROBE_TOKENS {
            let needle = tok.as_bytes();
            let mut from = 0usize;
            while let Some(rel) = find_bytes(&image[from..], needle) {
                let off = from + rel;
                token_addrs.push((base + off, tok));
                from = off + 1;
                if from >= image.len() {
                    break;
                }
            }
        }
    }

    out.push_str(&format!(
        "[{}] probe: image=0x{:x} size=0x{:x} jetons trouves: {}\r\n",
        timestamp(),
        base,
        image_size,
        token_addrs.len()
    ));
    for (addr, tok) in &token_addrs {
        out.push_str(&format!("  jeton \"{}\" @ 0x{:x}\r\n", tok, addr));
    }

    // 2. Parcours des régions mémoire lisibles (heap, .data, stacks) à la
    //    recherche d'octets (u64 LE) égaux à ces adresses.
    //    TOUTE lecture passe par ReadProcessMemory : si la région est
    //    libérée entre VirtualQuery et la lecture (Phoenix alloue en
    //    continu), l'appel échoue au lieu de planter le processus.
    //    (adresse du hit, début de région, taille de région, jeton)
    let mut hits: Vec<(usize, usize, usize, &str)> = Vec::new();
    let mut addr: usize = 0x10000;
    let mut mbi = MemoryBasicInformation {
        base_address: 0,
        allocation_base: 0,
        allocation_protect: 0,
        _pad: 0,
        region_size: 0,
        state: 0,
        protect: 0,
        type_: 0,
    };
    let mbi_size = std::mem::size_of::<MemoryBasicInformation>();
    let proc = unsafe { GetCurrentProcess() };
    let mut chunk = vec![0u8; 1 << 20]; // 1 Mo par lecture
    let mut scanned: usize = 0;

    unsafe {
        while addr < 0x0000_7FFF_FFFF_FFFF && hits.len() < 200 {
            let n = VirtualQuery(addr as isize, &mut mbi, mbi_size);
            if n == 0 {
                break;
            }
            if mbi.state == MEM_COMMIT && is_readable(mbi.protect) && mbi.region_size >= 8 {
                let start = mbi.base_address as usize;
                let size = mbi.region_size;
                let mut off = 0usize;
                while off + 8 <= size && hits.len() < 200 {
                    let want = (size - off).min(chunk.len());
                    let mut got = 0usize;
                    let ok = ReadProcessMemory(
                        proc,
                        (start + off) as isize,
                        chunk.as_mut_ptr(),
                        want,
                        &mut got,
                    );
                    if ok == 0 || got < 8 {
                        off += want.max(4096); // région invalide : on saute
                        continue;
                    }
                    let bytes = &chunk[..got];
                    let mut i = 0usize;
                    while i + 8 <= bytes.len() {
                        let val = u64::from_le_bytes([
                            bytes[i],
                            bytes[i + 1],
                            bytes[i + 2],
                            bytes[i + 3],
                            bytes[i + 4],
                            bytes[i + 5],
                            bytes[i + 6],
                            bytes[i + 7],
                        ]);
                        if val > 0x1000 && val < 0x0000_7FFF_FFFF_FFFF {
                            if let Some((_, tok)) =
                                token_addrs.iter().find(|(a, _)| *a as u64 == val)
                            {
                                hits.push((start + off + i, start, size, tok));
                                if hits.len() >= 200 {
                                    break;
                                }
                            }
                        }
                        i += 8;
                    }
                    off += got;
                    scanned += got;
                    if scanned > 512 << 20 {
                        break; // garde-fou : 512 Mo maximum parcourus
                    }
                }
            }
            let next = (mbi.base_address as usize).saturating_add(mbi.region_size);
            if next <= addr {
                break;
            }
            addr = next;
        }
    }

    out.push_str(&format!(
        "[{}] probe: {} reference(s) vers les jetons\r\n",
        timestamp(),
        hits.len()
    ));
    for (hit, region, rsize, tok) in hits.iter().take(60) {
        // Contexte : 48 octets autour du pointeur (hex) pour reconnaitre
        // la structure (nom -> HSLA f32 ?), strictement dans la région.
        let ctx = unsafe { hex_context(*hit, *region, *rsize, 48) };
        out.push_str(&format!(
            "  ref \"{}\" @ 0x{:x} (region 0x{:x} +0x{:x}) ctx=[{}]\r\n",
            tok, hit, region, rsize, ctx
        ));
    }

    if hits.is_empty() {
        out.push_str(
            "  aucune reference : Phoenix n'a peut-être pas encore construit \
             sa palette (relancez après ouverture complète de l'UI)\r\n",
        );
    }

    write_log(log, &out);
}

/// `SizeOfImage` de l'image PE courante (0 si illisible).
unsafe fn pe_image_size(base: usize) -> usize {
    let dos = base as *const u8;
    if *(dos as *const u16) != 0x5A4D {
        return 0; // "MZ"
    }
    let e_lfanew = *(base as *const u32).add(0x3c / 4) as usize;
    let nt = (base + e_lfanew) as *const u8;
    if *(nt as *const u32) != 0x0000_4550 {
        return 0; // "PE\0\0"
    }
    // OptionalHeader.SizeOfImage : offset 56 (PE32+) / 56 (PE32) dans l'header.
    let opt = nt.add(24);
    *(opt.add(56) as *const u32) as usize
}

/// Recherche d'une sous-séquence d'octets (Boyer-Moore-Horspool).
///
/// Le scan partiel du JSON de thèmes s'exécute dans `DllMain` : il faut que
/// la recherche reste rapide sur les ~500 Mo de l'image Phoenix (le scan
/// naïf `windows().position()` coûtait ~2 s, soit un délai de démarrage
/// visible à chaque lancement avec un `theme.json` présent).
fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    let n = needle.len();
    if n == 0 || haystack.len() < n {
        return None;
    }
    if n == 1 {
        return haystack.iter().position(|&b| b == needle[0]);
    }
    // Décalage maximal : distance depuis la dernière occurrence de chaque
    // octet dans needle[..n-1] jusqu'à la fin du motif.
    let mut shift = [n; 256];
    for (i, &b) in needle[..n - 1].iter().enumerate() {
        shift[b as usize] = n - 1 - i;
    }
    let last = n - 1;
    let limit = haystack.len() - n;
    let mut i = 0usize;
    while i <= limit {
        let tail = haystack[i + last];
        if tail == needle[last] && &haystack[i..i + n] == needle {
            return Some(i);
        }
        i += shift[tail as usize];
    }
    None
}

/// Hex d'un contexte mémoire autour de `addr`, borné à la région
/// `[region, region + rsize)` — lecture via `ReadProcessMemory` (échec
/// propre si la mémoire a été libérée entre-temps).
unsafe fn hex_context(addr: usize, region: usize, rsize: usize, span: usize) -> String {
    let region_end = region.saturating_add(rsize);
    let start = addr.saturating_sub(span / 2).max(region);
    let end = addr
        .saturating_add(span / 2)
        .saturating_add(1)
        .min(region_end)
        .max(start);
    if end <= start || end - start > 4096 {
        return String::from("hors-region");
    }
    let mut buf = vec![0u8; end - start];
    let mut got = 0usize;
    let ok = ReadProcessMemory(
        GetCurrentProcess(),
        start as isize,
        buf.as_mut_ptr(),
        buf.len(),
        &mut got,
    );
    if ok == 0 || got == 0 {
        return String::from("illisible");
    }
    let mut s = String::with_capacity(got * 3);
    for (i, b) in buf[..got].iter().enumerate() {
        if i % 8 == 0 {
            s.push('|');
        }
        s.push_str(&format!("{:02x} ", b));
    }
    s
}

/// Append au journal du loader.
fn write_log(log: &Path, text: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log) {
        let _ = f.write_all(text.as_bytes());
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    // Ancien settings.json Vencord (pretty-printe, espacement variable) :
    // seuls les plugins "enabled": true doivent etres listes, avec leur nom.
    #[test]
    fn enabled_plugins_pretty_and_compact() {
        let s = r#"{
            "useQuickCss": true,
            "plugins": {
                "MessageLogger": {
                    "enabled": true,
                    "logEdits": true
                },
                "FakeVoice": {"enabled": true, "showButtons": true},
                "BetterFolders": {
                    "enabled": false
                },
                "NoTrack": {
                    "enabled": false,
                    "disableAnalytics": true
                },
                "FollowUser": {
                    "enabled": true,
                    "followUserId": "972395790200877097"
                }
            }
        }"#;
        assert_eq!(enabled_plugins(s), vec!["MessageLogger", "FakeVoice", "FollowUser"]);
        // Le top-level "useQuickCss": true n'est pas un plugin.
        assert_eq!(enabled_plugins(r#"{"enabled": false}"#), Vec::<String>::new());
    }

    #[test]
    fn array_values_empty_and_filled() {
        let s = r#"{"themeLinks": [], "enabledThemes": ["radial", "radial"]}"#;
        assert!(json_array_value(s, "themeLinks").is_none());
        assert_eq!(
            json_array_value(s, "enabledThemes").as_deref(),
            Some(r#""radial", "radial""#)
        );
        assert!(json_array_value(s, "absent").is_none());
    }

    #[test]
    fn find_bytes_finds_first_match() {
        assert_eq!(find_bytes(b"hello world hello", b"hello"), Some(0));
        assert_eq!(find_bytes(b"hello world hello", b"world"), Some(6));
        assert_eq!(find_bytes(b"hello world hello", b"xyz"), None);
        assert_eq!(find_bytes(b"ab", b"abc"), None);
        assert_eq!(find_bytes(b"aaa", b"aa"), Some(0));
        assert_eq!(find_bytes(b"", b"a"), None);
        // Uniquement un "b" au milieu : le decalage ne doit pas le rater.
        let mut hay = vec![b'a'; 5000];
        hay.extend_from_slice(b"needle");
        hay.extend_from_slice(&[b'a'; 5000]);
        assert_eq!(find_bytes(&hay, b"needle"), Some(5000));
        // Motif present deux fois : le premier doit gagner.
        let mut hay2 = vec![b'x'; 300];
        hay2.extend_from_slice(b"MATCH");
        hay2.extend_from_slice(&[b'x'; 300]);
        hay2.extend_from_slice(b"MATCH");
        assert_eq!(find_bytes(&hay2, b"MATCH"), Some(300));
    }

    #[test]
    fn normalize_colors() {
        assert_eq!(normalize_color("#abc").as_deref(), Some("#aabbccff"));
        assert_eq!(normalize_color("#AABBCC").as_deref(), Some("#aabbccff"));
        assert_eq!(normalize_color("#11223344").as_deref(), Some("#11223344"));
        assert_eq!(normalize_color(" #deadbe ").as_deref(), Some("#deadbeff"));
        assert!(normalize_color("#12").is_none());
        assert!(normalize_color("red").is_none());
        assert!(normalize_color("#gg0000").is_none());
    }
}