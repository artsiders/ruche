//! Cœur de l'app, sans interface : instances, chats, lecture et export.
//! Tout ce qui dépend du système est dans `platform`.
//! Les données de Claude sont seulement lues ; une restauration y ajoute ce qui manque, sans rien remplacer.

pub mod backup;
pub mod chats;
pub mod export;
pub mod instances;
pub mod lang;
pub mod platform;
pub mod settings;
pub mod transcript;
pub mod update;

pub use chats::{Chat, Library};
pub use export::{Format, export};
pub use instances::Instance;
pub use settings::Settings;
pub use transcript::{Role, Turn};

/// Minuscules sans accents, pour chercher et nommer les fichiers.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'í' => out.push('i'),
            'ô' | 'ö' | 'ó' | 'õ' => out.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            'œ' => out.push_str("oe"),
            _ => out.push(c),
        }
    }
    out
}
