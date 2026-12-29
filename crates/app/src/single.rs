//! Une seule fenêtre à la fois : un second lancement réveille la première.

#[cfg(unix)]
pub use unix::{acquire, release};

#[cfg(unix)]
mod unix {
    use ruche_core::platform;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::time::Duration;

    pub struct Listener(UnixListener);

    /// `None` si une fenêtre est déjà ouverte : elle a reçu la demande.
    pub fn acquire(new_instance: bool) -> Option<Option<Listener>> {
        let path = platform::runtime_dir().join("ruche.sock");
        if let Ok(mut other) = UnixStream::connect(&path) {
            let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
            let verb = if new_instance { "new" } else { "show" };
            if writeln!(other, "{verb} {token}").is_ok() {
                return None;
            }
        }
        // Personne n'écoute : reste d'une fenêtre arrêtée brutalement.
        let _ = std::fs::remove_file(&path);
        Some(UnixListener::bind(&path).ok().map(Listener))
    }

    /// À la fermeture : un nouveau lancement ne doit plus s'adresser à cette fenêtre.
    pub fn release() {
        let _ = std::fs::remove_file(platform::runtime_dir().join("ruche.sock"));
    }

    impl Listener {
        /// Appelle `wake(demande, jeton)` à chaque demande.
        pub fn listen(self, wake: impl Fn(String, String) + Send + 'static) {
            std::thread::spawn(move || {
                for stream in self.0.incoming().flatten() {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                    let mut line = String::new();
                    if BufReader::new(stream).read_line(&mut line).is_ok() {
                        let (verb, token) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
                        if matches!(verb, "new" | "show" | "quit") {
                            wake(verb.to_owned(), token.to_owned());
                        }
                    }
                }
            });
        }
    }
}

// Windows : à faire avec un canal nommé, une fois l'app testée sur ce système.
#[cfg(not(unix))]
pub struct Listener;
#[cfg(not(unix))]
pub fn acquire(_new_instance: bool) -> Option<Option<Listener>> {
    Some(None)
}
#[cfg(not(unix))]
pub fn release() {}
#[cfg(not(unix))]
impl Listener {
    pub fn listen(self, _wake: impl Fn(String, String) + Send + 'static) {}
}
