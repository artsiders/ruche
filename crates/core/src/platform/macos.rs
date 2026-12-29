// Chemins habituels d'une app Electron sur macOS. À VALIDER sur un vrai Mac.
use crate::Instance;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn claude_data_dir() -> PathBuf {
    super::home().join("Library/Application Support/Claude")
}

pub fn is_running(data_dir: &Path) -> bool {
    std::fs::read_link(data_dir.join("SingletonLock"))
        .ok()
        .and_then(|t| t.to_str()?.rsplit('-').next()?.parse::<u32>().ok())
        .is_some_and(|pid| {
            Command::new("ps").args(["-p", &pid.to_string()]).output().is_ok_and(|o| o.status.success())
        })
}

pub fn launch(_instance: &Instance, link: Option<&str>) -> io::Result<()> {
    Command::new("open").args(["-a", "Claude"]).args(link).spawn().map(drop)
}

pub fn open_path(path: &Path) -> io::Result<()> {
    Command::new("open").arg(path).spawn().map(drop)
}

pub fn downloads_override() -> Option<PathBuf> {
    None
}

pub fn has_tray() -> bool {
    false
}

pub fn can_manage() -> bool {
    false
}

pub fn close(_instance: &Instance) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn register(_instance: &Instance) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn schedule_backups(_hours: u32) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn set_tray(_on: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn choose_folder(_from: &Path) -> io::Result<Option<PathBuf>> {
    Err(io::ErrorKind::Unsupported.into())
}

pub fn sync(_dir: &Path) {}

pub fn config_dir() -> PathBuf {
    claude_data_dir().with_file_name("Ruche")
}
