#![cfg_attr(windows, windows_subsystem = "windows")]

mod cli;
#[cfg(feature = "headless")]
mod headless;
mod markdown;
#[cfg(not(feature = "headless"))]
mod single;

use chrono::{DateTime, Datelike, Local, TimeZone};
use ruche_core::backup::{self, Kind, Snapshot};
use ruche_core::lang::{self, Language, tr};
use ruche_core::settings::Theme as Look;
use ruche_core::{Chat, Format, Instance, Library, Role, Settings, Turn, export, platform, say, transcript, update};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

slint::include_modules!();

const PREVIEW_TURNS: usize = 60;
/// Valeurs derrière les choix de la page Paramètres.
const HOURS: [u32; 4] = [0, 3, 12, 24];
const KEEP: [u32; 3] = [14, 60, 365];
/// Tâches de fond à laisser finir avant de quitter.
static WORK: AtomicUsize = AtomicUsize::new(0);
const PALETTE: [(u8, u8, u8); 8] = [
    (0x2F, 0x85, 0x5A),
    (0xC0, 0x56, 0x21),
    (0x2B, 0x6C, 0xB0),
    (0x6B, 0x46, 0xC1),
    (0xB8, 0x32, 0x80),
    (0x2C, 0x7A, 0x7B),
    (0xB7, 0x79, 0x1F),
    (0x4A, 0x55, 0x68),
];

#[derive(Default)]
struct State {
    lib: Arc<Library>,
    running: Vec<bool>,
    signature: u64,
    filter: Option<usize>,
    /// Identifiants plutôt que positions : la liste peut être rechargée à tout moment.
    active: Option<String>,
    checked: HashSet<String>,
    exported: Option<PathBuf>,
    settings: Settings,
    snapshots: Vec<Snapshot>,
    toast_timer: Timer,
}

type Shared = Rc<RefCell<State>>;

thread_local! {
    // Accès à l'état depuis les réponses des fils de travail, toujours sur le fil de l'interface.
    static STATE: Shared = Shared::default();
}

impl State {
    fn position(&self, id: &str) -> Option<usize> {
        self.lib.chats.iter().position(|c| c.id == id)
    }

    fn active_chat(&self) -> Option<&Chat> {
        self.position(self.active.as_deref()?).map(|i| &self.lib.chats[i])
    }

    /// Chats cochés, sinon le chat affiché.
    fn targets(&self) -> Vec<usize> {
        if self.checked.is_empty() {
            return self.active.as_deref().and_then(|id| self.position(id)).into_iter().collect();
        }
        (0..self.lib.chats.len()).filter(|&i| self.checked.contains(&self.lib.chats[i].id)).collect()
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let settings = Settings::load();
    lang::set(settings.language);
    if args.first().is_some_and(|a| !a.starts_with("--new")) {
        // SAFETY: rattache seulement les messages au terminal d'où part la commande, s'il existe.
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
        if let Err(e) = cli::run(&args) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let new_instance = !args.is_empty();
    #[cfg(not(feature = "headless"))]
    let Some(listener) = single::acquire(new_instance) else { return Ok(()) };
    #[cfg(feature = "headless")]
    let screen = headless::install();
    #[cfg(all(target_os = "linux", not(feature = "headless")))]
    if let Err(e) = platform::first_run() {
        eprintln!("Ruche: {e}");
    }

    let app = App::new()?;
    #[cfg(not(feature = "headless"))]
    slint::set_xdg_app_id(app_id())?;
    app.set_own_frame(cfg!(not(target_os = "macos")));
    app.set_rounded(cfg!(feature = "headless") || cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some());
    if cfg!(target_os = "linux") {
        app.set_ui_font("Ubuntu Sans".into());
    }
    app.set_palette(model(PALETTE.map(tint).to_vec()));
    app.set_version(env!("CARGO_PKG_VERSION").into());
    app.set_can_manage(platform::can_manage());
    app.set_has_tray(platform::has_tray());
    app.set_creating(new_instance && platform::can_manage());
    let state = STATE.with(Rc::clone);
    state.borrow_mut().settings = settings;
    show_settings(&app, &state.borrow().settings);
    app.set_from_store(platform::from_store());
    connect(&app, &state);
    reload(&app);
    look_for_update(&app, &state.borrow().settings);
    let hours = state.borrow().settings.backup_hours;
    thread::spawn(move || platform::renew_backups(hours));

    // Regarde seulement des dates et des verrous : quelques millisecondes, et rien si l'app est réduite.
    let watch = Timer::default();
    let weak = app.as_weak();
    watch.start(TimerMode::Repeated, Duration::from_secs(5), move || {
        if let Some(app) = weak.upgrade()
            && !app.window().is_minimized()
        {
            refresh_if_changed(&app);
        }
    });

    #[cfg(feature = "headless")]
    return headless::run(&app, screen);
    #[cfg(not(feature = "headless"))]
    {
        if let Some(listener) = listener {
            let weak = app.as_weak();
            listener.listen(move |verb, token| {
                let _ = weak.upgrade_in_event_loop(move |app| match verb.as_str() {
                    "quit" => drop((app.hide(), slint::quit_event_loop())),
                    verb => wake(&app, verb == "new", &token),
                });
            });
        }
        app.window().on_close_requested(|| {
            let _ = slint::quit_event_loop();
            slint::CloseRequestResponse::HideWindow
        });
        #[cfg(target_os = "macos")]
        platform::before_quit(finish);
        app.show()?;
        slint::run_event_loop_until_quit()?;
        finish();
        Ok(())
    }
}

/// La fenêtre est fermée, mais une sauvegarde ou un export en cours va à son terme.
#[cfg(not(feature = "headless"))]
fn finish() {
    single::release();
    while WORK.load(Ordering::Acquire) > 0 {
        thread::sleep(Duration::from_millis(50));
    }
}

/// Relie la fenêtre à son raccourci, donc à l'icône épinglée au dock.
#[cfg(not(feature = "headless"))]
fn app_id() -> String {
    #[cfg(target_os = "linux")]
    return platform::app_id();
    #[cfg(not(target_os = "linux"))]
    "ruche".into()
}

/// Sur Wayland, une app ne peut pas passer d'elle-même au premier plan : on rouvre la fenêtre
/// avec le jeton du clic, son contenu est conservé.
#[cfg(not(feature = "headless"))]
fn wake(app: &App, new_instance: bool, token: &str) {
    if new_instance && platform::can_manage() {
        app.set_creating(true);
    }
    app.window().set_minimized(false);
    let _ = app.hide();
    if !token.is_empty() {
        // SAFETY: Slint lit cette variable juste après, sur ce même fil ; nos autres fils
        // ne lisent ni ne modifient l'environnement pendant ce temps.
        unsafe { std::env::set_var("XDG_ACTIVATION_TOKEN", token) };
    }
    let _ = app.show();
}

fn connect(app: &App, state: &Shared) {
    // Branche un rappel en lui donnant l'app et l'état.
    macro_rules! on {
        ($event:ident, |$app:ident, $st:ident $(, $arg:ident)*| $body:block) => {{
            let (weak, $st) = (app.as_weak(), state.clone());
            app.$event(move |$($arg),*| {
                let Some($app) = weak.upgrade() else { return };
                $body
            });
        }};
    }
    on!(on_pick_filter, |app, st, i| {
        st.borrow_mut().filter = usize::try_from(i).ok();
        app.set_filter(i);
        // Un chat d'une autre instance n'a plus sa place à côté de cette liste.
        let hidden = { let s = st.borrow(); s.active_chat().is_some_and(|c| s.filter.is_some_and(|f| f != c.instance)) };
        if hidden {
            st.borrow_mut().active = None;
        }
        show_chats(&app, &st.borrow());
    });
    on!(on_search_changed, |app, st| { show_chats(&app, &st.borrow()) });
    on!(on_pick_chat, |app, st, i| {
        let id = st.borrow().lib.chats.get(i as usize).map(|c| c.id.clone());
        st.borrow_mut().active = id;
        open_chat(&app, &st.borrow());
    });
    on!(on_toggle, |app, st, i| {
        let id = st.borrow().lib.chats.get(i as usize).map(|c| c.id.clone());
        if let Some(id) = id {
            let mut s = st.borrow_mut();
            if !s.checked.remove(&id) {
                s.checked.insert(id);
            }
        }
        show_chats(&app, &st.borrow());
    });
    on!(on_clear_checked, |app, st| {
        st.borrow_mut().checked.clear();
        show_chats(&app, &st.borrow());
    });
    on!(on_check_all, |app, st| {
        {
            let mut s = st.borrow_mut();
            let shown = s.lib.search(s.filter, &app.get_query());
            let ids: Vec<String> = shown.into_iter().map(|i| s.lib.chats[i].id.clone()).collect();
            s.checked.extend(ids);
        }
        show_chats(&app, &st.borrow());
    });
    on!(on_leave_chat, |app, st| {
        st.borrow_mut().active = None;
        app.set_active(-1);
        app.set_turns(model(vec![]));
    });
    on!(on_export, |app, st, zip| {
        start_export(&app, &st, if zip { Format::Zip } else { Format::Markdown })
    });
    on!(on_instance_action, |app, st, i, action| {
        let inst = st.borrow().lib.instances.get(i as usize).cloned();
        if let Some(inst) = inst {
            instance_action(&app, inst, action);
        }
    });
    on!(on_close_instance, |app, st, i| {
        let inst = st.borrow().lib.instances.get(i as usize).cloned();
        if let Some(inst) = inst {
            let done = say!("« {} » est fermée", "“{}” is closed", inst.label);
            in_background(&app, tr("Fermeture…", "Closing…"), move || platform::close(&inst).map(|()| done));
        }
    });
    on!(on_create_instance, |app, _st, name, color| {
        let name = one_line(&name);
        if !name.is_empty() {
            app.set_creating(false);
            let color = (color.red(), color.green(), color.blue());
            in_background(&app, tr("Création…", "Creating…"), move || {
                platform::launch(&platform::create(&name, &initials(&name), color)?, None)?;
                Ok(say!("« {name} » s'ouvre. Connecte-toi avec le compte voulu.", "“{name}” is opening. Sign in with the account you want."))
            });
        }
    });
    app.on_initials_of(|name| initials(&name).into());
    on!(on_backup_all, |app, st| {
        let all = st.borrow().lib.instances.clone();
        start_backup(&app, all);
    });
    on!(on_show_backups, |app, _st| {
        app.set_page(Page::Backups);
        load_backups(&app);
    });
    on!(on_open_backups_folder, |app, _st| {
        let dir = platform::backups_dir();
        if !dir.is_dir() || platform::open_path(&dir).is_err() {
            toast(&app, tr("Aucune sauvegarde pour l'instant", "No backups yet"), None);
        }
    });
    on!(on_ask_restore, |app, st, i| {
        let s = st.borrow();
        let Some((snap, inst)) = restorable(&s, i) else {
            return toast(&app, tr("Cette instance n'existe plus dans Ruche", "This instance is no longer in Ruche"), None);
        };
        let running = inst.is_running();
        app.set_restoring_blocked(running);
        app.set_restoring_text(if running {
            say!("« {} » est ouverte. Ferme-la, puis relance la restauration.", "“{}” is open. Close it, then restore again.", inst.label).into()
        } else {
            say!(
                "Les fichiers manquants de « {} » reviendront comme le {}. Rien de ce qui existe n'est remplacé.",
                "Missing files in “{}” will come back as they were on {}. Nothing that exists is replaced.",
                inst.label,
                snap.date.format(tr("%d/%m/%Y à %H:%M", "%b %-d, %Y at %H:%M"))
            )
            .into()
        });
        app.set_restoring(i);
    });
    on!(on_restore, |app, st, i| {
        let found = restorable(&st.borrow(), i).map(|(s, i)| (s.clone(), i.clone()));
        if let Some((snap, inst)) = found {
            in_background(&app, tr("Restauration…", "Restoring…"), move || {
                Ok(match backup::restore(&inst, &snap)? {
                    0 => tr("Rien ne manquait, tout est déjà là", "Nothing was missing, everything is already there").into(),
                    1 => tr("1 fichier remis", "1 file restored").into(),
                    n => say!("{n} fichiers remis", "{n} files restored"),
                })
            });
        }
    });
    on!(on_prefs_changed, |app, st| {
        let p = app.get_prefs();
        let old = st.borrow().settings.clone();
        let new = Settings {
            theme: [Look::System, Look::Light, Look::Dark][p.theme as usize],
            language: [Language::System, Language::French, Language::English][p.language as usize],
            backup_hours: if frequency(old.backup_hours) == p.frequency { old.backup_hours } else { HOURS[p.frequency as usize] },
            keep_days: if keep(old.keep_days) == p.keep { old.keep_days } else { KEEP[p.keep as usize] },
            tray: p.tray,
            updates: p.updates,
            export_dir: old.export_dir.clone(),
        };
        apply(&app, &st, new);
    });
    on!(on_choose_export_dir, |app, st| {
        let (weak, from) = (app.as_weak(), st.borrow().settings.export_dir());
        thread::spawn(move || {
            let picked = platform::choose_folder(&from);
            let _ = weak.upgrade_in_event_loop(move |app| match picked {
                Ok(Some(dir)) => {
                    let state = STATE.with(Rc::clone);
                    let new = Settings { export_dir: Some(dir), ..state.borrow().settings.clone() };
                    apply(&app, &state, new);
                }
                Ok(None) => {}
                Err(e) => toast(&app, &e.to_string(), None),
            });
        });
    });
    on!(on_refresh, |app, _st| { reload(&app) });
    on!(on_reveal, |app, st| {
        if let Some(path) = st.borrow().exported.clone() {
            let folder = if path.is_dir() { path.as_path() } else { path.parent().unwrap_or(&path) };
            let _ = platform::open_path(folder);
        }
        app.set_toast("".into());
    });
    on!(on_dismiss_toast, |app, _st| { app.set_toast("".into()) });
    app.on_get_update(|| {
        let _ = platform::open_path(update::PAGE.as_ref());
    });
    app.on_open_link(|url| {
        // Les chats peuvent contenir n'importe quel lien : seul le web est ouvert.
        if url.starts_with("https://") || url.starts_with("http://") {
            let _ = platform::open_path(url.as_str().as_ref());
        }
    });
}

fn instance_action(app: &App, inst: Instance, action: InstanceAction) {
    let link = match action {
        InstanceAction::Open => None,
        InstanceAction::NewChat => Some("claude://claude.ai/new?surface=chat&source=desktop_action"),
        InstanceAction::NewCode => Some("claude://code/new?source=desktop_action"),
        InstanceAction::Resume => Some("claude://code/continue?session=last&source=desktop_action"),
        InstanceAction::Backup => return start_backup(app, vec![inst]),
    };
    match platform::launch(&inst, link) {
        Ok(()) => toast(app, &say!("Ouverture de « {} »…", "Opening “{}”…", inst.label), None),
        Err(e) => toast(app, &say!("Impossible d'ouvrir « {} » : {e}", "Could not open “{}”: {e}", inst.label), None),
    }
    // L'instance met un instant à démarrer : la pastille suit sans attendre le prochain contrôle.
    for delay in [1500, 3000] {
        let weak = app.as_weak();
        Timer::single_shot(Duration::from_millis(delay), move || {
            if let Some(app) = weak.upgrade() {
                refresh_if_changed(&app);
            }
        });
    }
}

fn start_backup(app: &App, instances: Vec<Instance>) {
    in_background(app, tr("Sauvegarde en cours…", "Backing up…"), move || {
        backup::backup(&instances, Kind::Manual).map(|r| cli::describe(&r))
    });
}

fn restorable(s: &State, i: i32) -> Option<(&Snapshot, &Instance)> {
    let snap = s.snapshots.get(usize::try_from(i).ok()?)?;
    Some((snap, s.lib.instances.iter().find(|x| x.id == snap.instance)?))
}

fn load_backups(app: &App) {
    let weak = app.as_weak();
    thread::spawn(move || {
        let list = backup::list();
        let _ = weak.upgrade_in_event_loop(move |app| {
            let state = STATE.with(Rc::clone);
            state.borrow_mut().snapshots = list;
            show_backups(&app, &state.borrow());
        });
    });
}

fn show_backups(app: &App, s: &State) {
    let now = Local::now();
    let mut rows = vec![];
    let mut period = "";
    for (i, snap) in s.snapshots.iter().enumerate() {
        let ms = snap.date.and_local_timezone(Local).earliest().map_or(0, |d| d.timestamp_millis());
        let (group, date) = when(ms, now);
        if group != period {
            period = group;
            rows.push(BackupRow { header: group.into(), index: -1, ..Default::default() });
        }
        let inst = s.lib.instances.iter().find(|x| x.id == snap.instance);
        let kind = match snap.kind {
            Kind::Auto => tr("Automatique", "Automatic"),
            Kind::Manual => tr("Lancée par toi", "Started by you"),
            Kind::Before => tr("Avant une restauration", "Before a restore"),
        };
        rows.push(BackupRow {
            header: "".into(),
            index: i as i32,
            label: inst.map_or(&snap.instance, |x| &x.label).into(),
            initials: inst.map_or("?", |x| &x.initials).into(),
            tint: tint(inst.map_or((0x80, 0x80, 0x80), |x| x.color)),
            detail: format!("{date}  –  {kind}").into(),
        });
    }
    app.set_backups(model(rows));
}

/// Choix le plus proche, si le fichier contient une autre valeur.
fn frequency(hours: u32) -> i32 {
    HOURS.iter().position(|h| hours <= *h).unwrap_or(HOURS.len() - 1) as i32
}

fn keep(days: u32) -> i32 {
    KEEP.iter().position(|d| days <= *d).unwrap_or(KEEP.len() - 1) as i32
}

fn show_settings(app: &App, s: &Settings) {
    use slint::language::ColorScheme;
    app.global::<Palette>().set_color_scheme(match s.theme {
        Look::System => ColorScheme::Unknown,
        Look::Light => ColorScheme::Light,
        Look::Dark => ColorScheme::Dark,
    });
    lang::set(s.language);
    app.global::<Lang>().set_en(lang::english());
    app.set_prefs(Prefs {
        theme: s.theme as i32,
        language: s.language as i32,
        frequency: frequency(s.backup_hours),
        keep: keep(s.keep_days),
        tray: s.tray,
        updates: s.updates,
        export_dir: s.export_dir().to_string_lossy().as_ref().into(),
    });
}

/// Une fois par ouverture, sans jamais gêner : sans réseau, rien ne s'affiche.
fn look_for_update(app: &App, s: &Settings) {
    app.set_new_version("".into());
    if !s.updates || platform::from_store() {
        return;
    }
    let weak = app.as_weak();
    thread::spawn(move || {
        if let Some(version) = update::check(env!("CARGO_PKG_VERSION")) {
            let _ = weak.upgrade_in_event_loop(move |app| {
                if app.get_prefs().updates {
                    app.set_new_version(version.into());
                }
            });
        }
    });
}

/// Enregistre les réglages, puis les applique au système. En cas d'échec, tout revient comme avant.
fn apply(app: &App, state: &Shared, new: Settings) {
    let old = std::mem::replace(&mut state.borrow_mut().settings, new.clone());
    show_settings(app, &new);
    if new.language != old.language {
        translate(app, &state.borrow());
    }
    if new.updates != old.updates {
        look_for_update(app, &new);
    }
    let weak = app.as_weak();
    thread::spawn(move || {
        let result = new.save().and_then(|()| {
            if new.tray != old.tray {
                platform::set_tray(new.tray)?;
            }
            if new.backup_hours != old.backup_hours {
                platform::schedule_backups(new.backup_hours)?;
            }
            // Les raccourcis du menu des applications changent aussi de langue.
            #[cfg(target_os = "linux")]
            if new.language != old.language {
                platform::install()?;
            }
            Ok(())
        });
        if let Err(e) = result {
            let _ = old.save();
            let _ = weak.upgrade_in_event_loop(move |app| {
                show_settings(&app, &old);
                STATE.with(|s| s.borrow_mut().settings = old);
                STATE.with(|s| translate(&app, &s.borrow()));
                toast(&app, &say!("Réglage impossible : {e}", "Could not change this setting: {e}"), None);
            });
        }
    });
}

/// Réécrit les textes préparés ici ; ceux de l'interface changent d'eux-mêmes.
fn translate(app: &App, s: &State) {
    show_chats(app, s);
    show_backups(app, s);
    open_chat(app, s);
}

/// Lance une tâche longue sans bloquer l'interface, puis affiche son résultat.
fn in_background(app: &App, during: &str, work: impl FnOnce() -> std::io::Result<String> + Send + 'static) {
    toast(app, during, None);
    STATE.with(|s| s.borrow().toast_timer.stop());
    let weak = app.as_weak();
    app.set_busy(true);
    WORK.fetch_add(1, Ordering::AcqRel);
    thread::spawn(move || {
        let result = work();
        let _ = weak.upgrade_in_event_loop(move |app| {
            app.set_busy(false);
            toast(&app, &result.unwrap_or_else(|e| e.to_string()), None);
            reload(&app);
            load_backups(&app);
        });
        WORK.fetch_sub(1, Ordering::AcqRel);
    });
}

/// Première lettre des deux premiers mots.
fn initials(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric())
        .filter_map(|w| w.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .take(2)
        .collect()
}

/// Lit l'inventaire hors du fil de l'interface.
fn reload(app: &App) {
    let weak = app.as_weak();
    thread::spawn(move || {
        let lib = Library::load();
        let signature = Library::signature(&lib.instances);
        let running: Vec<bool> = lib.instances.iter().map(|i| i.is_running()).collect();
        let _ = weak.upgrade_in_event_loop(move |app| {
            let state = STATE.with(Rc::clone);
            {
                let mut s = state.borrow_mut();
                (s.lib, s.signature, s.running) = (Arc::new(lib), signature, running);
                let known: HashSet<String> = s.lib.chats.iter().map(|c| c.id.clone()).collect();
                s.checked.retain(|id| known.contains(id));
                // Un profil retiré ne doit pas laisser un filtre sur une position invalide.
                s.filter = s.filter.filter(|&i| i < s.lib.instances.len());
            }
            app.set_loading(false);
            let s = state.borrow();
            app.set_filter(s.filter.map_or(-1, |i| i as i32));
            show_instances(&app, &s);
            show_chats(&app, &s);
        });
    });
}

fn refresh_if_changed(app: &App) {
    let state = STATE.with(Rc::clone);
    let (lib, signature) = { let s = state.borrow(); (s.lib.clone(), s.signature) };
    if app.get_loading() {
        return;
    }
    if Library::signature(&lib.instances) != signature {
        return reload(app);
    }
    let running: Vec<bool> = lib.instances.iter().map(|i| i.is_running()).collect();
    if running != state.borrow().running {
        state.borrow_mut().running = running;
        show_instances(app, &state.borrow());
    }
}

fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

fn tint((r, g, b): (u8, u8, u8)) -> slint::Color {
    slint::Color::from_rgb_u8(r, g, b)
}

fn show_instances(app: &App, s: &State) {
    let rows = s.lib.instances.iter().enumerate().map(|(i, inst)| InstanceRow {
        label: inst.label.as_str().into(),
        initials: inst.initials.as_str().into(),
        tint: tint(inst.color),
        count: s.lib.chats.iter().filter(|c| c.instance == i).count() as i32,
        running: s.running.get(i).copied().unwrap_or(false),
    });
    app.set_instances(model(rows.collect()));
    app.set_total(s.lib.chats.len() as i32);
}

fn show_chats(app: &App, s: &State) {
    let now = Local::now();
    let shown = s.lib.search(s.filter, &app.get_query());
    app.set_shown_count(shown.len() as i32);
    let mut rows = Vec::with_capacity(shown.len() + 5);
    let mut period = "";
    for i in shown {
        let c = &s.lib.chats[i];
        let (group, date) = when(c.last_activity, now);
        if group != period {
            period = group;
            rows.push(ChatRow { header: group.into(), index: -1, ..Default::default() });
        }
        let instance = &s.lib.instances[c.instance];
        let project = c.folder.as_deref().and_then(project_name);
        let detail = [s.filter.is_none().then(|| instance.label.clone()), project, c.archived.then(|| tr("archivé", "archived").into())];
        rows.push(ChatRow {
            header: "".into(),
            index: i as i32,
            title: one_line(&c.title).into(),
            detail: detail.into_iter().flatten().collect::<Vec<_>>().join("  –  ").into(),
            date: date.into(),
            tint: tint(instance.color),
            checked: s.checked.contains(&c.id),
        });
    }
    app.set_chats(model(rows));
    app.set_active(s.active.as_deref().and_then(|id| s.position(id)).map_or(-1, |i| i as i32));
    app.set_checked_count(s.checked.len() as i32);
}

/// Nom du dossier de travail, sauf pour les dossiers temporaires créés par l'app.
fn project_name(folder: &std::path::Path) -> Option<String> {
    let scratch = folder.components().any(|c| c.as_os_str() == "scratch-workspaces");
    (!scratch).then(|| folder.file_name()?.to_str().map(str::to_owned))?
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Période du chat et date courte : l'heure pour aujourd'hui et hier, le jour ensuite.
fn when(ms: i64, now: DateTime<Local>) -> (&'static str, String) {
    let Some(t) = Local.timestamp_millis_opt(ms).single().filter(|_| ms > 0) else { return (tr("Sans date", "No date"), String::new()) };
    let day = tr("%d/%m", "%b %-d");
    match (now.date_naive() - t.date_naive()).num_days() {
        ..=0 => (tr("Aujourd'hui", "Today"), t.format("%H:%M").to_string()),
        1 => (tr("Hier", "Yesterday"), t.format("%H:%M").to_string()),
        2..=6 => (tr("7 derniers jours", "Last 7 days"), t.format(day).to_string()),
        7..=30 => (tr("30 derniers jours", "Last 30 days"), t.format(day).to_string()),
        _ if t.year() == now.year() => (tr("Plus ancien", "Older"), t.format(day).to_string()),
        _ => (tr("Plus ancien", "Older"), t.format(tr("%d/%m/%y", "%b %-d, %Y")).to_string()),
    }
}

fn open_chat(app: &App, s: &State) {
    let Some((i, chat)) = s.active.as_deref().and_then(|id| s.position(id)).map(|i| (i, &s.lib.chats[i])) else { return };
    app.set_active(i as i32);
    app.set_chat_title(one_line(&chat.title).into());
    app.set_chat_meta(chat_meta(s, chat).into());
    app.set_turns(model(vec![]));
    app.set_preview_loading(true);
    let (weak, paths, id) = (app.as_weak(), chat.transcripts.clone(), chat.id.clone());
    thread::spawn(move || {
        let result = transcript::preview(&paths, PREVIEW_TURNS);
        let _ = weak.upgrade_in_event_loop(move |app| {
            // La personne a pu ouvrir un autre chat entre-temps.
            if STATE.with(|s| s.borrow().active.as_deref() != Some(id.as_str())) {
                return;
            }
            app.set_preview_loading(false);
            match result {
                Ok((turns, truncated)) => {
                    app.set_truncated(truncated);
                    app.set_turns(model(turns.iter().map(turn_row).collect()));
                    // Les hauteurs se précisent à mesure que la fin de la liste est mesurée.
                    for delay in [20, 80, 160] {
                        let weak = app.as_weak();
                        Timer::single_shot(Duration::from_millis(delay), move || {
                            if let Some(app) = weak.upgrade() {
                                app.invoke_show_end();
                            }
                        });
                    }
                }
                Err(e) => toast(&app, &say!("Lecture impossible : {e}", "Could not read this chat: {e}"), None),
            }
        });
    });
}

fn chat_meta(s: &State, chat: &Chat) -> String {
    let size = match chat.size {
        0 => tr("conversation introuvable", "conversation not found").into(),
        n if n < 1 << 20 => say!("{} Ko", "{} KB", (n >> 10).max(1)),
        n => say!("{} Mo", "{} MB", n >> 20),
    };
    format!("{}  –  {size}", s.lib.instances[chat.instance].label)
}

fn turn_row(t: &Turn) -> TurnRow {
    let user = t.role == Role::User;
    let mut meta = export::local_time(&t.timestamp);
    if t.tools > 0 {
        meta.push_str(&format!("  –  {} action{}", t.tools, if t.tools > 1 { "s" } else { "" }));
    }
    TurnRow { user, text: markdown::styled(&t.text), meta: meta.into() }
}

fn start_export(app: &App, state: &Shared, format: Format) {
    let (lib, targets) = { let s = state.borrow(); (s.lib.clone(), s.targets()) };
    if targets.is_empty() || app.get_busy() {
        return;
    }
    app.set_busy(true);
    WORK.fetch_add(1, Ordering::AcqRel);
    let (weak, dest) = (app.as_weak(), state.borrow().settings.export_dir());
    thread::spawn(move || {
        let chats: Vec<&Chat> = targets.iter().map(|&i| &lib.chats[i]).collect();
        let result = ruche_core::export(&lib, &chats, format, &dest);
        WORK.fetch_sub(1, Ordering::AcqRel);
        let _ = weak.upgrade_in_event_loop(move |app| {
            app.set_busy(false);
            match result {
                Ok(path) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    toast(&app, &say!("Exporté : {name}", "Exported: {name}"), Some(path));
                }
                Err(e) => toast(&app, &say!("Export impossible : {e}", "Could not export: {e}"), None),
            }
        });
    });
}

fn toast(app: &App, text: &str, exported: Option<PathBuf>) {
    app.set_toast(text.into());
    app.set_toast_has_path(exported.is_some());
    let weak = app.as_weak();
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.exported = exported;
        s.toast_timer.start(TimerMode::SingleShot, Duration::from_secs(8), move || {
            if let Some(app) = weak.upgrade() {
                app.set_toast("".into());
            }
        });
    });
}

#[cfg(test)]
mod tests {
    /// Un texte ajouté à l'interface sans son anglais fait échouer les tests.
    #[test]
    fn chaque_texte_existe_en_anglais() {
        const SAME: [&str; 8] = ["Ruche", "Ruche ", "Markdown", "Zip", "Menu", "Version ", "Français", "English"];
        for (file, ui) in [("app", include_str!("../ui/app.slint")), ("widgets", include_str!("../ui/widgets.slint"))] {
            for (n, line) in ui.lines().enumerate() {
                for (i, piece) in line.split('"').enumerate().filter(|(i, _)| i % 2 == 1) {
                    let before = line.split('"').nth(i - 1).unwrap_or_default().trim_end();
                    let known = SAME.contains(&piece) || piece.contains(".altplus.dev") || before.ends_with("Lang.t(") || before == ",";
                    let shown = piece.starts_with(char::is_uppercase) || !piece.is_ascii();
                    assert!(known || !shown, "{file}.slint:{} : « {piece} » n'a pas d'anglais", n + 1);
                }
            }
        }
    }
}
