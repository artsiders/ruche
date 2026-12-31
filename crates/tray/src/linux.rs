use ksni::blocking::TrayMethods;
use ksni::menu::{MenuItem, StandardItem};
use ruche_core::lang::{self, tr};
use ruche_core::{Instance, Settings, instances, platform, say};
use std::fs::File;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

struct Hub {
    instances: Vec<(Instance, bool)>,
}

impl Hub {
    fn open_count(&self) -> usize {
        self.instances.iter().filter(|(_, open)| *open).count()
    }
}

/// Relit le fichier de profils et les verrous : quelques petites lectures, aucun programme lancé.
fn scan() -> Vec<(Instance, bool)> {
    instances::load().into_iter().map(|i| { let open = i.is_running(); (i, open) }).collect()
}

/// Le jeton prouve au bureau que la demande vient d'un clic : la fenêtre passe au premier plan.
fn window(args: &[&str], token: Option<String>) {
    let beside = std::env::current_exe().ok().map(|p| p.with_file_name("ruche")).filter(|p| p.exists());
    let spawned = Command::new(beside.unwrap_or_else(|| PathBuf::from("ruche")))
        .args(args)
        .envs(token.map(|t| ("XDG_ACTIVATION_TOKEN", t)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    if let Ok(mut child) = spawned {
        std::thread::spawn(move || child.wait());
    }
}

fn item(label: &str, run: impl Fn(Option<String>) + Send + 'static) -> MenuItem<Hub> {
    // `_` marque un raccourci clavier dans ces menus.
    StandardItem { label: label.replace('_', "__"), activate: Box::new(move |_, token| run(token)), ..Default::default() }.into()
}

impl ksni::Tray for Hub {
    fn id(&self) -> String {
        "ruche".into()
    }
    fn title(&self) -> String {
        "Ruche".into()
    }
    fn icon_name(&self) -> String {
        "ruche".into()
    }
    fn icon_theme_path(&self) -> String {
        platform::home().join(".local/share/icons").to_string_lossy().into_owned()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: "Ruche".into(),
            description: say!("{} instance(s) ouverte(s)", "{} instance(s) open", self.open_count()),
            ..Default::default()
        }
    }
    fn activate(&mut self, _x: i32, _y: i32, token: Option<String>) {
        window(&[], token);
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut menu = vec![
            StandardItem {
                label: say!("{} instance(s), {} ouverte(s)", "{} instance(s), {} open", self.instances.len(), self.open_count()),
                enabled: false,
                ..Default::default()
            }
            .into(),
        ];
        for (inst, open) in &self.instances {
            let label = format!("{}{}", inst.label, if *open { tr("   (ouverte)", "   (open)") } else { "" });
            let inst = inst.clone();
            menu.push(item(&label, move |_| drop(platform::launch(&inst, None))));
        }
        menu.push(MenuItem::Separator);
        menu.push(item(tr("Ouvrir Ruche", "Open Ruche"), |token| window(&[], token)));
        if platform::can_manage() {
            menu.push(item(tr("Nouvelle instance…", "New instance…"), |token| window(&["--new"], token)));
            // Programme à part : il finit même si l'icône est quittée.
            menu.push(item(tr("Sauvegarder toutes les instances", "Back up all instances"), |token| window(&["backup"], token)));
        }
        menu.push(MenuItem::Separator);
        menu.push(item(tr("Quitter Ruche", "Quit Ruche"), |_| {
            // Ferme aussi la fenêtre. Les instances Claude restent ouvertes.
            if let Ok(mut window) = UnixStream::connect(platform::runtime_dir().join("ruche.sock")) {
                let _ = window.write_all(b"quit\n");
            }
            std::process::exit(0)
        }));
        menu
    }
}

pub fn run() {
    // Même verrou que l'ancienne icône : jamais deux à la fois.
    let lock = File::create(platform::runtime_dir().join("claude-hub-tray.lock"));
    if lock.as_ref().is_ok_and(|f| f.try_lock().is_err()) {
        return;
    }
    let mut language = Settings::load().language;
    lang::set(language);
    let mut current = scan();
    // Au démarrage de la session, la barre peut arriver après nous.
    let handle = match (Hub { instances: current.clone() }).assume_sni_available(true).spawn() {
        Ok(h) => h,
        Err(e) => return eprintln!("{}", say!("Icône système indisponible : {e}", "Tray icon unavailable: {e}")),
    };
    while !handle.is_stopped() {
        std::thread::sleep(Duration::from_secs(5));
        let settings = Settings::load();
        if !settings.tray {
            return; // retirée depuis les paramètres
        }
        if settings.language != language {
            language = settings.language;
            lang::set(language);
            handle.update(|_| {});
        }
        let now = scan();
        if now != current {
            current = now.clone();
            handle.update(|hub| hub.instances = now);
        }
    }
}
