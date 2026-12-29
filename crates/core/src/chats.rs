//! Inventaire des chats : fiches de l'app, reliées aux conversations de Claude Code.

use crate::{Instance, fold, instances, platform};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Debug)]
pub struct Chat {
    pub id: String,
    pub title: String,
    /// Position dans `Library::instances`.
    pub instance: usize,
    pub folder: Option<PathBuf>,
    /// Millisecondes depuis 1970.
    pub last_activity: i64,
    pub archived: bool,
    /// Du plus ancien au plus récent ; vide si la conversation est introuvable.
    pub transcripts: Vec<PathBuf>,
    pub size: u64,
}

#[derive(Default)]
pub struct Library {
    pub instances: Vec<Instance>,
    pub chats: Vec<Chat>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Card {
    session_id: Option<String>,
    title: Option<String>,
    cwd: Option<PathBuf>,
    origin_cwd: Option<PathBuf>,
    cli_session_id: Option<String>,
    #[serde(default)]
    prior_cli_session_ids: Vec<PriorId>,
    created_at: Option<f64>,
    last_activity_at: Option<f64>,
    #[serde(default)]
    is_archived: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PriorId {
    Plain(String),
    Object { id: String },
    Other(serde::de::IgnoredAny),
}

impl Library {
    pub fn load() -> Self {
        Self::from_instances(instances::load())
    }

    pub fn from_instances(instances: Vec<Instance>) -> Self {
        let index = index_transcripts(&instances);
        let mut chats: Vec<Chat> = instances
            .iter()
            .enumerate()
            .flat_map(|(i, inst)| card_files(&inst.data_dir).into_iter().map(move |f| (i, f)))
            .filter_map(|(i, file)| read_card(i, &file, &index))
            .collect();
        chats.sort_by_key(|c| std::cmp::Reverse(c.last_activity));
        Self { instances, chats }
    }

    /// Chats de l'instance donnée (ou de toutes) dont le titre, le dossier ou l'instance
    /// contiennent chaque mot cherché.
    pub fn search(&self, instance: Option<usize>, query: &str) -> Vec<usize> {
        let query = fold(query);
        let words: Vec<&str> = query.split_whitespace().collect();
        (0..self.chats.len())
            .filter(|&i| {
                let c = &self.chats[i];
                if instance.is_some_and(|w| w != c.instance) {
                    return false;
                }
                let folder = c.folder.as_deref().map(Path::to_string_lossy).unwrap_or_default();
                let text = fold(&format!("{} {folder} {}", c.title, self.instances[c.instance].label));
                words.iter().all(|w| text.contains(w))
            })
            .collect()
    }

    /// Change dès qu'un chat est ajouté, retiré ou modifié. Lit seulement les dates.
    pub fn signature(instances: &[Instance]) -> u64 {
        instances.iter().flat_map(|i| card_files(&i.data_dir)).fold(0, |sig, f| {
            let t = fs::metadata(&f)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos() as u64);
            sig ^ t.rotate_left(f.as_os_str().len() as u32).wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1)
        })
    }
}

fn subdirs(dir: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir())
}

/// `<données>/claude-code-sessions/<compte>/<organisation>/local_*.json`
fn card_files(data_dir: &Path) -> Vec<PathBuf> {
    subdirs(&data_dir.join("claude-code-sessions"))
        .flat_map(|account| subdirs(&account).collect::<Vec<_>>())
        .flat_map(|org| fs::read_dir(org).into_iter().flatten().flatten())
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            name.starts_with("local_") && name.ends_with(".json")
        })
        .collect()
}

/// Identifiant de conversation -> fichier `.jsonl`, pour tous les dossiers `.claude*`.
fn index_transcripts(instances: &[Instance]) -> HashMap<String, PathBuf> {
    let home = platform::home();
    let mut roots: Vec<PathBuf> = instances.iter().flat_map(|i| i.claude_dirs.clone()).collect();
    roots.extend(std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from));
    roots.extend(subdirs(&home).filter(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n == ".claude" || n.starts_with(".claude-"))
    }));
    let mut seen = HashSet::new();
    let mut index = HashMap::new();
    for root in roots.into_iter().filter(|r| seen.insert(r.clone())) {
        for project in subdirs(&root.join("projects")) {
            for file in fs::read_dir(project).into_iter().flatten().flatten().map(|e| e.path()) {
                if file.extension().is_some_and(|e| e == "jsonl")
                    && let Some(id) = file.file_stem().and_then(|s| s.to_str())
                {
                    index.entry(id.to_owned()).or_insert(file);
                }
            }
        }
    }
    index
}

fn read_card(instance: usize, file: &Path, index: &HashMap<String, PathBuf>) -> Option<Chat> {
    let card: Card = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
    let mut seen = HashSet::new();
    let transcripts: Vec<PathBuf> = card
        .prior_cli_session_ids
        .into_iter()
        .filter_map(|p| match p {
            PriorId::Plain(id) | PriorId::Object { id } => Some(id),
            PriorId::Other(_) => None,
        })
        .chain(card.cli_session_id)
        .filter(|id| seen.insert(id.clone()))
        .filter_map(|id| index.get(&id).cloned())
        .collect();
    let size = transcripts.iter().filter_map(|p| fs::metadata(p).ok()).map(|m| m.len()).sum();
    Some(Chat {
        id: card.session_id.or_else(|| Some(file.file_stem()?.to_str()?.to_owned()))?,
        title: card.title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| "Sans titre".into()),
        instance,
        folder: card.origin_cwd.or(card.cwd),
        last_activity: card.last_activity_at.or(card.created_at).unwrap_or(0.0) as i64,
        archived: card.is_archived,
        transcripts,
        size,
    })
}
