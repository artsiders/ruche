//! Seule partie propre à chaque système. Chaque module expose les mêmes fonctions.

use std::path::PathBuf;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod imp;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod imp;
#[cfg(windows)]
#[path = "windows.rs"]
mod imp;

pub use imp::{
    can_manage, choose_folder, claude_data_dir, close, config_dir, has_tray, is_running, launch, open_path, register, schedule_backups,
    set_tray, sync,
};
#[cfg(target_os = "linux")]
pub use imp::{app_id, first_run, install, launch_command};

/// Dossier des sauvegardes, commun à toutes les instances.
pub fn backups_dir() -> PathBuf {
    std::env::var_os("CLAUDE_HUB_BACKUPS").map_or_else(|| home().join("claude-backups"), PathBuf::from)
}

/// Crée une instance et ses raccourcis dans le système.
pub fn create(label: &str, initials: &str, color: (u8, u8, u8)) -> std::io::Result<crate::Instance> {
    let instance = crate::instances::create(label, initials, color)?;
    register(&instance)?;
    Ok(instance)
}

/// Dossier privé de la session, pour les verrous et la communication entre programmes.
pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from)
}

pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

pub fn downloads() -> PathBuf {
    let dir = imp::downloads_override().unwrap_or_else(|| home().join("Downloads"));
    if dir.is_dir() { dir } else { home() }
}
