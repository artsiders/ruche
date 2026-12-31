//! Langue de l'app : français ou anglais. Chaque texte est écrit dans les deux langues, côte à côte.

use crate::platform;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Language {
    /// Celle de l'ordinateur : français, sinon anglais.
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "en")]
    English,
}

static ENGLISH: AtomicBool = AtomicBool::new(false);

pub fn set(language: Language) {
    let english = match language {
        Language::System => !platform::language().is_some_and(|tag| is_french(&tag)),
        Language::French => false,
        Language::English => true,
    };
    ENGLISH.store(english, Ordering::Relaxed);
}

pub fn english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// Un texte fixe.
pub fn tr(french: &'static str, english: &'static str) -> &'static str {
    if self::english() { english } else { french }
}

/// Un texte avec des valeurs, comme `format!`.
#[macro_export]
macro_rules! say {
    ($french:literal, $english:literal $(, $($arg:tt)*)?) => {
        if $crate::lang::english() { format!($english $(, $($arg)*)?) } else { format!($french $(, $($arg)*)?) }
    };
}

/// `fr`, `fr_CM.UTF-8`, `fr-FR`, ou une liste comme `fr:en`.
fn is_french(tag: &str) -> bool {
    tag.split(['_', '-', '.', '@', ':']).next().is_some_and(|l| l.eq_ignore_ascii_case("fr"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnait_le_francais() {
        for tag in ["fr", "fr_CM.UTF-8", "fr-FR", "FR", "fr:en"] {
            assert!(is_french(tag), "{tag}");
        }
        for tag in ["", "C", "en_US.UTF-8", "fro", "frr_DE", "de-DE", "en:fr"] {
            assert!(!is_french(tag), "{tag}");
        }
    }
}
