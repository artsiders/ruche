//! Liste des instances de Claude Desktop.

use crate::lang::tr;
use crate::settings::write_atomic;
use crate::{fold, platform};
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub id: String,
    pub label: String,
    pub color: (u8, u8, u8),
    pub initials: String,
    /// Relie la fenêtre à son lanceur, donc à son icône dans le dock.
    pub class: String,
    pub data_dir: PathBuf,
    pub claude_dirs: Vec<PathBuf>,
}

impl Instance {
    pub fn is_running(&self) -> bool {
        platform::is_running(&self.data_dir)
    }

    pub fn css_color(&self) -> String {
        let (r, g, b) = self.color;
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    /// Dossiers où se trouvent les conversations ; `~/.claude` si rien n'est précisé.
    pub fn history_dirs(&self) -> Vec<PathBuf> {
        if self.claude_dirs.is_empty() { vec![platform::home().join(".claude")] } else { self.claude_dirs.clone() }
    }
}

const HEADER: &str = "# Instances de Claude Desktop, une par ligne :\n\
    # id | nom | dossier de configuration (vide = ~/.config) | dossiers Claude Code (séparés par :) | classe de fenêtre | couleur | initiales\n\n";

/// Fichier des instances. `CLAUDE_HUB_CONF` permet d'en utiliser un autre.
fn conf_path() -> PathBuf {
    std::env::var_os("CLAUDE_HUB_CONF")
        .map_or_else(|| platform::config_dir().join("profiles.conf"), PathBuf::from)
}

/// Texte du fichier d'instances, ou celui de l'ancien Claude Hub. `None` si aucun n'existe.
fn conf_text() -> io::Result<Option<String>> {
    for path in [conf_path(), platform::home().join("apps/claude-launcher/profiles.conf")] {
        match std::fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            found => return found.map(Some),
        }
    }
    Ok(None)
}

/// Instances connues, sinon l'instance par défaut.
pub fn load() -> Vec<Instance> {
    let home = platform::home();
    let found = conf_text().ok().flatten().map(|t| parse_conf(&t, &home)).unwrap_or_default();
    if found.is_empty() { vec![default_instance()] } else { found }
}

fn default_instance() -> Instance {
    Instance {
        id: "claude".into(),
        label: "Claude".into(),
        color: (0xC0, 0x56, 0x21),
        initials: "C".into(),
        class: "com.anthropic.Claude".into(),
        data_dir: platform::claude_data_dir(),
        claude_dirs: vec![],
    }
}

/// Copie les instances de l'ancien hub dans le fichier de Ruche, s'il n'existe pas encore.
pub fn adopt() -> io::Result<()> {
    if conf_path().exists() {
        return Ok(());
    }
    let text = conf_text()?.unwrap_or_else(|| format!("{HEADER}{}\n", line(&default_instance(), "")));
    write_atomic(&conf_path(), text.as_bytes())
}

/// Ajoute une instance : ses données sont dans un dossier neuf, rien d'existant n'est repris.
pub fn create(label: &str, initials: &str, (r, g, b): (u8, u8, u8)) -> io::Result<Instance> {
    let clean = |s: &str| s.replace(['|', '\n', '\r'], " ").trim().to_owned();
    let label = clean(label);
    if label.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, tr("Donne un nom à l'instance", "Give the instance a name")));
    }
    adopt()?;
    let home = platform::home();
    let known = load();
    let slug = slug(&label);
    let folder = |id: &str| home.join(format!(".config-claude-{id}"));
    let id = (1..)
        .map(|n| if n == 1 { slug.clone() } else { format!("{slug}{n}") })
        .find(|id| !folder(id).exists() && known.iter().all(|i| i.id != *id))
        .expect("suite infinie");
    let mut initials = clean(initials);
    if initials.is_empty() {
        initials = id[..1].to_uppercase();
    }
    let class: String = id.split('-').collect();
    let instance = Instance {
        class: format!("com.anthropic.Claude.{}{}", class[..1].to_uppercase(), &class[1..]),
        data_dir: folder(&id).join("Claude"),
        claude_dirs: vec![],
        color: (r, g, b),
        label,
        initials,
        id,
    };
    let mut text = std::fs::read_to_string(conf_path())?;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&line(&instance, &format!("$HOME/.config-claude-{}", instance.id)));
    text.push('\n');
    write_atomic(&conf_path(), text.as_bytes())?;
    Ok(instance)
}

fn line(i: &Instance, folder: &str) -> String {
    format!("{}|{}|{folder}||{}|{}|{}", i.id, i.label, i.class, i.css_color(), i.initials)
}

/// Minuscules, chiffres et tirets ; jamais vide.
fn slug(label: &str) -> String {
    let words = fold(label);
    let words: Vec<&str> = words.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let short: String = words.join("-").chars().take(20).collect();
    match short.trim_matches('-') {
        "" => "instance".into(),
        s => s.into(),
    }
}

/// Format : id | libellé | XDG_CONFIG_HOME | dossiers Claude Code (:) | classe | couleur | texte
fn parse_conf(text: &str, home: &Path) -> Vec<Instance> {
    let home_str = home.to_string_lossy();
    // `C:\\…` contient déjà deux-points.
    let separator = if cfg!(windows) { ';' } else { ':' };
    let expand = |s: &str| {
        let path = s.replace("$HOME", &home_str);
        PathBuf::from(if cfg!(windows) { path.replace('/', "\\") } else { path })
    };
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|line| {
            let f: Vec<&str> = line.split('|').map(str::trim).collect();
            let [id, label, xdg, cli, class, color, initials] = f[..] else { return None };
            let data_dir = match xdg {
                "" if cfg!(target_os = "linux") => home.join(".config/Claude"),
                "" => platform::claude_data_dir(),
                base => expand(base).join("Claude"),
            };
            Some(Instance {
                id: id.into(),
                label: label.into(),
                color: parse_color(color).unwrap_or((0x4A, 0x55, 0x68)),
                initials: initials.into(),
                class: class.into(),
                data_dir,
                claude_dirs: cli.split(separator).filter(|s| !s.is_empty()).map(expand).collect(),
            })
        })
        .collect()
}

fn parse_color(s: &str) -> Option<(u8, u8, u8)> {
    let n = u32::from_str_radix(s.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    Some(((n >> 16) as u8, (n >> 8) as u8, n as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn reads_windows_folders() {
        let v = parse_conf("a|A|$HOME/.config-claude-a|C:\\x;$HOME/.b|c|#2F855A|A\nd|D||||#2F855A|D\n", Path::new("C:\\Users\\Lea"));
        assert_eq!(v[0].data_dir.as_os_str(), "C:\\Users\\Lea\\.config-claude-a\\Claude");
        assert_eq!(v[0].claude_dirs, [Path::new("C:\\x"), Path::new("C:\\Users\\Lea\\.b")]);
        assert_eq!(v[1].data_dir, platform::claude_data_dir());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn reads_hub_profiles() {
        let conf = "# commentaire\n\nperso|Claude Perso|$HOME/.config-p|$HOME/.a:$HOME/.b|cls|#2F855A|P\n\
                    def|Défaut||||oops|D\ncassé|ligne\n";
        let v = parse_conf(conf, Path::new("/h"));
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].data_dir, Path::new("/h/.config-p/Claude"));
        assert_eq!(v[0].claude_dirs, [Path::new("/h/.a"), Path::new("/h/.b")]);
        assert_eq!(v[0].color, (0x2F, 0x85, 0x5A));
        assert_eq!(v[1].data_dir, Path::new("/h/.config/Claude"));
        // Ce qui est écrit se relit à l'identique.
        assert_eq!(parse_conf(&line(&v[0], "$HOME/.config-p"), Path::new("/h"))[0].class, "cls");
    }

    #[test]
    fn slugs_are_safe_folder_names() {
        assert_eq!(slug("Été · Client X / 2"), "ete-client-x-2");
        assert_eq!(slug("../.."), "instance");
        assert_eq!(slug("日本"), "instance");
    }
}
