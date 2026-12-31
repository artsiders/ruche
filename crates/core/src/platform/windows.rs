//! Vérifié avec le vrai Claude Desktop par `distribution/windows/essai.ps1`.
use crate::lang::tr;
use crate::say;
use crate::Instance;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::RestartManager::{RmEndSession, RmRegisterResources, RmShutdown, RmStartSession};

/// Nom donné par Windows au paquet de Claude Desktop, identique partout.
const PACKAGE: &str = "Claude_pzs8sxrjxfjjc";
const TASK: &str = "Ruche, sauvegarde automatique";
const NO_CONSOLE: u32 = 0x0800_0000;

fn folder(variable: &str, default: &str) -> PathBuf {
    std::env::var_os(variable).map_or_else(|| super::home().join(default), PathBuf::from)
}

fn local() -> PathBuf {
    folder("LOCALAPPDATA", "AppData\\Local")
}

/// Les versions récentes de Claude rangent leurs données hors du paquet ; les anciennes, dans le
/// dossier privé du paquet, ou dans `AppData\Roaming` avant qu'il existe.
pub fn claude_data_dir() -> PathBuf {
    let recent = local().join("Claude-Data").join(PACKAGE.to_lowercase());
    let packaged = local().join("Packages").join(PACKAGE).join("LocalCache\\Roaming\\Claude");
    let classic = folder("APPDATA", "AppData\\Roaming").join("Claude");
    [&recent, &packaged, &classic]
        .into_iter()
        .find(|d| d.join("claude_desktop_config.json").exists() || d.join("config.json").exists())
        .unwrap_or(&recent)
        .clone()
}

pub fn config_dir() -> PathBuf {
    folder("APPDATA", "AppData\\Roaming").join("Ruche")
}

/// Tant que l'app tourne, Chromium garde `lockfile` ouvert : on peut le lire, mais pas y écrire.
pub fn is_running(data_dir: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(data_dir.join("lockfile")).is_err_and(|e| {
        matches!(e.raw_os_error(), Some(n) if n == ERROR_SHARING_VIOLATION as i32 || n == ERROR_LOCK_VIOLATION as i32)
    })
}

pub fn can_manage() -> bool {
    true
}

pub fn has_tray() -> bool {
    false
}

// ------------------------------------------------------------------ ouvrir, fermer

fn claude_exe() -> io::Result<PathBuf> {
    if let Some(exe) = std::env::var_os("CLAUDE_DESKTOP_BIN") {
        return Ok(exe.into());
    }
    [local().join("Microsoft\\WindowsApps\\claude-desktop.exe"), local().join("AnthropicClaude\\claude.exe")]
        .into_iter()
        // Le premier est un alias de Windows : il existe, mais ne se lit pas comme un fichier.
        .find(|p| p.symlink_metadata().is_ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr("Claude Desktop n'est pas installé, ou pas à jour", "Claude Desktop is not installed, or not up to date")))
}

/// Ouvre l'instance ou la met au premier plan, avec un lien `claude://` éventuel.
pub fn launch(instance: &Instance, link: Option<&str>) -> io::Result<()> {
    let mut cmd = Command::new(claude_exe()?);
    if std::env::var_os("CLAUDECODE").is_some() {
        // Ruche lancée depuis une session Claude Code : ses variables ne concernent pas l'instance.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().to_uppercase().starts_with("CLAUDE") {
                cmd.env_remove(name);
            }
        }
    }
    if instance.data_dir != claude_data_dir() {
        std::fs::create_dir_all(&instance.data_dir)?;
        let mut arg = std::ffi::OsString::from("--user-data-dir=");
        arg.push(&instance.data_dir);
        cmd.arg(arg);
    }
    // Sinon Claude garderait ouverte la sortie de `ruche launch`, et qui la lit attendrait sa fermeture.
    for name in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: change une option de nos propres sorties ; sans sortie, l'appel échoue sans effet.
        unsafe { SetHandleInformation(GetStdHandle(name), HANDLE_FLAG_INHERIT, 0) };
    }
    cmd.args(link).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop)
}

/// Demande à l'instance de quitter, comme Windows avant une mise à jour : elle enregistre tout.
/// Fermer sa fenêtre ne suffirait pas, Claude reste alors près de l'horloge.
pub fn close(instance: &Instance) -> io::Result<()> {
    if !is_running(&instance.data_dir) {
        return Ok(());
    }
    let lock: Vec<u16> = instance.data_dir.join("lockfile").as_os_str().encode_wide().chain([0]).collect();
    let mut session = 0;
    let mut key = [0u16; 33];
    // SAFETY: `key` a la taille demandée (CCH_RM_SESSION_KEY + 1), `lock` se termine par zéro et vit
    // jusqu'à la fin de la session.
    unsafe {
        let started = RmStartSession(&mut session, 0, key.as_mut_ptr());
        if started != 0 {
            return Err(io::Error::from_raw_os_error(started as i32));
        }
        // Seul le programme qui tient ce fichier est concerné : celui de cette instance.
        if RmRegisterResources(session, 1, &lock.as_ptr(), 0, std::ptr::null(), 0, std::ptr::null()) == 0 {
            RmShutdown(session, 0, None);
        }
        RmEndSession(session);
    }
    for _ in 0..90 {
        if !is_running(&instance.data_dir) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(io::Error::other(say!("« {} » ne s'est pas fermée", "“{}” did not close", instance.label)))
}

/// Pas encore de raccourci par compte sous Windows : ils s'ouvrent depuis Ruche.
pub fn register(_instance: &Instance) -> io::Result<()> {
    Ok(())
}

pub fn set_tray(_on: bool) -> io::Result<()> {
    Ok(())
}

// ------------------------------------------------------------------ sauvegardes automatiques

/// Installée depuis le Microsoft Store, Ruche change de dossier à chaque version ; son alias, non.
fn own_exe() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(if super::from_store() { local().join("Microsoft\\WindowsApps\\ruche.exe") } else { exe })
}

/// Trace de la dernière programmation, pour savoir quand la refaire.
fn scheduled() -> PathBuf {
    config_dir().join("tache")
}

pub fn backups_expire_soon() -> bool {
    let age = std::fs::metadata(scheduled()).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    age.is_none_or(|a| a > Duration::from_secs(7 * 86_400))
}

/// Programme les sauvegardes avec le Planificateur de tâches ; 0 les arrête.
pub fn schedule_backups(hours: u32) -> io::Result<()> {
    if hours == 0 {
        if schtasks(&["/Query", "/TN", TASK]).is_err() {
            return Ok(());
        }
        return schtasks(&["/Delete", "/F", "/TN", TASK]);
    }
    let exe = own_exe()?.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
    // En XML, car la commande simple ne marche pas sur batterie et ne rattrape pas un passage manqué.
    let (end, delete) = if super::from_store() {
        let day = chrono::Local::now() + chrono::TimeDelta::days(60);
        (format!("<EndBoundary>{}</EndBoundary>", day.format("%Y-%m-%dT%H:%M:%S")), "<DeleteExpiredTaskAfter>PT0S</DeleteExpiredTaskAfter>")
    } else {
        (String::new(), "")
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
         <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\
         <Triggers><TimeTrigger><Repetition><Interval>PT{hours}H</Interval></Repetition>\
         <StartBoundary>2026-01-01T00:10:00</StartBoundary>{end}</TimeTrigger></Triggers>\
         <Settings>{delete}<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\
         <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\
         <StartWhenAvailable>true</StartWhenAvailable><Priority>8</Priority></Settings>\
         <Actions><Exec><Command>{exe}</Command><Arguments>backup --auto</Arguments></Exec></Actions></Task>"
    );
    let file = config_dir().join("tache.xml");
    let bytes: Vec<u8> = std::iter::once(0xFEFF).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
    crate::settings::write_atomic(&file, &bytes)?;
    let done = schtasks(&["/Create", "/F", "/TN", TASK, "/XML", &file.to_string_lossy()]);
    let _ = std::fs::remove_file(file);
    if done.is_ok() {
        crate::settings::write_atomic(&scheduled(), b"")?;
    }
    done
}

fn schtasks(args: &[&str]) -> io::Result<()> {
    let out = Command::new("schtasks").args(args).creation_flags(NO_CONSOLE).stdin(Stdio::null()).output()?;
    if out.status.success() {
        return Ok(());
    }
    Err(io::Error::other(say!("Planificateur de tâches : {}", "Task Scheduler: {}", String::from_utf8_lossy(&out.stderr).trim())))
}

// ------------------------------------------------------------------ divers

/// Fenêtre de choix de Windows. `None` si la personne annule.
pub fn choose_folder(from: &Path) -> io::Result<Option<PathBuf>> {
    Ok(rfd::FileDialog::new().set_directory(from).pick_folder())
}

/// Langue d'affichage de Windows ; seul le français compte ici.
pub fn language() -> Option<String> {
    // SAFETY: simple lecture d'un réglage, sans paramètre.
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    Some(if id & 0x3FF == 0x0C { "fr" } else { "en" }.into())
}

pub fn open_path(path: &Path) -> io::Result<()> {
    Command::new("explorer").arg(path).spawn().map(drop)
}

pub fn downloads_override() -> Option<PathBuf> {
    None
}

pub fn sync(_dir: &Path) {}
