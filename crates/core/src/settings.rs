//! Réglages de Ruche, dans un petit fichier JSON.

use crate::lang::Language;
use crate::platform;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub language: Language,
    /// Heures entre deux sauvegardes automatiques ; 0 = jamais.
    pub backup_hours: u32,
    /// Âge maximal des sauvegardes automatiques.
    pub keep_days: u32,
    /// Dossier d'export ; absent = Téléchargements.
    pub export_dir: Option<PathBuf>,
    pub tray: bool,
    /// Prévenir quand une nouvelle version existe.
    pub updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { theme: Theme::System, language: Language::System, backup_hours: 0, keep_days: 60, export_dir: None, tray: false, updates: true }
    }
}

impl Settings {
    pub fn load() -> Self {
        fs::read(path()).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        write_atomic(&path(), &serde_json::to_vec_pretty(self)?)
    }

    pub fn export_dir(&self) -> PathBuf {
        self.export_dir.clone().filter(|d| d.is_dir()).unwrap_or_else(platform::downloads)
    }
}

fn path() -> PathBuf {
    platform::config_dir().join("settings.json")
}

/// Remplace un fichier d'un coup : jamais de version à moitié écrite.
pub fn write_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    fs::write(&part, data)?;
    fs::rename(&part, path)
}
