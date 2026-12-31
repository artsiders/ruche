//! Export en Markdown ou en archive zip. N'écrase jamais un fichier existant.

use crate::lang::tr;
use crate::transcript::{self, Item, Role};
use crate::{Chat, Library, fold};
use chrono::{DateTime, Local, TimeZone};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Lisible : messages, et une ligne par action d'outil.
    Markdown,
    /// Version lisible, plus les fichiers bruts complets.
    Zip,
}

/// Exporte dans `dest` et renvoie le fichier créé (un dossier pour plusieurs Markdown).
pub fn export(lib: &Library, chats: &[&Chat], format: Format, dest: &Path) -> io::Result<PathBuf> {
    let base = match chats {
        [] => return Err(io::Error::other(tr("aucun chat sélectionné", "no chat selected"))),
        [one] => slug(&one.title),
        _ => format!("chats-{}", Local::now().format("%Y-%m-%d-%Hh%M")),
    };
    let ext = match (format, chats.len()) {
        (Format::Zip, _) => ".zip",
        (Format::Markdown, 1) => ".md",
        (Format::Markdown, _) => "",
    };
    let out = free_path(dest, &base, ext);
    // On écrit à côté, puis on renomme : un export interrompu ne passe pas pour complet.
    let part = free_path(dest, &format!(".{base}"), ".part");
    let result = match (format, chats) {
        (Format::Markdown, [one]) => create(&part).and_then(|f| {
            let mut w = BufWriter::new(f);
            markdown(lib, one, &mut w)?;
            w.flush()
        }),
        (Format::Markdown, _) => write_folder(lib, chats, &part),
        (Format::Zip, _) => create(&part).and_then(|f| write_zip(lib, chats, f)),
    };
    if let Err(e) = result.and_then(|()| fs::rename(&part, &out)) {
        let _ = if part.is_dir() { fs::remove_dir_all(&part) } else { fs::remove_file(&part) };
        return Err(e);
    }
    Ok(out)
}

fn create(path: &Path) -> io::Result<File> {
    File::options().write(true).create_new(true).open(path)
}

fn free_path(dir: &Path, base: &str, ext: &str) -> PathBuf {
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{base}{ext}") } else { format!("{base}-{n}{ext}") }))
        .find(|p| !p.exists())
        .expect("suite infinie")
}

fn write_folder(lib: &Library, chats: &[&Chat], dir: &Path) -> io::Result<()> {
    fs::create_dir(dir)?;
    for (chat, name) in chats.iter().zip(unique_names(chats)) {
        let mut w = BufWriter::new(create(&dir.join(format!("{name}.md")))?);
        markdown(lib, chat, &mut w)?;
        w.flush()?;
    }
    Ok(())
}

fn write_zip(lib: &Library, chats: &[&Chat], file: File) -> io::Result<()> {
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let opts = SimpleFileOptions::default().large_file(true).compression_level(Some(3));
    for (chat, name) in chats.iter().zip(unique_names(chats)) {
        zip.start_file(format!("{name}/conversation.md"), opts)?;
        markdown(lib, chat, &mut zip)?;
        // La fiche de l'app n'est pas copiée : elle peut contenir la config des connecteurs.
        for path in &chat.transcripts {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            add_file(&mut zip, path, &format!("{name}/brut/{stem}.jsonl"), opts)?;
            add_dir(&mut zip, &path.with_extension(""), &format!("{name}/brut/{stem}"), opts)?;
        }
    }
    zip.finish()?.flush()
}

type Zip = ZipWriter<BufWriter<File>>;

fn add_file(zip: &mut Zip, path: &Path, name: &str, opts: SimpleFileOptions) -> io::Result<()> {
    let mut src = File::open(path)?;
    zip.start_file(name, opts)?;
    io::copy(&mut src, zip).map(drop)
}

/// Sous-agents et résultats d'outils. Les liens symboliques ne sont pas suivis.
fn add_dir(zip: &mut Zip, dir: &Path, name: &str, opts: SimpleFileOptions) -> io::Result<()> {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let child = format!("{name}/{}", entry.file_name().to_string_lossy());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            add_dir(zip, &entry.path(), &child, opts)?;
        } else if kind.is_file() {
            add_file(zip, &entry.path(), &child, opts)?;
        }
    }
    Ok(())
}

fn markdown(lib: &Library, chat: &Chat, w: &mut impl Write) -> io::Result<()> {
    writeln!(w, "# {}\n", chat.title)?;
    writeln!(w, "{} {}", tr("- Instance :", "- Instance:"), lib.instances[chat.instance].label)?;
    if let Some(d) = &chat.folder {
        writeln!(w, "{} `{}`", tr("- Dossier :", "- Folder:"), d.display())?;
    }
    if let Some(t) = Local.timestamp_millis_opt(chat.last_activity).single() {
        writeln!(w, "{} {}", tr("- Dernière activité :", "- Last activity:"), t.format(date_time()))?;
    }
    if chat.transcripts.is_empty() {
        writeln!(w, "\n_{}_", tr("La conversation est introuvable sur cet ordinateur.", "The conversation was not found on this computer."))?;
    }
    let mut last = None;
    transcript::for_each(&chat.transcripts, |event| {
        if last != Some(event.role) {
            last = Some(event.role);
            let who = if event.role == Role::User { tr("Toi", "You") } else { "Claude" };
            writeln!(w, "\n---\n\n## {who} · {}", local_time(&event.timestamp))?;
        }
        for item in &event.items {
            match item {
                Item::Text(t) => writeln!(w, "\n{t}")?,
                Item::Image => writeln!(w, "\n*[{}]*", tr("image jointe", "attached image"))?,
                Item::Compacted => writeln!(w, "\n*[{}]*", tr("Claude a résumé le début de la conversation ici", "Claude summarized the start of the conversation here"))?,
                Item::Tool { name, detail } => {
                    let detail = detail.lines().next().unwrap_or_default();
                    writeln!(w, "\n> `{name}` {detail}")?
                }
            }
        }
        Ok(())
    })
}

fn date_time() -> &'static str {
    tr("%d/%m/%Y %H:%M", "%b %-d, %Y %H:%M")
}

pub fn local_time(iso: &str) -> String {
    DateTime::parse_from_rfc3339(iso)
        .map(|t| t.with_timezone(&Local).format(date_time()).to_string())
        .unwrap_or_default()
}

fn unique_names(chats: &[&Chat]) -> Vec<String> {
    let mut used = HashSet::new();
    chats
        .iter()
        .map(|c| {
            let base = slug(&c.title);
            (1..)
                .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
                .find(|n| used.insert(n.clone()))
                .expect("suite infinie")
        })
        .collect()
}

/// Nom de fichier valable sur les trois systèmes.
fn slug(title: &str) -> String {
    let words: Vec<String> =
        fold(title).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    let short: String = words.join("-").chars().take(60).collect();
    if short.is_empty() { "chat".into() } else { format!("chat-{}", short.trim_end_matches('-')) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Instance;

    fn sample(dir: &Path) -> Library {
        let t = dir.join("abc.jsonl");
        fs::write(&t, r#"{"type":"user","uuid":"1","timestamp":"2026-01-02T03:04:05Z","message":{"content":"Bonjour"}}"#)
            .unwrap();
        fs::create_dir_all(dir.join("abc/subagents")).unwrap();
        fs::write(dir.join("abc/subagents/a.jsonl"), "{}").unwrap();
        let chat = |id: &str| Chat {
            id: id.into(),
            title: "Été / ça: marche ?".into(),
            instance: 0,
            folder: None,
            last_activity: 0,
            archived: false,
            transcripts: vec![t.clone()],
            size: 1,
        };
        let inst = Instance {
            id: "x".into(),
            class: String::new(),
            label: "X".into(),
            color: (0, 0, 0),
            initials: "X".into(),
            data_dir: dir.into(),
            claude_dirs: vec![],
        };
        Library { instances: vec![inst], chats: vec![chat("1"), chat("2")] }
    }

    #[test]
    fn exports_never_overwrite_and_leave_no_partial_file() {
        let (src, dest) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let lib = sample(src.path());
        let one = [&lib.chats[0]];
        let a = export(&lib, &one, Format::Markdown, dest.path()).unwrap();
        let b = export(&lib, &one, Format::Markdown, dest.path()).unwrap();
        assert_eq!(a.file_name().unwrap(), "chat-ete-ca-marche.md");
        assert_eq!(b.file_name().unwrap(), "chat-ete-ca-marche-2.md");
        assert!(fs::read_to_string(&a).unwrap().contains("Bonjour"));
        let all: Vec<&Chat> = lib.chats.iter().collect();
        let dir = export(&lib, &all, Format::Markdown, dest.path()).unwrap();
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
        let zip = export(&lib, &all, Format::Zip, dest.path()).unwrap();
        let mut z = zip::ZipArchive::new(File::open(zip).unwrap()).unwrap();
        assert_eq!(z.len(), 6);
        assert!(z.by_name("chat-ete-ca-marche-2/brut/abc/subagents/a.jsonl").is_ok());

        let broken = Chat { transcripts: vec![src.path().join("absent")], ..lib.chats[0].clone() };
        assert!(export(&lib, &[&broken], Format::Zip, dest.path()).is_err());
        let hidden = fs::read_dir(dest.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with('.'));
        assert_eq!(hidden.count(), 0);
    }
}
