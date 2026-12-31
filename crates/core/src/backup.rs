//! Sauvegardes légères. Les fichiers sont découpés en morceaux de 4 Mo rangés une seule fois,
//! sous le nom de leur empreinte. Une conversation ne grandit que par la fin : seul son dernier
//! morceau est réécrit, et un fichier inchangé n'est même pas relu.
//!
//! `<sauvegardes>/ruche/chunks/ab/<sha256>.gz` et `<sauvegardes>/ruche/snapshots/<instance>/<date>_<type>.jsonl.gz`.
//! `restaurer.py`, posé à côté, relit tout cela sans Ruche.

use crate::say;
use crate::{Instance, Settings, platform};
use chrono::{Datelike, Local, NaiveDateTime};
use flate2::{Compression, read::MultiGzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

const CHUNK: usize = 4 << 20;
const DATE: &str = "%Y-%m-%d_%H%M%S";
/// Sauvegardes automatiques toujours gardées, quel que soit leur âge.
const ALWAYS: usize = 8;

/// Ce qui compte dans les données de l'app : ni caches, ni cookies de connexion.
const APP_ITEMS: [&str; 9] = [
    "claude-code-sessions",
    "claude-code-spare",
    "scheduled-task-grants",
    "claude_desktop_config.json",
    "ccd-session-presets.json",
    "git-worktrees.json",
    "Claude Extensions Settings",
    "cowork-enabled-cli-ops.json",
    "cowork-memory-resets.json",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Auto,
    Manual,
    /// Prise juste avant une restauration.
    Before,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Auto => "auto",
            Kind::Manual => "manuelle",
            Kind::Before => "avant",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// Identifiant de l'instance.
    pub instance: String,
    pub date: NaiveDateTime,
    pub kind: Kind,
    pub file: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Header {
    version: u32,
    instance: String,
    label: String,
    roots: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    root: usize,
    path: String,
    #[serde(default)]
    size: u64,
    /// Nanosecondes depuis 1970.
    #[serde(default)]
    mtime: u64,
    #[serde(default)]
    mode: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    chunks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    /// Octets écrits sur le disque.
    pub written: u64,
    /// Fichiers impossibles à lire, donc absents de la sauvegarde.
    pub unreadable: usize,
}

fn store_dir() -> PathBuf {
    platform::backups_dir().join("ruche")
}

/// Sauvegarde les instances données, l'une après l'autre.
pub fn backup(instances: &[Instance], kind: Kind) -> io::Result<Report> {
    let mut store = Store::open(&store_dir())?;
    let mut report = Report::default();
    for i in instances {
        store.snapshot(i, kind, &mut report)?;
    }
    if kind == Kind::Auto {
        store.prune(Settings::load().keep_days)?;
    }
    Ok(report)
}

/// Toutes les sauvegardes, de la plus récente à la plus ancienne.
pub fn list() -> Vec<Snapshot> {
    snapshots(&store_dir())
}

/// Remet dans l'instance les fichiers absents, sans jamais toucher à ceux qui existent.
/// Une sauvegarde de sécurité est prise avant. Renvoie le nombre de fichiers remis.
pub fn restore(instance: &Instance, snapshot: &Snapshot) -> io::Result<usize> {
    if instance.is_running() {
        return Err(io::Error::other(say!("Ferme d'abord « {} »", "Close “{}” first", instance.label)));
    }
    let mut store = Store::open(&store_dir())?;
    store.snapshot(instance, Kind::Before, &mut Report::default())?;
    store.restore(instance, snapshot)
}

struct Store {
    dir: PathBuf,
    known: HashSet<String>,
    /// Fichiers déjà sauvegardés, par chemin complet.
    seen: HashMap<PathBuf, Entry>,
    buffer: Vec<u8>,
    // Libéré à la fermeture : une seule sauvegarde à la fois.
    _lock: File,
}

impl Store {
    fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir.join("chunks"))?;
        fs::create_dir_all(dir.join("snapshots"))?;
        #[cfg(unix)]
        {
            // Les conversations sont privées.
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        let lock = File::create(dir.join("verrou"))?;
        lock.lock()?;
        fs::write(dir.join("restaurer.py"), include_str!("restaurer.py"))?;
        let mut known = HashSet::new();
        for (hash, file) in chunk_files(dir)? {
            match hash {
                Some(h) => drop(known.insert(h)),
                // Reste d'une sauvegarde interrompue.
                None if file.extension().is_some_and(|e| e == "part") => fs::remove_file(file)?,
                None => {}
            }
        }
        let mut seen = HashMap::new();
        let mut done = HashSet::new();
        for s in snapshots(dir) {
            // Le plus récent de chaque instance suffit.
            if done.insert(s.instance.clone())
                && let Ok((head, entries)) = read_snapshot(&s.file)
            {
                for e in entries {
                    if let Some(root) = head.roots.get(e.root) {
                        seen.insert(root.join(&e.path), e);
                    }
                }
            }
        }
        Ok(Self { dir: dir.into(), known, seen, buffer: vec![], _lock: lock })
    }

    fn snapshot(&mut self, instance: &Instance, kind: Kind, report: &mut Report) -> io::Result<()> {
        let mut roots = vec![instance.data_dir.clone()];
        roots.extend(instance.history_dirs());
        let mut entries = vec![];
        for item in APP_ITEMS {
            self.add(0, &roots[0], Path::new(item), &mut entries, report)?;
        }
        for (n, root) in roots.iter().enumerate().skip(1) {
            for name in names(root, report) {
                self.add(n, root, Path::new(&name), &mut entries, report)?;
            }
        }
        if entries.is_empty() {
            return Ok(());
        }
        entries.sort_by(|a, b| (a.root, &a.path).cmp(&(b.root, &b.path)));
        let last = snapshots(&self.dir).into_iter().find(|s| s.instance == instance.id);
        if let Some(last) = &last
            && read_snapshot(&last.file).is_ok_and(|(h, old)| h.roots == roots && old == entries)
        {
            return Ok(());
        }
        // Les morceaux d'abord : une sauvegarde listée est toujours complète.
        platform::sync(&self.dir);
        let dir = self.dir.join("snapshots").join(&instance.id);
        fs::create_dir_all(&dir)?;
        let mut date = Local::now().naive_local();
        let file = loop {
            let stamp = date.format(DATE).to_string();
            let taken = names(&dir, &mut Report::default()).iter().any(|n| n.to_string_lossy().starts_with(&stamp));
            if !taken {
                break dir.join(format!("{stamp}_{}.jsonl.gz", kind.name()));
            }
            date += chrono::Duration::seconds(1);
        };
        let part = file.with_extension("part");
        let mut out = BufWriter::new(GzEncoder::new(File::create(&part)?, Compression::new(6)));
        let head = Header { version: 1, instance: instance.id.clone(), label: instance.label.clone(), roots: roots.clone() };
        serde_json::to_writer(&mut out, &head)?;
        for e in &entries {
            out.write_all(b"\n")?;
            serde_json::to_writer(&mut out, e)?;
        }
        out.write_all(b"\n")?;
        let f = out.into_inner().map_err(|e| e.into_error())?.finish()?;
        f.sync_all()?;
        report.written += f.metadata()?.len();
        fs::rename(&part, &file)?;
        for e in entries {
            self.seen.insert(roots[e.root].join(&e.path), e);
        }
        Ok(())
    }

    /// Ajoute un fichier, ou tout un dossier. Les liens sont notés, jamais suivis.
    fn add(&mut self, n: usize, root: &Path, rel: &Path, out: &mut Vec<Entry>, report: &mut Report) -> io::Result<()> {
        let name = rel.file_name().unwrap_or_default().to_string_lossy();
        // Les identifiants de connexion ne quittent jamais leur place.
        if name.starts_with(".credentials") || name.ends_with(".tmp") {
            return Ok(());
        }
        let full = root.join(rel);
        let meta = match fs::symlink_metadata(&full) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return skip(report),
        };
        if meta.is_dir() {
            for child in names(&full, report) {
                self.add(n, root, &rel.join(child), out, report)?;
            }
            return Ok(());
        }
        let Some(path) = rel.to_str().map(|p| p.replace('\\', if cfg!(windows) { "/" } else { "\\" })) else {
            return skip(report);
        };
        let mut entry = Entry { root: n, path, size: 0, mtime: 0, mode: 0, chunks: vec![], link: None };
        if meta.is_symlink() {
            let Some(target) = fs::read_link(&full).ok().and_then(|t| t.into_os_string().into_string().ok()) else {
                return skip(report);
            };
            entry.link = Some(target);
            out.push(entry);
            return Ok(());
        }
        if !meta.is_file() {
            return Ok(());
        }
        entry.size = meta.len();
        entry.mtime = meta.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        entry.mode = mode(&meta);
        let same = self.seen.get(&full).filter(|old| {
            old.link.is_none() && old.size == entry.size && old.mtime == entry.mtime && old.chunks.iter().all(|c| self.known.contains(c))
        });
        if let Some(old) = same {
            entry.chunks = old.chunks.clone();
            out.push(entry);
            return Ok(());
        }
        let Ok(file) = File::open(&full) else { return skip(report) };
        // Une conversation peut grandir pendant la lecture : on s'arrête à la taille notée.
        let mut input = file.take(entry.size);
        entry.size = 0;
        loop {
            self.buffer.clear();
            match input.by_ref().take(CHUNK as u64).read_to_end(&mut self.buffer) {
                Ok(0) => break,
                Ok(n) => entry.size += n as u64,
                Err(_) => return skip(report),
            }
            entry.chunks.push(self.put(report)?);
        }
        out.push(entry);
        Ok(())
    }

    /// Range le contenu de `buffer` s'il est nouveau et renvoie son empreinte.
    fn put(&mut self, report: &mut Report) -> io::Result<String> {
        let hash = hex(&Sha256::digest(&self.buffer));
        if !self.known.contains(&hash) {
            let file = chunk_path(&self.dir, &hash);
            fs::create_dir_all(file.parent().expect("dossier du morceau"))?;
            let part = file.with_extension("part");
            let mut gz = GzEncoder::new(File::create(&part)?, Compression::new(4));
            gz.write_all(&self.buffer)?;
            report.written += gz.finish()?.metadata()?.len();
            fs::rename(&part, &file)?;
            self.known.insert(hash.clone());
        }
        Ok(hash)
    }

    fn restore(&self, instance: &Instance, snapshot: &Snapshot) -> io::Result<usize> {
        let (head, entries) = read_snapshot(&snapshot.file)?;
        let mut roots = vec![instance.data_dir.clone()];
        roots.extend(instance.history_dirs());
        // Dossiers actuels de l'instance ; ceux d'origine si elle n'en a plus autant.
        roots.extend(head.roots.iter().skip(roots.len()).cloned());
        let mut count = 0;
        for e in &entries {
            let rel = Path::new(&e.path);
            let safe = rel.components().all(|c| matches!(c, Component::Normal(_)));
            let Some(root) = roots.get(e.root).filter(|_| safe) else {
                return Err(io::Error::other("sauvegarde illisible"));
            };
            let target = root.join(rel);
            if fs::symlink_metadata(&target).is_ok() {
                continue;
            }
            fs::create_dir_all(target.parent().unwrap_or(root))?;
            if let Some(link) = &e.link {
                symlink(link, &target)?;
                count += 1;
                continue;
            }
            let part = target.with_file_name(format!(".ruche-{}.part", std::process::id()));
            let done = self.rebuild(e, &part).and_then(|()| {
                // `hard_link` échoue si le fichier est apparu entre-temps : il n'est pas remplacé.
                match fs::hard_link(&part, &target) {
                    Err(x) if x.kind() == io::ErrorKind::AlreadyExists => Ok(false),
                    r => r.map(|()| true),
                }
            });
            let _ = fs::remove_file(&part);
            count += usize::from(done?);
        }
        Ok(count)
    }

    fn rebuild(&self, e: &Entry, part: &Path) -> io::Result<()> {
        let mut out = File::create(part)?;
        let mut data = vec![];
        for hash in &e.chunks {
            data.clear();
            MultiGzDecoder::new(File::open(chunk_path(&self.dir, hash))?).read_to_end(&mut data)?;
            if hex(&Sha256::digest(&data)) != *hash {
                return Err(io::Error::other(say!("morceau abîmé dans la sauvegarde ({})", "damaged piece in the backup ({})", e.path)));
            }
            out.write_all(&data)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            out.set_permissions(fs::Permissions::from_mode(e.mode))?;
        }
        out.set_modified(UNIX_EPOCH + Duration::from_nanos(e.mtime))
    }

    /// Retire les vieilles sauvegardes automatiques, puis les morceaux dont plus personne n'a besoin.
    fn prune(&mut self, keep_days: u32) -> io::Result<()> {
        let all = snapshots(&self.dir);
        let mut removed = false;
        let ids: HashSet<&str> = all.iter().map(|s| s.instance.as_str()).collect();
        for id in ids {
            let autos: Vec<&Snapshot> = all.iter().filter(|s| s.instance == id && s.kind == Kind::Auto).collect();
            let dates: Vec<NaiveDateTime> = autos.iter().map(|s| s.date).collect();
            for (s, keep) in autos.iter().zip(retained(&dates, Local::now().naive_local(), keep_days)) {
                if !keep {
                    fs::remove_file(&s.file)?;
                    removed = true;
                }
            }
        }
        if !removed {
            return Ok(());
        }
        let mut used = HashSet::new();
        for s in snapshots(&self.dir) {
            // Au moindre doute sur une sauvegarde, aucun morceau n'est supprimé.
            let Ok((_, entries)) = read_snapshot(&s.file) else { return Ok(()) };
            used.extend(entries.into_iter().flat_map(|e| e.chunks));
        }
        for (hash, file) in chunk_files(&self.dir)? {
            if let Some(hash) = hash.filter(|h| !used.contains(h)) {
                fs::remove_file(file)?;
                self.known.remove(&hash);
            }
        }
        Ok(())
    }
}

/// `dates` va de la plus récente à la plus ancienne. Garde les dernières, puis une par jour
/// pendant deux semaines, puis une par semaine.
fn retained(dates: &[NaiveDateTime], now: NaiveDateTime, keep_days: u32) -> Vec<bool> {
    let mut slots = HashSet::new();
    dates
        .iter()
        .enumerate()
        .map(|(n, d)| {
            let age = (now - *d).num_days();
            let week = d.iso_week();
            let slot = if age < 14 { (0, d.year(), d.ordinal()) } else { (1, week.year(), week.week()) };
            let first = slots.insert(slot);
            n < ALWAYS || (first && age < i64::from(keep_days))
        })
        .collect()
}

fn skip(report: &mut Report) -> io::Result<()> {
    report.unreadable += 1;
    Ok(())
}

fn names(dir: &Path, report: &mut Report) -> Vec<std::ffi::OsString> {
    match fs::read_dir(dir) {
        Ok(list) => list.flatten().map(|e| e.file_name()).collect(),
        Err(e) => {
            report.unreadable += usize::from(e.kind() != io::ErrorKind::NotFound);
            vec![]
        }
    }
}

fn snapshots(dir: &Path) -> Vec<Snapshot> {
    let ignored = &mut Report::default();
    let base = dir.join("snapshots");
    let mut all = vec![];
    for id in names(&base, ignored) {
        for name in names(&base.join(&id), ignored) {
            let file = base.join(&id).join(&name);
            let parsed = name.to_str().and_then(|n| n.strip_suffix(".jsonl.gz")).and_then(|n| n.rsplit_once('_'));
            let Some((date, kind)) = parsed else { continue };
            let Ok(date) = NaiveDateTime::parse_from_str(date, DATE) else { continue };
            let Some(kind) = [Kind::Auto, Kind::Manual, Kind::Before].into_iter().find(|k| k.name() == kind) else { continue };
            all.push(Snapshot { instance: id.to_string_lossy().into_owned(), date, kind, file });
        }
    }
    all.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.instance.cmp(&b.instance)));
    all
}

fn read_snapshot(file: &Path) -> io::Result<(Header, Vec<Entry>)> {
    let mut lines = BufReader::new(MultiGzDecoder::new(File::open(file)?)).lines();
    let head = serde_json::from_str(&lines.next().ok_or(io::ErrorKind::UnexpectedEof)??)?;
    let entries = lines.map(|l| Ok(serde_json::from_str(&l?)?)).collect::<io::Result<_>>()?;
    Ok((head, entries))
}

fn chunk_path(dir: &Path, hash: &str) -> PathBuf {
    dir.join("chunks").join(&hash[..2]).join(format!("{hash}.gz"))
}

/// Fichiers du dépôt, avec leur empreinte si leur nom en est bien une.
fn chunk_files(dir: &Path) -> io::Result<Vec<(Option<String>, PathBuf)>> {
    let mut all = vec![];
    for sub in fs::read_dir(dir.join("chunks"))? {
        let sub = sub?.path();
        if !sub.is_dir() {
            continue;
        }
        for f in fs::read_dir(sub)? {
            let f = f?;
            let name = f.file_name();
            let hash = name.to_str().and_then(|n| n.strip_suffix(".gz")).filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()));
            all.push((hash.map(str::to_owned), f.path()));
        }
    }
    Ok(all)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

#[cfg(unix)]
fn mode(meta: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o777
}
#[cfg(not(unix))]
fn mode(_meta: &fs::Metadata) -> u32 {
    0
}

#[cfg(unix)]
fn symlink(target: &str, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}
// Windows réserve les liens aux administrateurs.
#[cfg(not(unix))]
fn symlink(_target: &str, _at: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (tempfile::TempDir, Instance) {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        let i = Instance {
            id: "a".into(),
            label: "A".into(),
            color: (0, 0, 0),
            initials: "A".into(),
            class: "c".into(),
            data_dir: t.join("app/Claude"),
            claude_dirs: vec![t.join("cli")],
        };
        fs::create_dir_all(i.data_dir.join("claude-code-sessions/x")).unwrap();
        fs::create_dir_all(t.join("cli/projects/p")).unwrap();
        fs::write(i.data_dir.join("claude-code-sessions/x/local_1.json"), "{}").unwrap();
        fs::write(i.data_dir.join("Cookies"), "secret").unwrap();
        fs::write(t.join("cli/.credentials.json"), "secret").unwrap();
        fs::write(t.join("cli/vide"), "").unwrap();
        fs::write(t.join("cli/projects/p/gros.jsonl"), big(9)).unwrap();
        #[cfg(unix)]
        symlink("projects/p", &t.join("cli/lien")).unwrap();
        (tmp, i)
    }

    /// Données peu compressibles, toutes différentes.
    fn big(mb: usize) -> Vec<u8> {
        let mut x = 1u32;
        (0..mb << 20).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).collect()
    }

    fn store(t: &Path) -> Store {
        Store::open(&t.join("depot")).unwrap()
    }

    #[test]
    fn restores_exactly_and_never_overwrites() {
        let (tmp, i) = setup();
        let t = tmp.path();
        let mut r = Report::default();
        store(t).snapshot(&i, Kind::Manual, &mut r).unwrap();
        assert_eq!(r.unreadable, 0);
        let snap = snapshots(&t.join("depot")).remove(0);
        let (_, entries) = read_snapshot(&snap.file).unwrap();
        assert!(entries.iter().all(|e| !e.path.contains("credentials") && !e.path.contains("Cookies")));

        fs::remove_dir_all(t.join("cli")).unwrap();
        fs::write(i.data_dir.join("claude-code-sessions/x/local_1.json"), "plus récent").unwrap();
        let n = store(t).restore(&i, &snap).unwrap();
        assert_eq!(n, if cfg!(unix) { 3 } else { 2 });
        assert_eq!(fs::read(t.join("cli/projects/p/gros.jsonl")).unwrap(), big(9));
        assert_eq!(fs::read(t.join("cli/vide")).unwrap(), b"");
        assert_eq!(fs::read(i.data_dir.join("claude-code-sessions/x/local_1.json")).unwrap(), "plus récent".as_bytes());
        // Dates et droits compris : une nouvelle sauvegarde retrouve les mêmes fichiers.
        let mut again = Report::default();
        store(t).snapshot(&i, Kind::Manual, &mut again).unwrap();
        assert!(again.written < 2000, "{again:?}");
    }

    #[test]
    fn writes_only_what_changed() {
        let (tmp, i) = setup();
        let t = tmp.path();
        let run = || {
            let mut r = Report::default();
            store(t).snapshot(&i, Kind::Auto, &mut r).unwrap();
            r.written
        };
        assert!(run() > 8 << 20);
        assert_eq!(run(), 0);
        assert_eq!(snapshots(&t.join("depot")).len(), 1);
        let mut f = File::options().append(true).open(t.join("cli/projects/p/gros.jsonl")).unwrap();
        f.write_all(b"une ligne de plus").unwrap();
        drop(f);
        // Un seul morceau sur trois.
        assert!((1..2 << 20).contains(&run()));
    }

    #[test]
    fn damage_is_detected() {
        let (tmp, i) = setup();
        let t = tmp.path();
        store(t).snapshot(&i, Kind::Manual, &mut Report::default()).unwrap();
        let snap = snapshots(&t.join("depot")).remove(0);
        let (_, entries) = read_snapshot(&snap.file).unwrap();
        let big = entries.iter().find(|e| e.chunks.len() == 3).unwrap();
        let other = GzEncoder::new(vec![], Compression::new(1)).finish().unwrap();
        fs::write(chunk_path(&t.join("depot"), &big.chunks[1]), other).unwrap();
        fs::remove_file(t.join("cli/projects/p/gros.jsonl")).unwrap();
        assert!(store(t).restore(&i, &snap).is_err());
        // Rien de partiel n'est laissé.
        assert_eq!(fs::read_dir(t.join("cli/projects/p")).unwrap().count(), 0);
    }

    #[test]
    fn prune_keeps_every_needed_chunk() {
        let (tmp, i) = setup();
        let t = tmp.path();
        let depot = t.join("depot");
        let file = t.join("cli/projects/p/gros.jsonl");
        store(t).snapshot(&i, Kind::Auto, &mut Report::default()).unwrap();
        // La première vieillit de 100 jours, puis le fichier change du tout au tout.
        let old = snapshots(&depot).remove(0);
        let past = (old.date - chrono::Duration::days(100)).format(DATE);
        fs::rename(&old.file, old.file.with_file_name(format!("{past}_auto.jsonl.gz"))).unwrap();
        for n in 0..ALWAYS {
            fs::write(&file, format!("version {n}")).unwrap();
            store(t).snapshot(&i, Kind::Auto, &mut Report::default()).unwrap();
        }
        let before = chunk_files(&depot).unwrap().len();
        store(t).prune(60).unwrap();
        assert_eq!(snapshots(&depot).len(), ALWAYS);
        assert_eq!(chunk_files(&depot).unwrap().len(), before - 3);
        for s in snapshots(&depot) {
            fs::remove_file(&file).unwrap();
            assert_eq!(store(t).restore(&i, &s).unwrap(), 1);
        }
    }

    #[test]
    fn retention_thins_with_age() {
        let now = NaiveDateTime::parse_from_str("2026-12-29_180000", DATE).unwrap();
        let dates: Vec<_> = (0..8 * 90).map(|n| now - chrono::Duration::hours(3 * n)).collect();
        let kept = retained(&dates, now, 60);
        let count = kept.iter().filter(|k| **k).count();
        assert!((25..=32).contains(&count), "{count}");
        assert!(kept[..8].iter().all(|k| *k));
        let oldest = dates.iter().zip(&kept).filter(|(_, k)| **k).map(|(d, _)| *d).min().unwrap();
        assert!((now - oldest).num_days() >= 50);
    }
}
