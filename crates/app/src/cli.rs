//! Commandes utilisées par les raccourcis du système et la sauvegarde automatique.

use ruche_core::backup::{self, Kind, Report};
use ruche_core::lang::{self, Language, tr};
use ruche_core::{Instance, Settings, instances, platform, say};

const HELP: &str = "Ruche

  ruche                       ouvre la fenêtre
  ruche --new                 ouvre la fenêtre sur « Nouvelle instance »
  ruche launch <id> [lien]    ouvre une instance
  ruche list                  liste les instances
  ruche new <nom>             crée une instance
  ruche close <id>            ferme une instance
  ruche backup [id]           sauvegarde une instance, ou toutes
  ruche backups               liste les sauvegardes
  ruche restore <fichier>     remet les fichiers manquants, sans rien remplacer
  ruche settings tray=on backup=3 lang=fr    icône de la barre, sauvegarde automatique (0 = jamais), langue (fr, en, system)
  ruche install               écrit les raccourcis dans le menu des applications";

const HELP_EN: &str = "Ruche

  ruche                       open the window
  ruche --new                 open the window on “New instance”
  ruche launch <id> [link]    open an instance
  ruche list                  list instances
  ruche new <name>            create an instance
  ruche close <id>            close an instance
  ruche backup [id]           back up one instance, or all of them
  ruche backups               list backups
  ruche restore <file>        bring back missing files, never replaces anything
  ruche settings tray=on backup=3 lang=fr    tray icon, automatic backup (0 = never), language (fr, en, system)
  ruche install               write the shortcuts in the applications menu";

pub fn run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        #[cfg(target_os = "linux")]
        ["launch", id, ref links @ ..] => {
            use std::os::unix::process::CommandExt;
            Err(platform::launch_command(&find(id)?, links)?.exec().into())
        }
        #[cfg(not(target_os = "linux"))]
        ["launch", id, ref links @ ..] => Ok(platform::launch(&find(id)?, links.first().copied())?),
        ["close", id] => Ok(platform::close(&find(id)?)?),
        ["new", label] => platform::create(label, "", (0x2F, 0x85, 0x5A)).map(|i| println!("{}", i.id)).map_err(Into::into),
        ["list"] => {
            for i in instances::load() {
                println!("{}  {}  {}", i.id, if i.is_running() { tr("ouverte", "open") } else { tr("fermée", "closed") }, i.data_dir.display());
            }
            Ok(())
        }
        ["backup", "--auto"] => {
            println!("{}", describe(&backup::backup(&instances::load(), Kind::Auto)?));
            Ok(platform::renew_backups(Settings::load().backup_hours)?)
        }
        ["backup"] => backup::backup(&instances::load(), Kind::Manual).map(|r| println!("{}", describe(&r))).map_err(Into::into),
        ["backup", id] => backup::backup(&[find(id)?], Kind::Manual).map(|r| println!("{}", describe(&r))).map_err(Into::into),
        ["backups"] => {
            for s in backup::list() {
                println!("{}  {:<20}  {}", s.date.format("%Y-%m-%d %H:%M"), s.instance, s.file.display());
            }
            Ok(())
        }
        ["restore", file] => {
            let path = std::fs::canonicalize(file)?;
            let snap = backup::list().into_iter().find(|s| std::fs::canonicalize(&s.file).is_ok_and(|p| p == path));
            let snap = snap.ok_or(tr("ce fichier n'est pas une sauvegarde de Ruche", "this file is not a Ruche backup"))?;
            let files = backup::restore(&find(&snap.instance)?, &snap)?;
            println!("{}", say!("{files} fichier(s) remis", "{files} file(s) restored"));
            Ok(())
        }
        #[cfg(target_os = "linux")]
        ["install"] => Ok(platform::install()?),
        ["settings", ref changes @ ..] => {
            let mut s = Settings::load();
            for change in changes {
                match change.split_once('=') {
                    Some(("tray", v)) => s.tray = v == "on",
                    Some(("backup", v)) => s.backup_hours = v.parse()?,
                    Some(("lang", "fr")) => s.language = Language::French,
                    Some(("lang", "en")) => s.language = Language::English,
                    Some(("lang", "system")) => s.language = Language::System,
                    _ => return Err(say!("réglage inconnu : {change}", "unknown setting: {change}").into()),
                }
            }
            s.save()?;
            lang::set(s.language);
            platform::set_tray(s.tray)?;
            platform::schedule_backups(s.backup_hours)?;
            Ok(())
        }
        ["--version" | "-V"] => { println!("ruche {}", env!("CARGO_PKG_VERSION")); Ok(()) }
        ["help" | "--help" | "-h"] => { println!("{}", tr(HELP, HELP_EN)); Ok(()) }
        _ => Err(format!("{}\n\n{}", tr("commande inconnue", "unknown command"), tr(HELP, HELP_EN)).into()),
    }
}

fn find(id: &str) -> Result<Instance, String> {
    let all = instances::load();
    let ids: Vec<&str> = all.iter().map(|i| i.id.as_str()).collect();
    all.iter().find(|i| i.id == id).cloned().ok_or_else(|| say!("instance inconnue : {id} ({})", "unknown instance: {id} ({})", ids.join(", ")))
}

pub fn describe(r: &Report) -> String {
    let size = match r.written {
        0 => tr("Sauvegarde déjà à jour", "Backup already up to date").into(),
        n if n < 1 << 20 => say!("Sauvegarde terminée, {} Ko ajoutés", "Backup done, {} KB added", (n >> 10).max(1)),
        n => say!("Sauvegarde terminée, {} Mo ajoutés", "Backup done, {} MB added", n >> 20),
    };
    match r.unreadable {
        0 => size,
        1 => say!("{size}, 1 fichier illisible", "{size}, 1 unreadable file"),
        n => say!("{size}, {n} fichiers illisibles", "{size}, {n} unreadable files"),
    }
}
