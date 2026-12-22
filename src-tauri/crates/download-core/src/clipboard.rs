//! Choix d'un lien à proposer quand l'utilisateur copie du texte.
//! Volontairement restrictif : proposer chaque page web copiée serait pénible.

use crate::categorizer::categorize;
use crate::model::Category;

/// Au-delà, ce n'est pas un lien copié mais un document.
const MAX_LEN: usize = 4096;

/// Hôtes dont les pages sont des vidéos ou de la musique (sous-domaines compris),
/// avec les débuts de chemin acceptés (vide = toute page sauf l'accueil).
const MEDIA_HOSTS: &[(&str, &[&str])] = &[
    ("youtube.com", &["/watch", "/shorts/", "/playlist", "/live/"]),
    ("youtu.be", &[]),
    ("vimeo.com", &[]),
    ("dailymotion.com", &["/video/", "/playlist/"]),
    ("dai.ly", &[]),
    ("soundcloud.com", &[]),
    ("twitch.tv", &["/videos/"]),
];

/// Le texte copié est-il un lien que FlashGet sait télécharger ? `Some(lien)` seulement si le
/// texte entier est une adresse http(s) vers un fichier connu, un flux ou une page vidéo.
pub fn pick_link(text: &str) -> Option<String> {
    let link = text.trim();
    if link.is_empty() || link.len() > MAX_LEN || link.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (scheme, rest) = link.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    let file = path.rsplit('/').next().unwrap_or("").to_ascii_lowercase();
    let wanted = categorize(&file) != Category::Other
        || file.ends_with(".m3u8")
        || file.ends_with(".mpd")
        || is_media_page(&host, path);
    wanted.then(|| link.to_string())
}

fn is_media_page(host: &str, path: &str) -> bool {
    MEDIA_HOSTS.iter().any(|(h, starts)| {
        let same = host == *h || host.strip_suffix(h).is_some_and(|sub| sub.ends_with('.'));
        same && if starts.is_empty() { path.len() > 1 } else { starts.iter().any(|s| path.starts_with(s)) }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_files_streams_and_video_pages() {
        for l in [
            "https://exemple.com/film.MKV?jeton=1",
            "http://exemple.com:8080/a/archive.zip#x",
            "https://cdn.exemple.com/live/index.m3u8",
            "https://www.youtube.com/watch?v=abc",
            "https://youtu.be/abc",
            "https://vimeo.com/123",
        ] {
            assert_eq!(pick_link(&format!("  {l}\n")).as_deref(), Some(l));
        }
    }

    #[test]
    fn ignores_everything_else() {
        for l in [
            "",
            "bonjour",
            "https://exemple.com/article",
            "https://exemple.com",
            "https://www.youtube.com/",
            "https://youtu.be/",
            "https://fauxyoutube.com/watch?v=abc",
            "ftp://exemple.com/a.zip",
            "voir https://exemple.com/a.zip",
            "https://exemple.com/a.zip https://exemple.com/b.zip",
            "https:///a.zip",
        ] {
            assert_eq!(pick_link(l), None, "{l}");
        }
        assert_eq!(pick_link(&format!("https://e.com/{}.zip", "a".repeat(5000))), None);
    }
}
