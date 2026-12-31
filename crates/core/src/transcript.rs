//! Lecture des conversations (`.jsonl`), ligne par ligne : certaines dépassent 100 Mo.

use crate::lang::tr;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::borrow::Cow;
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Text(String),
    Tool { name: String, detail: String },
    Image,
    /// Claude a résumé ici le début de la conversation.
    Compacted,
}

#[derive(Clone, Debug)]
pub struct Event {
    pub role: Role,
    pub timestamp: String,
    pub items: Vec<Item>,
}

/// Messages consécutifs d'un même auteur, réunis.
#[derive(Clone, Debug)]
pub struct Turn {
    pub role: Role,
    pub timestamp: String,
    pub text: String,
    pub tools: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    #[serde(borrow, rename = "type")]
    kind: Option<Cow<'a, str>>,
    #[serde(borrow)]
    uuid: Option<Cow<'a, str>>,
    #[serde(borrow)]
    timestamp: Option<Cow<'a, str>>,
    #[serde(default)]
    is_meta: bool,
    #[serde(default)]
    is_sidechain: bool,
    #[serde(default)]
    is_compact_summary: bool,
    #[serde(borrow)]
    message: Option<Message<'a>>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(borrow)]
    content: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Block<'a> {
    #[serde(borrow, rename = "type")]
    kind: Option<Cow<'a, str>>,
    #[serde(borrow)]
    text: Option<Cow<'a, str>>,
    #[serde(borrow)]
    name: Option<Cow<'a, str>>,
    #[serde(borrow)]
    input: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct ToolInput<'a> {
    #[serde(borrow)]
    description: Option<Cow<'a, str>>,
    #[serde(borrow)]
    file_path: Option<Cow<'a, str>>,
}

fn parse_line(line: &[u8], seen: &mut HashSet<String>) -> Option<Event> {
    let line: Line = serde_json::from_slice(line).ok()?;
    let role = match line.kind.as_deref()? {
        "user" => Role::User,
        "assistant" => Role::Assistant,
        _ => return None,
    };
    if line.is_meta || line.is_sidechain {
        return None;
    }
    // Une conversation reprise recopie parfois ses anciennes lignes.
    if let Some(id) = line.uuid
        && !seen.insert(id.into_owned())
    {
        return None;
    }
    let raw = line.message?.content?.get();
    let mut items = Vec::new();
    if line.is_compact_summary {
        items.push(Item::Compacted);
    } else if raw.starts_with('"') {
        items.extend(clean_text(role, &serde_json::from_str::<String>(raw).ok()?).map(Item::Text));
    } else {
        for b in serde_json::from_str::<Vec<Block>>(raw).ok()? {
            match b.kind.as_deref() {
                Some("text") => items.extend(clean_text(role, &b.text.unwrap_or_default()).map(Item::Text)),
                Some("image") => items.push(Item::Image),
                Some("tool_use") => {
                    let input = b.input.and_then(|i| serde_json::from_str::<ToolInput>(i.get()).ok());
                    let detail = input.and_then(|i| i.description.or(i.file_path)).unwrap_or_default();
                    items.push(Item::Tool { name: b.name.unwrap_or_default().into(), detail: detail.into() });
                }
                _ => {}
            }
        }
    }
    (!items.is_empty()).then(|| Event {
        role,
        timestamp: line.timestamp.unwrap_or_default().into(),
        items,
    })
}

/// Retire ce que l'app ajoute aux messages et que la personne n'a pas écrit.
fn clean_text(role: Role, text: &str) -> Option<String> {
    if role == Role::Assistant {
        let t = text.trim();
        return (!t.is_empty()).then(|| t.to_owned());
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<system-reminder>") {
        let Some(len) = rest[start..].find("</system-reminder>") else { break };
        out.push_str(&rest[..start]);
        rest = &rest[start + len + "</system-reminder>".len()..];
    }
    out.push_str(rest);
    let t = out.trim();
    const NOISE: [&str; 5] =
        ["<task-notification", "<local-command-", "<bash-stdout", "<bash-stderr", "<side-sessions-event"];
    if t.is_empty() || NOISE.iter().any(|n| t.starts_with(n)) {
        return None;
    }
    if let Some(cmd) = between(t, "<bash-input>", "</bash-input>") {
        return Some(format!("! {cmd}"));
    }
    if t.starts_with("<command-")
        && let Some(name) = between(t, "<command-name>", "</command-name>")
    {
        let args = between(t, "<command-args>", "</command-args>").unwrap_or_default();
        return Some(format!("{name} {args}").trim().to_owned());
    }
    Some(t.to_owned())
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let rest = &s[s.find(open)? + open.len()..];
    Some(rest[..rest.find(close)?].trim())
}

/// Passe chaque message à `f`, dans l'ordre des fichiers donnés.
pub fn for_each(paths: &[PathBuf], mut f: impl FnMut(Event) -> io::Result<()>) -> io::Result<()> {
    let mut seen = HashSet::new();
    let mut line = Vec::new();
    for path in paths {
        let mut reader = BufReader::with_capacity(256 * 1024, File::open(path)?);
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            if let Some(event) = parse_line(&line, &mut seen) {
                f(event)?;
            }
        }
    }
    Ok(())
}

/// Fin de la conversation, sans lire tout le fichier. Le booléen indique qu'il manque le début.
pub fn preview(paths: &[PathBuf], max_turns: usize) -> io::Result<(Vec<Turn>, bool)> {
    // Assez pour s'y retrouver ; au-delà, on ne cherche plus loin que si c'est rapide.
    const ENOUGH_TURNS: usize = 8;
    const MAX_WINDOW: u64 = 16 * 1024 * 1024;
    let Some(path) = paths.last() else { return Ok((vec![], false)) };
    let len = path.metadata()?.len();
    let mut window = 1024 * 1024;
    loop {
        let whole = window >= len;
        let mut turns = tail(path, len.saturating_sub(window))?;
        if whole || turns.len() >= ENOUGH_TURNS.min(max_turns) || window >= MAX_WINDOW {
            let cut = turns.len().saturating_sub(max_turns);
            turns.drain(..cut);
            return Ok((turns, !whole || cut > 0 || paths.len() > 1));
        }
        window *= 4;
    }
}

fn tail(path: &Path, start: u64) -> io::Result<Vec<Turn>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut reader = BufReader::with_capacity(256 * 1024, file);
    let (mut line, mut seen, mut turns) = (Vec::new(), HashSet::new(), Vec::new());
    if start > 0 {
        reader.skip_until(b'\n')?; // première ligne coupée
    }
    while reader.read_until(b'\n', &mut line)? > 0 {
        if let Some(event) = parse_line(&line, &mut seen) {
            push_turn(&mut turns, event);
        }
        line.clear();
    }
    Ok(turns)
}

fn push_turn(turns: &mut Vec<Turn>, event: Event) {
    if turns.last().is_none_or(|t| t.role != event.role) {
        turns.push(Turn { role: event.role, timestamp: event.timestamp, text: String::new(), tools: 0 });
    }
    let turn = turns.last_mut().expect("tour ajouté juste avant");
    for item in event.items {
        let text = match item {
            Item::Tool { .. } => {
                turn.tools += 1;
                continue;
            }
            Item::Text(t) => t,
            Item::Image => "[image jointe]".into(),
            Item::Compacted => tr("[début de la conversation résumé par Claude]", "[start of the conversation summarized by Claude]").into(),
        };
        if !turn.text.is_empty() {
            turn.text.push_str("\n\n");
        }
        turn.text.push_str(&text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write(lines: &[&str]) -> tempfile::NamedTempFile {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        writeln!(f, "{}", lines.join("\n")).unwrap();
        f
    }

    #[test]
    fn keeps_what_people_said_and_drops_app_noise() {
        let f = write(&[
            r#"{"type":"user","uuid":"1","timestamp":"T1","message":{"content":"<system-reminder>x</system-reminder>\nbonjour"}}"#,
            r#"{"type":"user","uuid":"1","message":{"content":"bonjour"}}"#,
            r#"{"type":"user","uuid":"2","isMeta":true,"message":{"content":"caché"}}"#,
            r#"{"type":"assistant","uuid":"3","message":{"content":[{"type":"thinking","thinking":"z"},{"type":"text","text":"salut <system-reminder>cité</system-reminder>"}]}}"#,
            r#"{"type":"assistant","uuid":"4","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"ls","description":"Liste"}}]}}"#,
            r#"{"type":"user","uuid":"5","message":{"content":[{"type":"tool_result","content":"énorme"}]}}"#,
            r#"{"type":"user","uuid":"6","message":{"content":"<task-notification>fini</task-notification>"}}"#,
            "pas du json",
            r#"{"type":"user","uuid":"7","message":{"content":"<bash-input>ls -l</bash-input>"}}"#,
        ]);
        let (turns, cut) = preview(&[f.path().into()], 50).unwrap();
        assert!(!cut);
        let got: Vec<_> = turns.iter().map(|t| (t.role, t.text.as_str(), t.tools)).collect();
        assert_eq!(
            got,
            [
                (Role::User, "bonjour", 0),
                (Role::Assistant, "salut <system-reminder>cité</system-reminder>", 1),
                (Role::User, "! ls -l", 0),
            ]
        );
    }

    #[test]
    fn preview_of_a_large_file_reads_only_its_end() {
        let pad = "x".repeat(2000);
        let lines: Vec<String> = (0..4000)
            .map(|i| {
                let kind = if i % 2 == 0 { "user" } else { "assistant" };
                format!(r#"{{"type":"{kind}","uuid":"{i}","message":{{"content":"n{i} {pad}"}}}}"#)
            })
            .collect();
        let f = write(&lines.iter().map(String::as_str).collect::<Vec<_>>());
        let (turns, cut) = preview(&[f.path().into()], 10).unwrap();
        assert!(cut);
        assert_eq!(turns.len(), 10);
        assert!(turns[9].text.starts_with("n3999 "));
    }
}
