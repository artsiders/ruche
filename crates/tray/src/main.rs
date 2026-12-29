//! Icône de la barre système. Tourne en permanence : volontairement séparée de la fenêtre,
//! sans interface graphique, pour rester minuscule.

#[cfg(target_os = "linux")]
mod linux;

fn main() {
    #[cfg(target_os = "linux")]
    linux::run();
    #[cfg(not(target_os = "linux"))]
    eprintln!("Icône système pas encore disponible sur ce système.");
}
