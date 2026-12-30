//! Commandes utilisées par les raccourcis du système et la sauvegarde automatique.

use ruche_core::backup::{self, Kind, Report};
use ruche_core::{Instance, Settings, instances, platform};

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
  ruche settings tray=on backup=3    icône de la barre et sauvegarde automatique (0 = jamais)
  ruche install               écrit les raccourcis dans le menu des applications";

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
                println!("{}  {}  {}", i.id, if i.is_running() { "ouverte" } else { "fermée" }, i.data_dir.display());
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
            let snap = snap.ok_or("ce fichier n'est pas une sauvegarde de Ruche")?;
            println!("{} fichier(s) remis", backup::restore(&find(&snap.instance)?, &snap)?);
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
                    _ => return Err(format!("réglage inconnu : {change}").into()),
                }
            }
            s.save()?;
            platform::set_tray(s.tray)?;
            platform::schedule_backups(s.backup_hours)?;
            Ok(())
        }
        ["--version" | "-V"] => { println!("ruche {}", env!("CARGO_PKG_VERSION")); Ok(()) }
        ["help" | "--help" | "-h"] => { println!("{HELP}"); Ok(()) }
        _ => Err(format!("commande inconnue\n\n{HELP}").into()),
    }
}

fn find(id: &str) -> Result<Instance, String> {
    let all = instances::load();
    let ids: Vec<&str> = all.iter().map(|i| i.id.as_str()).collect();
    all.iter().find(|i| i.id == id).cloned().ok_or_else(|| format!("instance inconnue : {id} ({})", ids.join(", ")))
}

pub fn describe(r: &Report) -> String {
    let size = match r.written {
        0 => "Sauvegarde déjà à jour".into(),
        n if n < 1 << 20 => format!("Sauvegarde terminée, {} Ko ajoutés", (n >> 10).max(1)),
        n => format!("Sauvegarde terminée, {} Mo ajoutés", n >> 20),
    };
    match r.unreadable {
        0 => size,
        1 => format!("{size}, 1 fichier illisible"),
        n => format!("{size}, {n} fichiers illisibles"),
    }
}
