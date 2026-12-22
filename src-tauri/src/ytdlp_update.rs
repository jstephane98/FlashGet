//! Mise à jour de yt-dlp : vérification de la dernière version, téléchargement contrôlé par
//! somme SHA-256, installation dans le dossier de données.

use crate::state::AppState;
use crate::ytdlp::parse_version;
use crate::ytdlp_bin::{apply_pending_swap, data_bin_dir, resolve_override};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::path::Path;
use std::sync::atomic::Ordering as AtomicOrdering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_shell::ShellExt;

const LAST_CHECK_KEY: &str = "ytdlp_update.last_check";
/// "1" : la dernière installation automatique a échoué, à retenter sans attendre un jour.
const FAILED_KEY: &str = "ytdlp_update.failed";
const LATEST_PAGE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest";
const API_LATEST: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const DOWNLOAD_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/download";
#[allow(non_snake_case)]
fn INVALID() -> &'static str {
    download_core::i18n::tr("fichier téléchargé invalide", "Invalid downloaded file")
}
const CHECK_INTERVAL_SECS: i64 = 86_400;
/// FlashGet reste souvent ouvert des jours dans la zone de notification.
const AUTO_CHECK_EVERY: Duration = Duration::from_secs(3600);
#[allow(non_snake_case)]
fn NET() -> &'static str {
    download_core::i18n::tr("Impossible de joindre GitHub", "Couldn't reach GitHub")
}
const MAX_BYTES: u64 = 200 * 1024 * 1024;
use crate::platform::{YTDLP_ASSET, YTDLP_DOWNLOAD as DOWNLOAD_FILE, YTDLP_FILE, YTDLP_NEXT as NEXT_FILE};

#[derive(Debug, PartialEq, Eq)]
pub enum InstallOutcome {
    /// `yt-dlp.exe` a été remplacé ; la chaîne est la nouvelle version.
    Replaced(String),
    /// La cible est verrouillée : la nouvelle version attend en `yt-dlp.next.exe`.
    Pending(String),
}

#[derive(Serialize)]
pub struct YtdlpUpdateResult {
    pub version: String,
    /// `true` : la version attend en `yt-dlp.next.exe` et servira au prochain démarrage.
    pub pending: bool,
}

#[derive(Serialize)]
pub struct YtdlpUpdateInfo {
    pub current: Option<String>,
    pub latest: String,
    pub available: bool,
    pub last_check: Option<i64>,
}

/// Composants numériques séparés par `.` ; un composant absent ou illisible vaut 0.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let parts = |v: &str| -> Vec<u64> { v.trim().split('.').map(|c| c.parse().unwrap_or(0)).collect() };
    let (pa, pb) = (parts(a), parts(b));
    for i in 0..pa.len().max(pb.len()) {
        let o = pa.get(i).copied().unwrap_or(0).cmp(&pb.get(i).copied().unwrap_or(0));
        if o != Ordering::Equal {
            return o;
        }
    }
    Ordering::Equal
}

/// Somme (hex minuscules) de `file` dans un fichier `<hex>  <nom>` (format `sha256sum`).
pub fn parse_sha256sums(text: &str, file: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let (sum, name) = (it.next()?, it.next()?);
        (name.trim_start_matches('*') == file).then(|| sum.to_lowercase())
    })
}

pub fn latest_tag(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    v.get("tag_name")?.as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

/// Version dans l'adresse `…/releases/tag/<version>`.
pub fn tag_from_url(url: &str) -> Option<String> {
    let tag = url.split_once("/releases/tag/")?.1.split(['/', '?', '#']).next()?;
    (!tag.is_empty()).then(|| tag.to_string())
}

/// La vérification automatique est due : une par jour, ou tout de suite après un échec.
pub fn auto_check_due(now: i64, last: Option<i64>, failed: bool) -> bool {
    failed || check_is_stale(now, last)
}

/// La copie du dossier de données est périmée si le yt-dlp fourni est au moins aussi récent.
/// Une version inconnue : on ne supprime rien.
pub fn should_drop_data_copy(bundled: Option<&str>, data: Option<&str>) -> bool {
    match (bundled, data) {
        (Some(b), Some(d)) => compare_versions(b, d) != Ordering::Less,
        _ => false,
    }
}

/// Taille reçue conforme à l'annonce du serveur (inconnue : acceptée).
pub fn length_ok(total: Option<u64>, len: usize) -> bool {
    total.map_or(true, |t| t == len as u64)
}

/// Tolérant à l'horloge : la vérification est due sauf si `0 <= now - last < 86400`.
pub fn check_is_stale(now: i64, last: Option<i64>) -> bool {
    match last {
        Some(l) => !(0..CHECK_INTERVAL_SECS).contains(&(now - l)),
        None => true,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Écrit `bytes` dans `dir/yt-dlp.download`, vérifie la somme, puis `run_version`, et seulement
/// ensuite remplace `yt-dlp.exe` (ou, si la cible est verrouillée, dépose `yt-dlp.next.exe`).
/// En cas d'échec de la vérification, le fichier temporaire est supprimé et rien d'autre ne bouge.
pub fn install_from_bytes(
    dir: &Path,
    bytes: &[u8],
    expected_sha: &str,
    run_version: impl Fn(&Path) -> Option<String>,
) -> Result<InstallOutcome, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let download = dir.join(DOWNLOAD_FILE);
    // `fs::write` referme le fichier avant le renommage.
    if let Err(e) = std::fs::write(&download, bytes).and_then(|_| crate::platform::make_executable(&download)) {
        crate::logln!("mise à jour de yt-dlp : écriture : {e}");
        let _ = std::fs::remove_file(&download);
        return Err(INVALID().to_string());
    }
    let verified = if hex(&Sha256::digest(bytes)).eq_ignore_ascii_case(expected_sha.trim()) {
        run_version(&download)
    } else {
        None
    };
    let Some(version) = verified else {
        let _ = std::fs::remove_file(&download);
        return Err(INVALID().to_string());
    };
    let next = dir.join(NEXT_FILE);
    if std::fs::rename(&download, dir.join(YTDLP_FILE)).is_ok() {
        // Une ancienne version en attente écraserait celle-ci au prochain démarrage.
        let _ = std::fs::remove_file(&next);
        return Ok(InstallOutcome::Replaced(version));
    }
    let _ = std::fs::remove_file(&next);
    if let Err(e) = std::fs::rename(&download, &next) {
        crate::logln!("mise à jour de yt-dlp : {e}");
        let _ = std::fs::remove_file(&download);
        return Err(INVALID().to_string());
    }
    Ok(InstallOutcome::Pending(version))
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn read_last_check(app: &AppHandle) -> Option<i64> {
    app.state::<AppState>().storage.get_pref(LAST_CHECK_KEY).ok().flatten()?.parse().ok()
}

fn last_install_failed(app: &AppHandle) -> bool {
    app.state::<AppState>().storage.get_pref(FAILED_KEY).ok().flatten().as_deref() == Some("1")
}

fn record_install(app: &AppHandle, failed: bool) {
    let _ = app.state::<AppState>().storage.set_pref(FAILED_KEY, if failed { "1" } else { "0" });
}

fn record_last_check(app: &AppHandle) {
    let _ = app.state::<AppState>().storage.set_pref(LAST_CHECK_KEY, &now_secs().to_string());
}

fn http_client(app: &AppHandle) -> Result<reqwest::Client, String> {
    let proxy = app.state::<AppState>().storage.get_settings().map(|s| s.proxy_url).unwrap_or_default();
    let builder = reqwest::Client::builder()
        .user_agent("FlashGet")
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(30));
    download_core::http::with_proxy(builder, &proxy)
        .and_then(|b| b.build())
        .map_err(|e| {
            crate::logln!("mise à jour de yt-dlp : client HTTP : {e}");
            NET().to_string()
        })
}

/// Version affichée par `path --version`.
async fn exe_version(app: &AppHandle, path: &Path) -> Option<String> {
    let out = app.shell().command(path).args(["--version"]).output().await.ok()?;
    out.status.success().then(|| parse_version(&String::from_utf8_lossy(&out.stdout))).flatten()
}

async fn sidecar_version(app: &AppHandle) -> Option<String> {
    let out = app.shell().sidecar("yt-dlp").ok()?.args(["--version"]).output().await.ok()?;
    out.status.success().then(|| parse_version(&String::from_utf8_lossy(&out.stdout))).flatten()
}

/// Dernière version publiée. L'API de GitHub limite le nombre de requêtes par adresse Internet
/// (vite atteint derrière une adresse partagée) : à défaut, la page des versions, qui redirige
/// vers la dernière.
async fn fetch_latest(client: &reqwest::Client) -> Result<String, String> {
    match latest_from_api(client).await {
        Ok(tag) => return Ok(tag),
        Err(e) => crate::logln!("version de yt-dlp : API de GitHub : {e}"),
    }
    latest_from_page(client).await.map_err(|e| {
        crate::logln!("version de yt-dlp : page de GitHub : {e}");
        NET().to_string()
    })
}

async fn latest_from_api(client: &reqwest::Client) -> Result<String, String> {
    let resp = client.get(API_LATEST).timeout(Duration::from_secs(30)).send().await.map_err(|e| download_core::http::describe_reqwest_error(&e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let body = resp.text().await.map_err(|e| download_core::http::describe_reqwest_error(&e))?;
    latest_tag(&body).ok_or_else(|| "réponse illisible".to_string())
}

async fn latest_from_page(client: &reqwest::Client) -> Result<String, String> {
    let resp = client.get(LATEST_PAGE).timeout(Duration::from_secs(30)).send().await.map_err(|e| download_core::http::describe_reqwest_error(&e))?;
    tag_from_url(resp.url().as_str()).ok_or_else(|| format!("HTTP {}, adresse inattendue", resp.status().as_u16()))
}

/// Version de yt-dlp réellement utilisée ; supprime une copie périmée du dossier de données.
async fn current_version(app: &AppHandle) -> Option<String> {
    let data_path = data_bin_dir(app).and_then(|d| resolve_override(&d));
    let current;
    if let Some(path) = data_path {
        let data_v = exe_version(app, &path).await;
        let bundled_v = sidecar_version(app).await;
        // Pendant une mise à jour, la copie fraîchement installée ne doit pas être supprimée.
        let updating = app.state::<AppState>().ytdlp_updating.load(AtomicOrdering::SeqCst);
        if !updating && should_drop_data_copy(bundled_v.as_deref(), data_v.as_deref()) && std::fs::remove_file(&path).is_ok() {
            if let Ok(mut g) = app.state::<AppState>().ytdlp_version.lock() {
                *g = None;
            }
            // Une version vérifiée peut attendre en `.next` : elle prend la place de la copie.
            let swapped = path.parent().is_some_and(|d| apply_pending_swap(d).unwrap_or(false));
            if swapped {
                let new_v = exe_version(app, &path).await;
                if should_drop_data_copy(bundled_v.as_deref(), new_v.as_deref()) && std::fs::remove_file(&path).is_ok() {
                    current = bundled_v;
                } else {
                    current = new_v;
                }
            } else {
                current = bundled_v;
            }
        } else if updating {
            current = data_v;
        } else {
            // Copie illisible : version inconnue, pour qu'une mise à jour puisse la réparer.
            current = data_v;
        }
    } else {
        current = sidecar_version(app).await;
    }
    current
}

#[tauri::command]
pub async fn check_ytdlp_update(app: AppHandle) -> Result<YtdlpUpdateInfo, String> {
    let current = current_version(&app).await;
    let latest = fetch_latest(&http_client(&app)?).await?;
    record_last_check(&app);
    let available = current.as_deref().map_or(true, |c| compare_versions(c, &latest) == Ordering::Less);
    Ok(YtdlpUpdateInfo { current, latest, available, last_check: read_last_check(&app) })
}

#[tauri::command]
pub fn get_ytdlp_last_check(app: AppHandle) -> Option<i64> {
    read_last_check(&app)
}

/// Remet `ytdlp_updating` à faux quelle que soit la sortie.
struct UpdatingGuard<'a>(&'a std::sync::atomic::AtomicBool);
impl Drop for UpdatingGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, AtomicOrdering::SeqCst);
    }
}

/// Télécharge `yt-dlp.exe` en mémoire (plafonné), en signalant la progression.
async fn download_exe(app: &AppHandle, client: &reqwest::Client, tag: &str) -> Result<Vec<u8>, String> {
    let mut resp = client.get(format!("{DOWNLOAD_BASE}/{tag}/{YTDLP_ASSET}")).send().await.map_err(|_| NET().to_string())?;
    if !resp.status().is_success() {
        return Err(NET().into());
    }
    let total = resp.content_length();
    if total.is_some_and(|t| t > MAX_BYTES) {
        return Err(INVALID().into());
    }
    let mut bytes: Vec<u8> = Vec::with_capacity(total.unwrap_or(0).min(MAX_BYTES) as usize);
    let mut last_emit = Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now);
    while let Some(chunk) = resp.chunk().await.map_err(|_| NET().to_string())? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() as u64 > MAX_BYTES {
            return Err(INVALID().into());
        }
        if last_emit.elapsed() >= Duration::from_millis(100) {
            last_emit = Instant::now();
            let _ = app.emit("ytdlp-update-progress", serde_json::json!({ "downloaded": bytes.len(), "total": total }));
        }
    }
    let _ = app.emit("ytdlp-update-progress", serde_json::json!({ "downloaded": bytes.len(), "total": total }));
    // Un fichier tronqué est écarté ici : la somme ne correspondrait de toute façon pas.
    if !length_ok(total, bytes.len()) {
        return Err(INVALID().into());
    }
    Ok(bytes)
}

/// Télécharge, vérifie et installe la dernière version.
async fn fetch_and_install(app: &AppHandle) -> Result<InstallOutcome, String> {
    let client = http_client(app)?;
    let tag = fetch_latest(&client).await?;
    let sums = client.get(format!("{DOWNLOAD_BASE}/{tag}/SHA2-256SUMS")).timeout(Duration::from_secs(30)).send().await.map_err(|_| NET().to_string())?;
    if !sums.status().is_success() {
        return Err(NET().into());
    }
    let sums = sums.text().await.map_err(|_| NET().to_string())?;
    let expected = parse_sha256sums(&sums, YTDLP_ASSET).ok_or_else(|| INVALID().to_string())?;

    let bytes = download_exe(app, &client, &tag).await?;

    let dir = data_bin_dir(app).ok_or_else(|| {
        crate::logln!("mise à jour de yt-dlp : dossier de données introuvable");
        INVALID().to_string()
    })?;
    // `install_from_bytes` est synchrone ; la vérification `--version` passe par le plugin shell
    // (asynchrone), pilotée depuis un thread bloquant avec `block_on`.
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        install_from_bytes(&dir, &bytes, &expected, |p| tauri::async_runtime::block_on(exe_version(&app2, p)))
    })
    .await
    .map_err(|e| {
        crate::logln!("mise à jour de yt-dlp : {e}");
        INVALID().to_string()
    })?
}

#[tauri::command]
pub async fn update_ytdlp(app: AppHandle) -> Result<YtdlpUpdateResult, String> {
    let state = app.state::<AppState>();
    if state.ytdlp_updating.swap(true, AtomicOrdering::SeqCst) {
        return Err(download_core::i18n::tr("Mise à jour déjà en cours", "An update is already in progress").into());
    }
    let _guard = UpdatingGuard(&state.ytdlp_updating);

    let outcome = fetch_and_install(&app).await?;

    let (version, pending) = match outcome {
        InstallOutcome::Replaced(v) => (v, false),
        InstallOutcome::Pending(v) => (v, true),
    };
    if let Ok(mut g) = state.ytdlp_version.lock() {
        *g = None;
    }
    record_last_check(&app);
    record_install(&app, false);
    Ok(YtdlpUpdateResult { version, pending })
}

/// Vérification quotidienne, 10 s après l'ouverture puis tant que FlashGet reste ouvert ; un
/// échec est retenté au bout d'une heure. N'ouvre jamais de message en cas d'échec.
pub fn start_ytdlp_auto_check(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(10)).await;
        loop {
            if auto_check_due(now_secs(), read_last_check(&app), last_install_failed(&app)) {
                auto_check(&app).await;
            }
            tokio::time::sleep(AUTO_CHECK_EVERY).await;
        }
    });
}

async fn auto_check(app: &AppHandle) {
    let info = match check_ytdlp_update(app.clone()).await {
        Ok(i) => i,
        Err(e) => return crate::logln!("vérification de yt-dlp : {e}"),
    };
    if !info.available {
        return record_install(app, false);
    }
    let auto = app.state::<AppState>().storage.get_settings().map(|s| s.ytdlp_auto_update).unwrap_or(true);
    if !auto {
        // Rien à retenter : l'installation attend un clic.
        record_install(app, false);
        let _ = app.emit("ytdlp-update-available", serde_json::json!({ "current": info.current, "latest": info.latest }));
        return;
    }
    match update_ytdlp(app.clone()).await {
        Ok(r) => {
            crate::logln!("yt-dlp mis à jour : {}", r.version);
            let _ = app.emit("ytdlp-updated", serde_json::json!({ "version": r.version, "pending": r.pending }));
        }
        Err(e) => {
            crate::logln!("mise à jour de yt-dlp : {e}");
            if e != download_core::i18n::tr("Mise à jour déjà en cours", "An update is already in progress") {
                record_install(app, true);
                let _ = app.emit("ytdlp-update-available", serde_json::json!({ "current": info.current, "latest": info.latest }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("flashget-ytdlp-upd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn sha(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
    }

    #[test]
    fn compare_orders_versions() {
        assert_eq!(compare_versions("2026.10.30", "2026.11.08"), Ordering::Less);
        assert_eq!(compare_versions("2026.11.08", "2026.11.08.1"), Ordering::Less);
        assert_eq!(compare_versions("2026.11.08", "2026.11.08"), Ordering::Equal);
        assert_eq!(compare_versions("2026.11.10", "2026.11.9"), Ordering::Greater);
    }

    #[test]
    fn sums_pick_exact_file() {
        let t = "aaaa1111  yt-dlp\nBBBB2222  yt-dlp.exe\ncccc3333  yt-dlp_x86.exe\n";
        assert_eq!(parse_sha256sums(t, "yt-dlp.exe"), Some("bbbb2222".into()));
        assert_eq!(parse_sha256sums(t, "absent.exe"), None);
    }

    #[test]
    fn tag_from_redirected_url() {
        assert_eq!(tag_from_url("https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12"), Some("2026.12.12".into()));
        assert_eq!(tag_from_url("https://github.com/yt-dlp/yt-dlp/releases/tag/2026.12.12?x=1"), Some("2026.12.12".into()));
        assert_eq!(tag_from_url("https://github.com/yt-dlp/yt-dlp/releases"), None);
        assert_eq!(tag_from_url("https://github.com/yt-dlp/yt-dlp/releases/tag/"), None);
    }

    #[test]
    fn failed_install_is_retried_before_the_next_day() {
        assert!(!auto_check_due(1000, Some(900), false));
        assert!(auto_check_due(1000, Some(900), true));
        assert!(auto_check_due(1000, None, false));
        assert!(auto_check_due(900 + CHECK_INTERVAL_SECS, Some(900), false));
    }

    #[test]
    fn latest_tag_reads_tag_name() {
        assert_eq!(latest_tag(r#"{"tag_name":"2026.11.08","x":1}"#), Some("2026.11.08".into()));
        assert_eq!(latest_tag("pas du json"), None);
        assert_eq!(latest_tag("{}"), None);
    }

    #[test]
    fn install_rejects_bad_checksum() {
        let d = tmp("badsum");
        std::fs::write(d.join(YTDLP_FILE), b"old").unwrap();
        let called = std::cell::Cell::new(false);
        let r = install_from_bytes(&d, b"new", &sha(b"autre"), |_| {
            called.set(true);
            Some("1".into())
        });
        assert!(!called.get(), "run_version ne doit pas être appelé avant la somme");
        assert_eq!(r, Err("fichier téléchargé invalide".to_string()));
        assert_eq!(std::fs::read(d.join(YTDLP_FILE)).unwrap(), b"old");
        assert!(!d.join(DOWNLOAD_FILE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn install_rejects_unrunnable() {
        let d = tmp("unrunnable");
        std::fs::write(d.join(YTDLP_FILE), b"old").unwrap();
        let r = install_from_bytes(&d, b"new", &sha(b"new"), |_| None);
        assert_eq!(r, Err("fichier téléchargé invalide".to_string()));
        assert_eq!(std::fs::read(d.join(YTDLP_FILE)).unwrap(), b"old");
        assert!(!d.join(DOWNLOAD_FILE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn install_replaces() {
        let d = tmp("replace");
        std::fs::write(d.join(YTDLP_FILE), b"old").unwrap();
        std::fs::write(d.join(NEXT_FILE), b"older").unwrap();
        let upper = sha(b"new").to_uppercase();
        let r = install_from_bytes(&d, b"new", &upper, |p| {
            assert!(p.ends_with(DOWNLOAD_FILE));
            Some("2026.11.08".into())
        });
        assert_eq!(r, Ok(InstallOutcome::Replaced("2026.11.08".into())));
        assert_eq!(std::fs::read(d.join(YTDLP_FILE)).unwrap(), b"new");
        assert!(!d.join(NEXT_FILE).exists());
        assert!(!d.join(DOWNLOAD_FILE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn install_falls_back_to_next_when_locked() {
        let d = tmp("locked");
        let target = d.join(YTDLP_FILE);
        std::fs::write(&target, b"old").unwrap();
        std::fs::write(d.join(NEXT_FILE), b"older").unwrap();
        #[cfg(windows)]
        let _lock = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().read(true).share_mode(0).open(&target).unwrap()
        };
        #[cfg(not(windows))]
        {
            // Cible non remplaçable : un dossier à la place du fichier.
            std::fs::remove_file(&target).unwrap();
            std::fs::create_dir(&target).unwrap();
        }
        let r = install_from_bytes(&d, b"new", &sha(b"new"), |_| Some("2026.11.08".into()));
        assert_eq!(r, Ok(InstallOutcome::Pending("2026.11.08".into())));
        assert_eq!(std::fs::read(d.join(NEXT_FILE)).unwrap(), b"new");
        assert!(!d.join(DOWNLOAD_FILE).exists());
        #[cfg(windows)]
        {
            drop(_lock);
            assert_eq!(std::fs::read(&target).unwrap(), b"old");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn download_removed_when_next_rename_fails() {
        let d = tmp("nextfail");
        let target = d.join(YTDLP_FILE);
        std::fs::write(&target, b"old").unwrap();
        // `.next` est un dossier non vide : ni suppression ni renommage possibles.
        std::fs::create_dir(d.join(NEXT_FILE)).unwrap();
        std::fs::write(d.join(NEXT_FILE).join("x"), b"x").unwrap();
        #[cfg(windows)]
        let _lock = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().read(true).share_mode(0).open(&target).unwrap()
        };
        #[cfg(not(windows))]
        {
            std::fs::remove_file(&target).unwrap();
            std::fs::create_dir(&target).unwrap();
        }
        let r = install_from_bytes(&d, b"new", &sha(b"new"), |_| Some("1".into()));
        assert_eq!(r, Err("fichier téléchargé invalide".to_string()));
        assert!(!d.join(DOWNLOAD_FILE).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn length_and_staleness_rules() {
        assert!(length_ok(None, 5));
        assert!(length_ok(Some(5), 5));
        assert!(!length_ok(Some(6), 5));
        assert!(!check_is_stale(1000, Some(500)));
        assert!(check_is_stale(100_000, Some(500)));
        assert!(check_is_stale(500, Some(1000)), "horloge reculée");
        assert!(check_is_stale(500, None));
    }

    #[test]
    fn stale_data_copy_removed() {
        assert!(should_drop_data_copy(Some("2026.11.08"), Some("2026.10.30")));
        assert!(should_drop_data_copy(Some("2026.11.08"), Some("2026.11.08")));
        assert!(!should_drop_data_copy(Some("2026.10.30"), Some("2026.11.08")));
        assert!(!should_drop_data_copy(None, Some("2026.11.08")));
        assert!(!should_drop_data_copy(Some("2026.11.08"), None));
    }
}
