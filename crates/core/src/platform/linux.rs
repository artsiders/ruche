use crate::lang::tr;
use crate::say;
use crate::settings::write_atomic;
use crate::{Instance, instances};
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Dossier de données de Claude Desktop pour l'instance par défaut.
pub fn claude_data_dir() -> PathBuf {
    super::home().join(".config/Claude")
}

/// Toujours dans `~/.config` : `XDG_CONFIG_HOME` peut être celui d'une instance.
pub fn config_dir() -> PathBuf {
    super::home().join(".config/ruche")
}

fn share() -> PathBuf {
    super::home().join(".local/share")
}

/// Chromium pose un lien `SingletonLock -> machine-PID` tant que l'app tourne.
fn main_pid(data_dir: &Path) -> Option<u32> {
    let target = fs::read_link(data_dir.join("SingletonLock")).ok()?;
    let pid = target.to_str()?.rsplit('-').next()?.parse().ok()?;
    // Après un arrêt brutal, le lien reste et le numéro peut servir à un tout autre programme.
    let command = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    String::from_utf8_lossy(&command).to_lowercase().contains("claude").then_some(pid)
}

pub fn is_running(data_dir: &Path) -> bool {
    main_pid(data_dir).is_some()
}

pub fn has_tray() -> bool {
    true
}

pub fn can_manage() -> bool {
    true
}

// ------------------------------------------------------------------ ouvrir, fermer

fn claude_bin() -> io::Result<PathBuf> {
    if let Some(bin) = std::env::var_os("CLAUDE_DESKTOP_BIN") {
        return Ok(bin.into());
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::iter::once(PathBuf::from("/usr/bin"))
        .chain(std::env::split_paths(&path))
        .map(|d| d.join("claude-desktop"))
        .find(|p| p.is_file())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, tr("Claude Desktop n'est pas installé", "Claude Desktop is not installed")))
}

/// Commande qui ouvre l'instance. Si elle l'est déjà, Chromium transmet à la fenêtre existante.
pub fn launch_command<S: AsRef<std::ffi::OsStr>>(instance: &Instance, args: &[S]) -> io::Result<Command> {
    let bin = claude_bin()?;
    let mut cmd = Command::new("setsid");
    if std::env::var_os("CLAUDECODE").is_some() {
        // Ruche lancée depuis une session Claude Code : ses variables ne concernent pas l'instance.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("CLAUDE") {
                cmd.env_remove(name);
            }
        }
    }
    let base = instance.data_dir.parent().unwrap_or(&instance.data_dir);
    if base == super::home().join(".config") {
        cmd.env_remove("XDG_CONFIG_HOME");
    } else {
        fs::create_dir_all(base)?;
        cmd.env("XDG_CONFIG_HOME", base);
    }
    let tools = browser_wrapper()?;
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(tools.clone()).chain(std::env::split_paths(&path).filter(|p| *p != tools)));
    if let Ok(path) = path {
        cmd.env("PATH", path);
    }
    cmd.arg(bin).arg(format!("--class={}", instance.class)).args(args);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    Ok(cmd)
}

/// Rend `~/.config` au navigateur : sinon Firefox démarre avec un profil vide propre à l'instance.
fn browser_wrapper() -> io::Result<PathBuf> {
    const SCRIPT: &str = "#!/bin/sh\n# Écrit par Ruche.\nunset XDG_CONFIG_HOME\nexec /usr/bin/xdg-open \"$@\"\n";
    let dir = share().join("ruche/bin");
    let file = dir.join("xdg-open");
    if fs::read_to_string(&file).ok().as_deref() != Some(SCRIPT) {
        write_atomic(&file, SCRIPT.as_bytes())?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755))?;
    }
    Ok(dir)
}

/// Ouvre l'instance ou la met au premier plan, avec un lien `claude://` éventuel.
pub fn launch(instance: &Instance, link: Option<&str>) -> io::Result<()> {
    detach(&mut launch_command(instance, link.as_slice())?)
}

/// Demande à l'instance de se fermer et attend qu'elle le soit (9 s au plus).
pub fn close(instance: &Instance) -> io::Result<()> {
    let Some(pid) = main_pid(&instance.data_dir) else { return Ok(()) };
    Command::new("kill").args(["-TERM", &pid.to_string()]).stderr(Stdio::null()).status()?;
    for _ in 0..90 {
        if !Path::new(&format!("/proc/{pid}")).exists() || !is_running(&instance.data_dir) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(io::Error::other(say!("« {} » ne s'est pas fermée", "“{}” did not close", instance.label)))
}

// ------------------------------------------------------------------ raccourcis du système

/// Raccourci fourni par le paquet .deb ou .rpm.
const PACKAGED: &str = "/usr/share/applications/ruche.desktop";

/// Programme installé, sinon celui qui tourne.
fn program(name: &str) -> PathBuf {
    for dir in [super::home().join(".local/bin"), "/usr/bin".into()] {
        if dir.join(name).exists() {
            return dir.join(name);
        }
    }
    std::env::current_exe().map(|p| p.with_file_name(name)).unwrap_or_else(|_| name.into())
}

/// Chemin entre guillemets, tel que l'attendent les fichiers `.desktop` et systemd.
fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"))
}

/// Garde le nom des raccourcis de l'ancien hub : les icônes épinglées au dock restent valables.
fn shortcut(id: Option<&str>) -> (PathBuf, String) {
    let apps = share().join("applications");
    let (old, new) = match id {
        Some(id) => (format!("claude-hub-{id}"), format!("ruche-{id}")),
        None => ("claude-hub".into(), "ruche".into()),
    };
    let name = if apps.join(format!("{old}.desktop")).exists() { old } else { new };
    (apps.join(format!("{name}.desktop")), name)
}

/// Identifiant de la fenêtre de Ruche, celui de son raccourci.
pub fn app_id() -> String {
    shortcut(None).1
}

fn icons() -> PathBuf {
    share().join("icons/hicolor/scalable/apps")
}

/// Crée l'icône et le raccourci de l'instance dans le menu des applications.
pub fn register(instance: &Instance) -> io::Result<()> {
    write_shortcut(instance)?;
    refresh_menus();
    Ok(())
}

fn write_shortcut(i: &Instance) -> io::Result<()> {
    if let Some(base) = i.data_dir.parent() {
        fs::create_dir_all(base)?;
    }
    let (file, name) = shortcut(Some(&i.id));
    write_atomic(&icons().join(format!("{name}.svg")), icon(i).as_bytes())?;
    let (run, id, class) = (quoted(&program("ruche")), &i.id, &i.class);
    let label = i.label.replace('\\', "\\\\");
    let path = program("ruche").display().to_string();
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={label}\nGenericName={generic}\n\
         Comment={comment}\nKeywords=AI;Claude;Chat;Code;{id};\n\
         Exec={run} launch {id} %U\nTryExec={path}\nIcon={name}\nStartupNotify=true\nStartupWMClass={class}\n\
         SingleMainWindow=true\nCategories=Utility;Development;\nActions=NewChat;NewCode;Continue;Backup;Hub;\n\n\
         [Desktop Action NewChat]\nName={chat}\n\
         Exec={run} launch {id} \"claude://claude.ai/new?surface=chat&source=desktop_action\"\n\n\
         [Desktop Action NewCode]\nName={code}\n\
         Exec={run} launch {id} \"claude://code/new?source=desktop_action\"\n\n\
         [Desktop Action Continue]\nName={resume}\n\
         Exec={run} launch {id} \"claude://code/continue?session=last&source=desktop_action\"\n\n\
         [Desktop Action Backup]\nName={save}\nExec={run} backup {id}\n\n\
         [Desktop Action Hub]\nName={open}\nExec={run}\n",
        generic = tr("Assistant IA", "AI assistant"),
        comment = tr("Claude Desktop, instance gérée par Ruche", "Claude Desktop, instance managed by Ruche"),
        chat = tr("Nouvelle conversation", "New chat"),
        code = tr("Nouvelle session Claude Code", "New Claude Code session"),
        resume = tr("Reprendre la dernière session", "Resume last session"),
        save = tr("Sauvegarder cette instance", "Back up this instance"),
        open = tr("Ouvrir Ruche", "Open Ruche"),
    );
    write_atomic(&file, entry.as_bytes())
}

/// Carré arrondi à la couleur de l'instance, avec ses initiales.
fn icon(i: &Instance) -> String {
    let color = i.css_color();
    let text = i.initials.replace('&', "&amp;").replace('<', "&lt;");
    let (size, y) = if i.initials.chars().count() >= 2 { (118, 150) } else { (150, 160) };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256">
  <defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="{color}" stop-opacity="0.85"/><stop offset="1" stop-color="{color}"/>
  </linearGradient></defs>
  <rect x="12" y="12" width="232" height="232" rx="56" fill="url(#g)"/>
  <rect x="12" y="12" width="232" height="232" rx="56" fill="none" stroke="#000" stroke-opacity=".12" stroke-width="4"/>
  <path transform="translate(196 62)" fill="#fff" fill-opacity=".9" d="M0-30 C4-8 8-4 30 0 C8 4 4 8 0 30 C-4 8 -8 4 -30 0 C-8-4 -4-8 0-30Z"/>
  <text x="118" y="{y}" text-anchor="middle" dominant-baseline="middle" font-family="Inter, Cantarell, 'DejaVu Sans', sans-serif"
        font-weight="800" font-size="{size}" fill="#fff" letter-spacing="-4">{text}</text>
</svg>
"##
    )
}

/// Reprend les instances de l'ancien hub, puis écrit tous les raccourcis.
pub fn install() -> io::Result<()> {
    instances::adopt()?;
    for i in instances::load() {
        write_shortcut(&i)?;
    }
    if program("ruche").starts_with("/usr") && Path::new(PACKAGED).exists() {
        refresh_menus();
        return Ok(()); // le raccourci de Ruche vient du paquet
    }
    let (file, _) = shortcut(None);
    let run = quoted(&program("ruche"));
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Ruche\nComment={comment}\n\
         Exec={run}\nIcon=ruche\nStartupNotify=true\nCategories=Utility;\nActions=New;BackupAll;\n\n\
         [Desktop Action New]\nName={new}\nExec={run} --new\n\n\
         [Desktop Action BackupAll]\nName={save}\nExec={run} backup\n",
        comment = tr("Instances et chats Claude au même endroit", "Claude instances and chats in one place"),
        new = tr("Nouvelle instance", "New instance"),
        save = tr("Sauvegarder toutes les instances", "Back up all instances"),
    );
    write_atomic(&file, entry.as_bytes())?;
    refresh_menus();
    Ok(())
}

/// Un paquet ne touche à aucun dossier personnel : Ruche se prépare à sa première ouverture.
pub fn first_run() -> io::Result<()> {
    if config_dir().join("settings.json").exists() || !program("ruche").starts_with("/usr") {
        return Ok(());
    }
    install()?;
    crate::Settings { tray: true, ..Default::default() }.save()?;
    set_tray(true)
}

fn refresh_menus() {
    let _ = quiet("update-desktop-database", &[share().join("applications").as_os_str()]);
    let theme = share().join("icons/hicolor");
    let _ = quiet("gtk-update-icon-cache", &["-f".as_ref(), "-t".as_ref(), theme.as_os_str()]);
}

// ------------------------------------------------------------------ démarrage et sauvegardes automatiques

/// Affiche l'icône dans la barre, maintenant et à chaque ouverture de session. À l'arrêt, l'icône
/// lit elle-même le réglage et se retire.
pub fn set_tray(on: bool) -> io::Result<()> {
    let file = super::home().join(".config/autostart/ruche-tray.desktop");
    if !on {
        return remove(&file);
    }
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Ruche (barre du haut)\nExec={}\nTryExec={}\nIcon=ruche\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
        quoted(&program("ruche-tray")),
        program("ruche-tray").display()
    );
    write_atomic(&file, entry.as_bytes())?;
    detach(&mut Command::new(program("ruche-tray")))
}

/// Programme les sauvegardes avec systemd ; 0 les arrête.
pub fn schedule_backups(hours: u32) -> io::Result<()> {
    let dir = super::home().join(".config/systemd/user");
    let (service, timer) = (dir.join("ruche-backup.service"), dir.join("ruche-backup.timer"));
    if hours == 0 {
        if !timer.exists() && !service.exists() {
            return Ok(()); // rien à arrêter : marche aussi sans systemd
        }
        if timer.exists() {
            systemctl(&["disable", "--now", "ruche-backup.timer"])?;
        }
        remove(&timer)?;
        remove(&service)?;
        return systemctl(&["daemon-reload"]);
    }
    let unit = format!(
        "[Unit]\nDescription=Ruche, sauvegarde des instances Claude\nConditionFileIsExecutable={}\n[Service]\nType=oneshot\nNice=19\n\
         IOSchedulingClass=idle\nExecStart={} backup --auto\n",
        program("ruche").display(),
        quoted(&program("ruche"))
    );
    write_atomic(&service, unit.as_bytes())?;
    let unit = format!(
        "[Unit]\nDescription=Ruche, sauvegarde toutes les {hours} h\n[Timer]\nOnBootSec=10min\nOnUnitActiveSec={hours}h\n\
         [Install]\nWantedBy=timers.target\n"
    );
    write_atomic(&timer, unit.as_bytes())?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "ruche-backup.timer"])?;
    systemctl(&["restart", "ruche-backup.timer"])
}

fn systemctl(args: &[&str]) -> io::Result<()> {
    let out = Command::new("systemctl").arg("--user").args(args).stdin(Stdio::null()).output();
    let out = out.map_err(|_| io::Error::other(tr("Les sauvegardes automatiques ont besoin de systemd, absent de ce Linux", "Automatic backups need systemd, which this Linux does not have")))?;
    if out.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!("systemd : {}", String::from_utf8_lossy(&out.stderr).trim())))
}

fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Attend que tout soit réellement sur le disque.
pub fn sync(dir: &Path) {
    let _ = quiet("sync", &["-f".as_ref(), dir.as_os_str()]);
}

fn quiet(program: &str, args: &[&std::ffi::OsStr]) -> io::Result<()> {
    Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map(drop)
}

// ------------------------------------------------------------------ divers

/// Fenêtre de choix du bureau. `None` si la personne annule.
pub fn choose_folder(from: &Path) -> io::Result<Option<PathBuf>> {
    let start = format!("{}/", from.display());
    let zenity = Command::new("zenity").args(["--file-selection", "--directory", "--filename", &start]).output();
    let out = match zenity {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Command::new("kdialog").args(["--getexistingdirectory", &start]).output()
        }
        other => other,
    }
    .map_err(|_| io::Error::other(tr("Installe zenity pour choisir un dossier", "Install zenity to choose a folder")))?;
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim_end_matches('\n'));
    Ok((out.status.success() && path.is_dir()).then_some(path))
}

/// Langue de la session, comme `fr_FR.UTF-8`.
pub fn language() -> Option<String> {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty())
}

pub fn open_path(path: &Path) -> io::Result<()> {
    detach(Command::new("xdg-open").arg(path))
}

pub fn downloads_override() -> Option<PathBuf> {
    let out = Command::new("xdg-user-dir").arg("DOWNLOAD").output().ok()?;
    let dir = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    dir.is_absolute().then_some(dir)
}

fn detach(cmd: &mut Command) -> io::Result<()> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}
