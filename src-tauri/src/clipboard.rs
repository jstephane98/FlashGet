//! Surveillance facultative du presse-papiers : propose un lien copié, ne télécharge rien seul.
//! Rien n'est lu tant que le réglage est désactivé, et rien n'est enregistré.

use crate::state::AppState;
use download_core::clipboard::pick_link;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

const POLL: Duration = Duration::from_millis(1000);

/// Numéro qui change à chaque copie : évite d'ouvrir le presse-papiers pour rien.
#[cfg(windows)]
fn change_count() -> Option<u32> {
    #[link(name = "user32")]
    extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    // SAFETY : fonction Win32 sans paramètre ni effet de bord.
    Some(unsafe { GetClipboardSequenceNumber() })
}

#[cfg(not(windows))]
fn change_count() -> Option<u32> {
    None
}

/// Décide quoi proposer d'une lecture à l'autre.
#[derive(Default)]
struct Watcher {
    enabled: bool,
    last: Option<String>,
}

impl Watcher {
    /// `text` : contenu actuel. Le contenu déjà présent à l'activation n'est pas proposé.
    fn observe(&mut self, text: Option<String>) -> Option<String> {
        let first = !std::mem::replace(&mut self.enabled, true);
        let text = text?;
        if self.last.as_deref() == Some(text.as_str()) {
            return None;
        }
        let link = pick_link(&text);
        self.last = Some(text);
        link.filter(|_| !first)
    }

    fn disable(&mut self) {
        *self = Self::default();
    }
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut watcher = Watcher::default();
        let mut seen = None;
        let mut clipboard = None;
        loop {
            std::thread::sleep(POLL);
            let on = app.state::<AppState>().storage.get_settings().map(|s| s.watch_clipboard).unwrap_or(false);
            if !on {
                watcher.disable();
                seen = None;
                clipboard = None;
                continue;
            }
            let count = change_count();
            if count.is_some() && count == seen {
                continue;
            }
            if clipboard.is_none() {
                clipboard = arboard::Clipboard::new().ok();
            }
            let Some(c) = clipboard.as_mut() else { continue };
            let text = match c.get_text() {
                Ok(t) => Some(t),
                // Occupé par un autre programme : nouvel essai au tour suivant.
                Err(arboard::Error::ClipboardOccupied) => continue,
                Err(_) => None,
            };
            seen = count;
            if let Some(url) = watcher.observe(text) {
                let _ = app.emit("clipboard://link", serde_json::json!({ "url": url }));
                // Fenêtre au premier plan : le bandeau suffit.
                let focused = app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
                if !focused {
                    let title = download_core::i18n::tr("Télécharger le lien copié ?", "Download the copied link?");
                    crate::commands::show_notification(&app, title, &crate::applog::redact(&url));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proposes_each_new_link_once() {
        let mut w = Watcher::default();
        let t = |s: &str| Some(s.to_string());
        assert_eq!(w.observe(t("https://a.fr/deja.zip")), None, "déjà là à l'activation");
        assert_eq!(w.observe(t("https://a.fr/b.zip")), t("https://a.fr/b.zip"));
        assert_eq!(w.observe(t("https://a.fr/b.zip")), None);
        assert_eq!(w.observe(None), None);
        assert_eq!(w.observe(t("bonjour")), None);
        assert_eq!(w.observe(t("https://a.fr/b.zip")), t("https://a.fr/b.zip"));
        w.disable();
        assert_eq!(w.observe(t("https://a.fr/c.zip")), None);
    }

    #[test]
    fn first_read_empty_then_link() {
        let mut w = Watcher::default();
        assert_eq!(w.observe(None), None);
        assert!(w.observe(Some("https://a.fr/b.zip".into())).is_some());
    }
}
