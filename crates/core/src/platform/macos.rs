//! Vérifié avec le vrai Claude Desktop par `distribution/mac/essai.sh`.
//!
//! Sur Mac, Claude accepte `--user-data-dir`, mais n'empêche pas d'ouvrir deux fois le même compte,
//! et ne laisse aucun fichier disant qu'il tourne : Ruche lit la commande des programmes ouverts.
use crate::lang::tr;
use crate::say;
use crate::Instance;
use block2::RcBlock;
use objc2_app_kit::{NSApplicationActivationOptions, NSApplicationWillTerminateNotification, NSRunningApplication};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventSendOptions, NSNotification, NSNotificationCenter, NSString};
use std::ptr::NonNull;
use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

const BUNDLE_ID: &str = "com.anthropic.claudefordesktop";
const PROGRAM: &[u8] = b".app/Contents/MacOS/Claude";
const DATA_DIR: &[u8] = b"--user-data-dir=";
/// Nom de la sauvegarde automatique pour macOS.
const AGENT: &str = "dev.altplus.ruche.sauvegarde";

pub fn claude_data_dir() -> PathBuf {
    super::home().join("Library/Application Support/Claude")
}

pub fn config_dir() -> PathBuf {
    super::home().join("Library/Application Support/Ruche")
}

pub fn can_manage() -> bool {
    true
}

pub fn has_tray() -> bool {
    false
}

// ------------------------------------------------------------------ quels comptes sont ouverts

pub fn is_running(data_dir: &Path) -> bool {
    !pids(data_dir).is_empty()
}

/// Programmes Claude ouverts sur ce dossier de données.
fn pids(data_dir: &Path) -> Vec<i32> {
    let default = claude_data_dir();
    all_pids()
        .into_iter()
        .filter(|&pid| is_claude(pid))
        .filter(|&pid| command(pid).is_some_and(|c| c.unwrap_or_else(|| default.clone()) == data_dir))
        .collect()
}

fn all_pids() -> Vec<i32> {
    // SAFETY: sans tampon, l'appel donne seulement un nombre.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let mut list = vec![0i32; usize::try_from(count).unwrap_or(0) + 64];
    // SAFETY: la taille donnée est celle du tampon, en octets.
    let found = unsafe { libc::proc_listallpids(list.as_mut_ptr().cast(), (list.len() * size_of::<i32>()) as i32) };
    list.truncate(usize::try_from(found).unwrap_or(0));
    list
}

/// Le programme principal de Claude, pas ses programmes d'aide.
fn is_claude(pid: i32) -> bool {
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: la taille donnée est celle du tampon.
    let len = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    path[..usize::try_from(len).unwrap_or(0)].ends_with(PROGRAM)
}

/// Dossier donné à ce programme au lancement : `None` s'il est illisible, `Some(None)` sans dossier.
fn command(pid: i32) -> Option<Option<PathBuf>> {
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
    let mut len = 0;
    // SAFETY: `name` a trois éléments ; sans tampon, l'appel donne seulement la taille.
    if unsafe { libc::sysctl(name.as_mut_ptr(), 3, std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    let mut data = vec![0u8; len];
    // SAFETY: `len` est la taille de `data`.
    if unsafe { libc::sysctl(name.as_mut_ptr(), 3, data.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    data.truncate(len);
    parse_command(&data)
}

/// Nombre d'arguments, chemin du programme, zéros, puis les arguments séparés par des zéros.
fn parse_command(data: &[u8]) -> Option<Option<PathBuf>> {
    let (count, rest) = data.split_first_chunk::<4>()?;
    let rest = &rest[rest.iter().position(|&b| b == 0)?..];
    let rest = &rest[rest.iter().position(|&b| b != 0)?..];
    let mut args = rest.split(|&b| b == 0).take(usize::try_from(i32::from_ne_bytes(*count)).ok()?);
    Some(args.find_map(|a| a.strip_prefix(DATA_DIR)).map(|d| PathBuf::from(OsStr::from_bytes(d))))
}

// ------------------------------------------------------------------ ouvrir, fermer

fn claude_app() -> io::Result<PathBuf> {
    if let Some(app) = std::env::var_os("CLAUDE_DESKTOP_BIN") {
        return Ok(app.into());
    }
    let usual = [PathBuf::from("/Applications/Claude.app"), super::home().join("Applications/Claude.app")];
    if let Some(app) = usual.into_iter().find(|p| p.is_dir()) {
        return Ok(app);
    }
    // Rangée ailleurs : Spotlight la connaît.
    let query = format!("kMDItemCFBundleIdentifier == '{BUNDLE_ID}'");
    let out = Command::new("mdfind").arg(query).stdin(Stdio::null()).stderr(Stdio::null()).output()?;
    let found = String::from_utf8_lossy(&out.stdout);
    found
        .lines()
        .map(PathBuf::from)
        .find(|p| p.is_dir())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr("Claude Desktop n'est pas installé", "Claude Desktop is not installed")))
}

/// Ouverture en cours : deux clics rapprochés ne doivent pas ouvrir le compte deux fois.
static OPENING: Mutex<Vec<(PathBuf, Child)>> = Mutex::new(Vec::new());

/// Ouvre l'instance ou la met au premier plan, avec un lien `claude://` éventuel.
pub fn launch(instance: &Instance, link: Option<&str>) -> io::Result<()> {
    let mut opening = OPENING.lock().unwrap_or_else(|e| e.into_inner());
    opening.retain_mut(|(_, child)| matches!(child.try_wait(), Ok(None)));
    if let Some(&pid) = pids(&instance.data_dir).first() {
        return show(pid, link);
    }
    if opening.iter().any(|(dir, _)| *dir == instance.data_dir) {
        return Ok(());
    }
    let mut cmd = Command::new("open");
    // Ruche lancée depuis une session Claude Code : ses variables ne concernent pas l'instance.
    if std::env::var_os("CLAUDECODE").is_some() {
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("CLAUDE") {
                cmd.env_remove(name);
            }
        }
    }
    // `-n` : un nouveau programme, même si un autre compte est déjà ouvert.
    cmd.arg("-n").arg("-a").arg(claude_app()?).args(link);
    if instance.data_dir != claude_data_dir() {
        std::fs::create_dir_all(&instance.data_dir)?;
        let mut arg = std::ffi::OsString::from("--user-data-dir=");
        arg.push(&instance.data_dir);
        cmd.arg("--args").arg(arg);
    }
    let child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    opening.push((instance.data_dir.clone(), child));
    Ok(())
}

/// Montre un compte déjà ouvert, même si sa fenêtre a été fermée, et lui donne le lien.
fn show(pid: i32, link: Option<&str>) -> io::Result<()> {
    // Mêmes messages que macOS lors d'un clic dans le Dock ou sur un lien, mais pour ce programme précis.
    let target = NSAppleEventDescriptor::descriptorWithProcessIdentifier(pid);
    let event = |class: &[u8; 4], id: &[u8; 4]| {
        NSAppleEventDescriptor::appleEventWithEventClass_eventID_targetDescriptor_returnID_transactionID(
            u32::from_be_bytes(*class),
            u32::from_be_bytes(*id),
            Some(&target),
            -1, // numéro choisi par macOS
            0,
        )
    };
    let event = match link {
        None => event(b"aevt", b"rapp"),
        Some(link) => {
            let event = event(b"GURL", b"GURL");
            let link = NSAppleEventDescriptor::descriptorWithString(&NSString::from_str(link));
            event.setParamDescriptor_forKeyword(&link, u32::from_be_bytes(*b"----"));
            event
        }
    };
    let sent = event.sendEventWithOptions_timeout_error(NSAppleEventSendOptions::NoReply, 5.0);
    let front = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .is_some_and(|app| app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows));
    match sent {
        // Sans lien, la fenêtre au premier plan suffit.
        Err(e) if link.is_some() || !front => Err(io::Error::other(e.localizedDescription().to_string())),
        _ => Ok(()),
    }
}

/// Demande à l'instance de se fermer et attend qu'elle le soit (9 s au plus).
pub fn close(instance: &Instance) -> io::Result<()> {
    for pid in pids(&instance.data_dir) {
        // SAFETY: simple signal ; `pid` est positif, donc un seul programme est concerné.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
    for _ in 0..90 {
        if !is_running(&instance.data_dir) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(io::Error::other(say!("« {} » ne s'est pas fermée", "“{}” did not close", instance.label)))
}

/// Pas de raccourci par compte sur Mac : ils s'ouvrent depuis Ruche.
pub fn register(_instance: &Instance) -> io::Result<()> {
    Ok(())
}

pub fn set_tray(_on: bool) -> io::Result<()> {
    Ok(())
}

// ------------------------------------------------------------------ sauvegardes automatiques

/// Programme les sauvegardes avec launchd ; 0 les arrête.
pub fn schedule_backups(hours: u32) -> io::Result<()> {
    let file = super::home().join(format!("Library/LaunchAgents/{AGENT}.plist"));
    // SAFETY: lit seulement le numéro de la personne connectée.
    let session = format!("gui/{}", unsafe { libc::getuid() });
    let service = format!("{session}/{AGENT}");
    if hours == 0 {
        if file.exists() {
            std::fs::remove_file(&file)?;
        }
        let _ = launchctl(&["bootout", &service]);
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    // Ouverte sans avoir été rangée, l'app tourne depuis un dossier que macOS efface ensuite.
    if exe.components().any(|c| c.as_os_str() == "AppTranslocation") || exe.starts_with("/Volumes") {
        return Err(io::Error::other(tr("Range d'abord Ruche dans le dossier Applications, puis rouvre-la", "Move Ruche to the Applications folder first, then reopen it")));
    }
    let exe = exe.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;");
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n\
         <key>Label</key><string>{AGENT}</string>\n\
         <key>AssociatedBundleIdentifiers</key><string>dev.altplus.ruche</string>\n\
         <key>ProgramArguments</key><array><string>{exe}</string><string>backup</string><string>--auto</string></array>\n\
         <key>StartInterval</key><integer>{}</integer>\n\
         <key>ProcessType</key><string>Background</string>\n\
         </dict></plist>\n",
        hours * 3600
    );
    let loaded = launchctl(&["print", &service]).is_ok();
    if loaded && std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return Ok(());
    }
    crate::settings::write_atomic(&file, text.as_bytes())?;
    if loaded {
        let _ = launchctl(&["bootout", &service]);
    }
    let file = file.to_string_lossy();
    let mut done = launchctl(&["bootstrap", &session, &file]);
    // L'ancienne programmation met parfois un instant à s'effacer.
    for _ in 0..10 {
        if done.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
        done = launchctl(&["bootstrap", &session, &file]);
    }
    done
}

fn launchctl(args: &[&str]) -> io::Result<()> {
    let out = Command::new("launchctl").args(args).stdin(Stdio::null()).output()?;
    if out.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!("launchd : {}", String::from_utf8_lossy(&out.stderr).trim())))
}

// ------------------------------------------------------------------ divers

/// Fenêtre de choix de macOS. `None` si la personne annule.
pub fn choose_folder(from: &Path) -> io::Result<Option<PathBuf>> {
    Ok(rfd::FileDialog::new().set_directory(from).pick_folder())
}

/// ⌘Q arrête le programme sans repasser par `main` : `finish` est appelé juste avant.
pub fn before_quit(finish: fn()) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| finish());
    // SAFETY: le nom vient de macOS ; le bloc ne garde qu'une fonction.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSApplicationWillTerminateNotification),
            None,
            None,
            &block,
        )
    };
    std::mem::forget(observer); // utile jusqu'à la fin du programme
}

/// Première langue choisie dans Réglages Système, comme `fr-FR`.
pub fn language() -> Option<String> {
    objc2_foundation::NSLocale::preferredLanguages().firstObject().map(|l| l.to_string())
}

pub fn open_path(path: &Path) -> io::Result<()> {
    Command::new("open").arg(path).spawn().map(drop)
}

pub fn downloads_override() -> Option<PathBuf> {
    None
}

pub fn sync(_dir: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(args: &[&str]) -> Vec<u8> {
        let mut data = (args.len() as i32).to_ne_bytes().to_vec();
        data.extend(b"/Applications/Claude.app/Contents/MacOS/Claude\0\0\0\0");
        for a in args.iter().chain(&["HOME=/Users/a", "X=--user-data-dir=/faux"]) {
            data.extend(a.as_bytes());
            data.push(0);
        }
        data
    }

    #[test]
    fn data_dir_from_the_command() {
        let c = "/Applications/Claude.app/Contents/MacOS/Claude";
        assert_eq!(parse_command(&block(&[c])), Some(None));
        assert_eq!(parse_command(&block(&[c, "--user-data-dir=/Users/a b/x"])), Some(Some("/Users/a b/x".into())));
        assert_eq!(parse_command(&[1, 0]), None);
    }

    #[test]
    fn reads_its_own_command() {
        let me = std::process::id() as i32;
        assert!(all_pids().contains(&me));
        assert!(!is_claude(me));
        assert_eq!(command(me), Some(None));
    }
}
