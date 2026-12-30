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

#[cfg(windows)]
pub use windows::{acquire, release};

/// Même principe que sous Linux, avec un canal nommé de Windows.
#[cfg(windows)]
mod windows {
    use std::fs::{File, OpenOptions};
    use std::io::{BufRead, BufReader, Write};
    use std::mem::ManuallyDrop;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    pub struct Listener(OwnedHandle);

    fn name() -> String {
        format!(r"\\.\pipe\ruche-{}", std::env::var("USERNAME").unwrap_or_default())
    }

    /// `None` si une fenêtre est déjà ouverte : elle a reçu la demande.
    pub fn acquire(new_instance: bool) -> Option<Option<Listener>> {
        if let Ok(mut other) = OpenOptions::new().write(true).open(name()) {
            // SAFETY: simple autorisation de passer au premier plan, sans pointeur.
            unsafe { AllowSetForegroundWindow(ASFW_ANY) };
            if writeln!(other, "{}", if new_instance { "new" } else { "show" }).is_ok() {
                return None;
            }
        }
        let wide: Vec<u16> = name().encode_utf16().chain([0]).collect();
        // SAFETY: `wide` se termine par zéro ; le canal obtenu n'appartient qu'à `Listener`.
        let pipe = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                64,
                0,
                std::ptr::null(),
            )
        };
        let found = pipe != INVALID_HANDLE_VALUE;
        // SAFETY: le canal est valide, vérifié juste avant.
        Some(found.then(|| Listener(unsafe { OwnedHandle::from_raw_handle(pipe) })))
    }

    pub fn release() {}

    impl Listener {
        /// Appelle `wake(demande, "")` à chaque demande.
        pub fn listen(self, wake: impl Fn(String, String) + Send + 'static) {
            std::thread::spawn(move || {
                loop {
                    let pipe = self.0.as_raw_handle();
                    // SAFETY: le canal reste ouvert tant que ce fil tourne ; `ManuallyDrop` évite de le fermer deux fois.
                    let file = unsafe {
                        ConnectNamedPipe(pipe, std::ptr::null_mut());
                        ManuallyDrop::new(File::from_raw_handle(pipe))
                    };
                    let mut line = String::new();
                    if BufReader::new(&*file).read_line(&mut line).is_ok() && matches!(line.trim(), "new" | "show" | "quit") {
                        wake(line.trim().to_owned(), String::new());
                    }
                    // SAFETY: même canal, prêt pour la demande suivante.
                    unsafe { DisconnectNamedPipe(pipe) };
                }
            });
        }
    }
}
