//! Cherche une nouvelle version. Lit un petit fichier public ; n'envoie rien sur la personne ni ses chats.
//! Une Ruche installée depuis le Microsoft Store ne s'en sert pas : Windows la met à jour.

use std::process::{Command, Stdio};

const URL: &str = "https://ruche.altplus.dev/version.json";

/// Page où télécharger la nouvelle version, sur le système de la personne.
pub const PAGE: &str = if cfg!(windows) {
    "https://ruche.altplus.dev/telecharger#windows"
} else if cfg!(target_os = "macos") {
    "https://ruche.altplus.dev/telecharger#macos"
} else {
    "https://ruche.altplus.dev/telecharger"
};

/// Version plus récente que `current`, s'il y en a une. Sans réseau, aucune.
pub fn check(current: &str) -> Option<String> {
    let url = std::env::var("RUCHE_VERSION_URL").unwrap_or_else(|_| URL.into());
    let text = fetch("curl", &["-fsSL", "--max-time", "10", &url]).or_else(|| fetch("wget", &["-qO-", "--timeout=10", "--tries=1", &url]))?;
    newer(&text, std::env::consts::OS, current)
}

/// L'outil du système évite d'embarquer toute une pile réseau pour quelques octets.
fn fetch(tool: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(tool);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // sans fenêtre noire
    let out = cmd.args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8(out.stdout).ok())?
}

fn newer(json: &str, system: &str, current: &str) -> Option<String> {
    let list: std::collections::HashMap<String, String> = serde_json::from_str(json).ok()?;
    let last = list.get(system)?;
    (parts(last)? > parts(current)?).then(|| last.clone())
}

/// « 1.2.3 » seulement : rien d'autre venu du réseau n'est affiché.
fn parts(version: &str) -> Option<[u32; 3]> {
    let v: Vec<u32> = version.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    v.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn only_newer_versions_of_this_system() {
        let json = r#"{"linux": "0.10.0", "windows": "0.2.0"}"#;
        assert_eq!(newer(json, "linux", "0.9.9").as_deref(), Some("0.10.0"));
        assert_eq!(newer(json, "linux", "0.10.0"), None);
        assert_eq!(newer(json, "windows", "0.3.0"), None);
        assert_eq!(newer(json, "macos", "0.1.0"), None);
        assert_eq!(newer(r#"{"linux": "<b>9</b>.0.0"}"#, "linux", "0.1.0"), None);
        assert_eq!(newer("<html>", "linux", "0.1.0"), None);
    }
}
