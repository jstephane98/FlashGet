//! Journal d'erreurs : `flashget.log` dans le dossier des journaux de l'application.
//! Les adresses y perdent leurs paramètres et identifiants (jetons, mots de passe).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

const FILE: &str = "flashget.log";
const OLD_FILE: &str = "flashget.old.log";
/// Au-delà, le journal devient `flashget.old.log` et un nouveau commence.
const MAX_BYTES: u64 = 1024 * 1024;

static LOG: OnceLock<Mutex<PathBuf>> = OnceLock::new();

/// Comme `eprintln!`, et écrit aussi dans le journal.
#[macro_export]
macro_rules! logln {
    ($($arg:tt)*) => { $crate::applog::write(&format!($($arg)*)) };
}

/// Choisit le dossier du journal ; sans effet s'il ne peut pas être créé.
pub fn init(app: &AppHandle) {
    let Ok(dir) = app.path().app_log_dir() else { return };
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = LOG.set(Mutex::new(dir));
        write(&format!("FlashGet {} démarre", app.package_info().version));
    }
}

pub fn write(msg: &str) {
    let msg = redact(msg);
    eprintln!("{msg}");
    let Some(lock) = LOG.get() else { return };
    let Ok(dir) = lock.lock() else { return };
    let _ = append(&dir, &format!("{} {msg}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")));
}

fn append(dir: &Path, line: &str) -> std::io::Result<()> {
    let path = dir.join(FILE);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_BYTES) {
        std::fs::rename(&path, dir.join(OLD_FILE))?;
    }
    std::fs::OpenOptions::new().create(true).append(true).open(&path)?.write_all(line.as_bytes())
}

/// Retire de chaque adresse les paramètres (`?…`), le fragment et `utilisateur:mot de passe@`.
pub fn redact(msg: &str) -> String {
    let mut out = String::with_capacity(msg.len());
    let mut rest = msg;
    while let Some(i) = rest.find("://") {
        let start = i + 3;
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | ')')).unwrap_or(rest.len());
        let url = &rest[..end];
        let base = url.split(['?', '#']).next().unwrap_or("");
        let host_end = base.find('/').unwrap_or(base.len());
        let (host, path) = base.split_at(host_end);
        out.push_str(host.rsplit('@').next().unwrap_or(host));
        out.push_str(path);
        if base.len() < url.len() {
            out.push_str("?…");
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Montre le journal dans le gestionnaire de fichiers.
#[tauri::command]
pub fn open_log(app: AppHandle) -> Result<(), String> {
    let dir = app.path().app_log_dir().map_err(|e| e.to_string())?;
    app.opener().reveal_item_in_dir(dir.join(FILE)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_hides_secrets_only() {
        assert_eq!(redact("rien ici"), "rien ici");
        assert_eq!(redact("err (https://a.fr/f.zip?token=S3CRET) fin"), "err (https://a.fr/f.zip?…) fin");
        assert_eq!(redact("proxy http://moi:mdp@hote:8080"), "proxy http://hote:8080");
        assert_eq!(redact("https://a.fr/x?u=http://b.fr?k=1 et http://c.fr#z"), "https://a.fr/x?… et http://c.fr?…");
        assert_eq!(redact("https://a.fr/x@1/y"), "https://a.fr/x@1/y");
    }

    #[test]
    fn append_rotates_large_file() {
        let d = tempfile::tempdir().unwrap();
        append(d.path(), "un\n").unwrap();
        append(d.path(), "deux\n").unwrap();
        assert_eq!(std::fs::read_to_string(d.path().join(FILE)).unwrap(), "un\ndeux\n");
        std::fs::write(d.path().join(FILE), vec![b'x'; MAX_BYTES as usize]).unwrap();
        append(d.path(), "trois\n").unwrap();
        assert_eq!(std::fs::read_to_string(d.path().join(FILE)).unwrap(), "trois\n");
        assert_eq!(std::fs::metadata(d.path().join(OLD_FILE)).unwrap().len(), MAX_BYTES);
    }
}
