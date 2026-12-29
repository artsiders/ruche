//! Vérifie la lecture et l'export sur les vrais chats : `check <dossier d'export> [md|zip|tout]`.
use ruche_core::{Chat, Format, Library, export, transcript};
use std::time::Instant;

fn main() {
    let t = Instant::now();
    let lib = Library::load();
    println!("inventaire : {} chats en {:?}", lib.chats.len(), t.elapsed());
    for (i, inst) in lib.instances.iter().enumerate() {
        let mine: Vec<_> = lib.chats.iter().filter(|c| c.instance == i).collect();
        let lost = mine.iter().filter(|c| c.transcripts.is_empty()).count();
        println!("  {} : {} chats, {lost} sans conversation, ouverte {}", inst.id, mine.len(), inst.is_running());
    }
    let t = Instant::now();
    Library::signature(&lib.instances);
    println!("surveillance : {:?}", t.elapsed());
    let mut worst = (0, 0);
    let mut empty = 0;
    for c in &lib.chats {
        let t = Instant::now();
        empty += transcript::preview(&c.transcripts, 60).unwrap().0.is_empty() as u32;
        worst = worst.max((t.elapsed().as_millis(), c.size));
    }
    println!("aperçu le plus lent : {} ms ({} Mo), vides : {empty}", worst.0, worst.1 >> 20);
    let mut args = std::env::args().skip(1);
    let dest = args.next().expect("dossier d'export");
    let big = lib.chats.iter().max_by_key(|c| c.size).unwrap();
    let (chats, format) = match args.next().as_deref() {
        Some("md") => (vec![big], Format::Markdown),
        Some("zip") => (vec![big], Format::Zip),
        _ => (lib.chats.iter().collect::<Vec<&Chat>>(), Format::Markdown),
    };
    let t = Instant::now();
    let out = export(&lib, &chats, format, dest.as_ref()).unwrap();
    println!("export : {} chats, {:?} en {:?} -> {}", chats.len(), format, t.elapsed(), out.display());
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    println!("{}", status.lines().find(|l| l.starts_with("VmHWM")).unwrap_or_default());
}
