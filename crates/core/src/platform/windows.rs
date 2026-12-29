// Chemins habituels d'une app Electron sur Windows. À VALIDER sur un vrai PC.
use crate::Instance;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn claude_data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| super::home().join("AppData/Roaming"))
        .join("Claude")
}

/// Chromium garde `lockfile` ouvert en exclusivité tant que l'app tourne.
pub fn is_running(data_dir: &Path) -> bool {
    let lock = data_dir.join("lockfile");
    lock.exists() && std::fs::File::open(lock).is_err()
}

pub fn launch(_instance: &Instance, link: Option<&str>) -> io::Result<()> {
    Command::new("explorer").arg(link.unwrap_or("claude://")).spawn().map(drop)
}

pub fn open_path(path: &Path) -> io::Result<()> {
    Command::new("explorer").arg(path).spawn().map(drop)
}

pub fn downloads_override() -> Option<PathBuf> {
    None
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
