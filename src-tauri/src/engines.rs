//! Programmes livrés avec FlashGet (ffmpeg, Deno) : emplacement et vérification qu'ils
//! peuvent vraiment s'exécuter. Windows peut les bloquer (Smart App Control, antivirus).

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_shell::ShellExt;

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EngineState {
    Ok,
    Missing,
    /// Refusé par une stratégie de sécurité de Windows.
    Blocked,
    Failed,
}

#[derive(Serialize, Clone, Copy, Debug)]
pub struct EngineHealth {
    pub ffmpeg: EngineState,
    pub deno: EngineState,
}

/// Programme `name` livré à côté de l'exécutable : `name.exe` installé, `name-<triple>.exe` en
/// développement, `name` ailleurs.
pub fn bundled_path(name: &str) -> Option<PathBuf> {
    find_in(std::env::current_exe().ok()?.parent()?, name)
}

fn find_in(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        let file = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let stem = file.strip_suffix(".exe").unwrap_or(file);
        let named = stem == name || stem.strip_prefix(name).is_some_and(|r| r.starts_with('-'));
        named && (file.ends_with(".exe") || !file.contains('.')) && p.is_file()
    })
}

/// Moteurs JavaScript proposés à yt-dlp, nécessaires pour YouTube : le Deno livré, sinon celui
/// du système, et Node.js en secours.
pub fn js_runtime_args() -> Vec<String> {
    js_args(bundled_path("deno").as_deref())
}

fn js_args(deno: Option<&Path>) -> Vec<String> {
    let deno = deno.map_or("deno".to_string(), |p| format!("deno:{}", p.display()));
    vec!["--js-runtimes".into(), deno, "--js-runtimes".into(), "node".into()]
}

/// Sens d'un échec de lancement, d'après le code d'erreur du système.
fn spawn_error_state(kind: std::io::ErrorKind, code: Option<i32>) -> EngineState {
    // 1260 : ERROR_ACCESS_DISABLED_BY_POLICY ; 4551 : ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION ;
    // 225 : ERROR_VIRUS_INFECTED.
    if cfg!(windows) && matches!(code, Some(1260 | 4551 | 225)) {
        return EngineState::Blocked;
    }
    match kind {
        std::io::ErrorKind::NotFound => EngineState::Missing,
        std::io::ErrorKind::PermissionDenied => EngineState::Blocked,
        _ => EngineState::Failed,
    }
}

async fn check(app: &AppHandle, name: &str, arg: &str) -> EngineState {
    let Ok(cmd) = app.shell().sidecar(name) else { return EngineState::Missing };
    let state = match tokio::time::timeout(Duration::from_secs(30), cmd.args([arg]).output()).await {
        Ok(Ok(out)) if out.status.success() => EngineState::Ok,
        Ok(Err(tauri_plugin_shell::Error::Io(e))) => spawn_error_state(e.kind(), e.raw_os_error()),
        _ => EngineState::Failed,
    };
    if state != EngineState::Ok {
        crate::logln!("{name} : inutilisable ({state:?})");
    }
    state
}

/// Vérifie les programmes livrés ; l'interface prévient si l'un d'eux ne peut pas s'exécuter.
#[tauri::command]
pub async fn check_engines(app: AppHandle) -> EngineHealth {
    let (ffmpeg, deno) = tokio::join!(check(&app, "ffmpeg", "-version"), check(&app, "deno", "--version"));
    EngineHealth { ffmpeg, deno }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_bundled_program() {
        let d = tempfile::tempdir().unwrap();
        for f in ["ffmpeg.exe.old", "ffmpeg.d", "ffmpegfoo.exe", "deno.exe"] {
            std::fs::write(d.path().join(f), b"").unwrap();
        }
        assert_eq!(find_in(d.path(), "ffmpeg"), None);
        assert_eq!(find_in(d.path(), "deno"), Some(d.path().join("deno.exe")));
        std::fs::write(d.path().join("ffmpeg-x86_64-pc-windows-msvc.exe"), b"").unwrap();
        assert!(find_in(d.path(), "ffmpeg").is_some());
    }

    #[test]
    fn js_runtimes_prefer_bundled_deno() {
        assert_eq!(js_args(None), ["--js-runtimes", "deno", "--js-runtimes", "node"]);
        assert_eq!(js_args(Some(Path::new("/x/deno")))[1], "deno:/x/deno");
    }

    #[test]
    fn spawn_errors() {
        use std::io::ErrorKind;
        assert_eq!(spawn_error_state(ErrorKind::NotFound, Some(2)), EngineState::Missing);
        assert_eq!(spawn_error_state(ErrorKind::PermissionDenied, Some(5)), EngineState::Blocked);
        assert_eq!(spawn_error_state(ErrorKind::Other, None), EngineState::Failed);
        #[cfg(windows)]
        assert_eq!(spawn_error_state(ErrorKind::Other, Some(4551)), EngineState::Blocked);
    }
}
