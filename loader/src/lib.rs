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
}

const DLL_PROCESS_ATTACH: u32 = 1;

#[no_mangle]
pub unsafe extern "system" fn DllMain(h_module: isize, reason: u32, _reserved: isize) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        // Rien de lourd sous le loader lock : on démarre un thread dédié.
        DisableThreadLibraryCalls(h_module);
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
fn timestamp() -> String {
    let secs = SystemTime::now()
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
