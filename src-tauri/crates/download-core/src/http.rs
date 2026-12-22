use crate::model::{ProbeResult, RequestHeaders};
use crate::CoreError;
use async_trait::async_trait;
use bytes::Bytes;
use futures_util::stream::BoxStream;
use std::sync::{Arc, RwLock};

/// Abstraction réseau. La prod utilise reqwest ; les tests un fake en mémoire.
#[async_trait]
pub trait ByteFetcher: Send + Sync {
    /// Inspecte l'URL : taille, support des Range, nom de fichier suggéré.
    async fn probe(&self, url: &str, headers: &RequestHeaders) -> Result<ProbeResult, CoreError>;

    /// Récupère un flux d'octets. `range` = intervalle inclusif (start, end).
    /// Si `range` est None, récupère tout le corps.
    async fn fetch_range(
        &self,
        url: &str,
        range: Option<(u64, u64)>,
        headers: &RequestHeaders,
    ) -> Result<BoxStream<'static, Result<Bytes, CoreError>>, CoreError>;

    /// POST (corps JSON p. ex. licence ClearKey). Impl par défaut = non supporté.
    async fn post(
        &self,
        _url: &str,
        _body: &[u8],
        _content_type: &str,
        _headers: &RequestHeaders,
    ) -> Result<Vec<u8>, CoreError> {
        Err(CoreError::Media(crate::i18n::tr("POST non supporté par ce fetcher", "POST not supported by this fetcher").into()))
    }
}

/// Implémentation de production basée sur reqwest.
#[derive(Clone)]
pub struct ReqwestFetcher {
    /// Partagé entre les clones : un changement de proxy vaut aussi pour les
    /// téléchargements en cours, dès leur requête suivante.
    client: Arc<RwLock<reqwest::Client>>,
}

/// Adresse de proxy acceptée : `http://` ou `https://` suivi d'un hôte.
pub fn is_proxy_url(s: &str) -> bool {
    reqwest::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}

/// Applique le proxy `url` (vide = réglage du système), jamais pour cette machine.
pub fn with_proxy(builder: reqwest::ClientBuilder, url: &str) -> Result<reqwest::ClientBuilder, reqwest::Error> {
    if url.is_empty() {
        return Ok(builder);
    }
    let local = reqwest::NoProxy::from_string("localhost,127.0.0.1,::1");
    Ok(builder.proxy(reqwest::Proxy::all(url)?.no_proxy(local)))
}

fn build_client(proxy: &str) -> Result<reqwest::Client, reqwest::Error> {
    let builder = reqwest::Client::builder()
        // Échouer vite et clairement si la connexion ne s'établit pas
        // (DNS, route absente, pare-feu) au lieu de pendre indéfiniment.
        .connect_timeout(std::time::Duration::from_secs(20))
        .user_agent(concat!("FlashGet/", env!("CARGO_PKG_VERSION")));
    with_proxy(builder, proxy)?.build()
}

impl ReqwestFetcher {
    pub fn new() -> Self {
        let client = build_client("").expect("failed to build reqwest client (TLS backend init failed)");
        Self { client: Arc::new(RwLock::new(client)) }
    }

    /// Change de proxy (vide = réglage du système) ; en cas d'erreur, l'ancien reste utilisé.
    pub fn set_proxy(&self, url: &str) -> Result<(), CoreError> {
        let client = build_client(url).map_err(|e| CoreError::Network(describe_reqwest_error(&e)))?;
        *self.client.write().unwrap() = client;
        Ok(())
    }

    fn client(&self) -> reqwest::Client {
        self.client.read().unwrap().clone()
    }
}

impl Default for ReqwestFetcher {
    fn default() -> Self { Self::new() }
}

#[async_trait]
impl ByteFetcher for ReqwestFetcher {
    async fn probe(&self, url: &str, headers: &RequestHeaders) -> Result<ProbeResult, CoreError> {
        // Une requête Range de 0-0 révèle Accept-Ranges + Content-Range (=> taille totale).
        let req = self
            .client()
            .get(url)
            .header(reqwest::header::RANGE, "bytes=0-0");
        let resp = apply_headers(req, headers)
            .send()
            .await
            .map_err(|e| CoreError::Network(describe_reqwest_error(&e)))?;

        let status = resp.status();
        let headers = resp.headers().clone();
        let content_type = headers
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());

        // 206 Partial Content => le serveur supporte les Range.
        let supports_ranges = status == reqwest::StatusCode::PARTIAL_CONTENT
            || headers
                .get(reqwest::header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.contains("bytes"))
                .unwrap_or(false);

        // Taille totale : depuis Content-Range "bytes 0-0/12345", sinon Content-Length.
        let total_bytes = headers
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .or_else(|| {
                if !supports_ranges {
                    headers
                        .get(reqwest::header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<u64>().ok())
                } else {
                    None
                }
            });

        let file_name = file_name_from_url(url);

        Ok(ProbeResult { total_bytes, supports_ranges, file_name, content_type, status: status.as_u16() })
    }

    async fn fetch_range(
        &self,
        url: &str,
        range: Option<(u64, u64)>,
        headers: &RequestHeaders,
    ) -> Result<BoxStream<'static, Result<Bytes, CoreError>>, CoreError> {
        use futures_util::StreamExt;

        let mut req = self.client().get(url);
        if let Some((start, end)) = range {
            req = req.header(reqwest::header::RANGE, format!("bytes={start}-{end}"));
        }
        let resp = apply_headers(req, headers)
            .send()
            .await
            .map_err(|e| CoreError::Network(describe_reqwest_error(&e)))?;
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND || status == reqwest::StatusCode::GONE {
            return Err(CoreError::NotFound(format!("HTTP {} pour {url}", status.as_u16())));
        }
        let resp = resp.error_for_status().map_err(|e| status_error(&e))?;
        if !range_honoured(range, status.as_u16()) {
            // Corps entier renvoyé pour une plage en milieu de fichier : l'écrire à l'offset
            // demandé corromprait le fichier.
            return Err(CoreError::Unsupported);
        }

        let stream = resp
            .bytes_stream()
            .map(|chunk| chunk.map_err(|e| CoreError::Network(describe_reqwest_error(&e))));
        Ok(stream.boxed())
    }

    async fn post(
        &self,
        url: &str,
        body: &[u8],
        content_type: &str,
        headers: &RequestHeaders,
    ) -> Result<Vec<u8>, CoreError> {
        let req = self.client().post(url).header(reqwest::header::CONTENT_TYPE, content_type).body(body.to_vec());
        let resp = apply_headers(req, headers)
            .send()
            .await
            .map_err(|e| CoreError::Network(describe_reqwest_error(&e)))?;
        let resp = resp.error_for_status().map_err(|e| status_error(&e))?;
        let bytes = resp.bytes().await.map_err(|e| CoreError::Network(describe_reqwest_error(&e)))?;
        Ok(bytes.to_vec())
    }
}

/// Vrai si le content-type désigne une page HTML (insensible casse/espaces).
pub fn is_html(content_type: &Option<String>) -> bool {
    content_type
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase().starts_with("text/html"))
        .unwrap_or(false)
}

/// Construit un message d'erreur réseau détaillé. Le message de surface de
/// reqwest est générique (« error sending request for url ») ; la vraie raison
/// (échec DNS, connexion refusée, certificat invalide, timeout…) vit dans la
/// chaîne `source()`. On la déroule pour la rendre visible à l'utilisateur.
pub fn describe_reqwest_error(e: &reqwest::Error) -> String {
    let mut kinds = Vec::new();
    if e.is_timeout() { kinds.push("timeout"); }
    if e.is_connect() { kinds.push("connexion"); }
    if e.is_request() { kinds.push("requête"); }
    if e.is_body() { kinds.push("corps"); }
    if e.is_decode() { kinds.push("décodage"); }
    let prefix = if kinds.is_empty() {
        String::new()
    } else {
        format!("[{}] ", kinds.join("/"))
    };

    let mut chain = vec![e.to_string()];
    let mut src = std::error::Error::source(e);
    while let Some(s) = src {
        let msg = s.to_string();
        if chain.last().map(|l| l != &msg).unwrap_or(true) {
            chain.push(msg);
        }
        src = s.source();
    }
    format!("{prefix}{}", chain.join(" → "))
}

/// Une plage qui commence après l'octet 0 n'est servie correctement que par un 206 ; un 200
/// signifie que le serveur ignore `Range` et renvoie le fichier depuis le début.
/// Une plage depuis 0 (ou aucune plage) accepte n'importe quel succès.
pub fn range_honoured(range: Option<(u64, u64)>, status: u16) -> bool {
    match range {
        Some((start, _)) if start > 0 => status == 206,
        _ => true,
    }
}

/// Erreur d'`error_for_status` : garde le code HTTP pour distinguer 4xx (définitif) de 5xx
/// (passager). Sans code (cas théorique), c'est une erreur réseau.
fn status_error(e: &reqwest::Error) -> CoreError {
    match e.status() {
        Some(s) => CoreError::Http { status: s.as_u16(), message: describe_reqwest_error(e) },
        None => CoreError::Network(describe_reqwest_error(e)),
    }
}

/// Pose Referer/Cookie/User-Agent sur la requête quand ils sont présents.
/// Le User-Agent par requête écrase celui par défaut du client.
fn apply_headers(mut req: reqwest::RequestBuilder, headers: &RequestHeaders) -> reqwest::RequestBuilder {
    if let Some(r) = &headers.referrer {
        req = req.header(reqwest::header::REFERER, r);
    }
    if let Some(c) = &headers.cookie {
        req = req.header(reqwest::header::COOKIE, c);
    }
    if let Some(ua) = &headers.user_agent {
        req = req.header(reqwest::header::USER_AGENT, ua);
    }
    req
}

/// Déduit un nom de fichier depuis l'URL (dernier segment de chemin), assaini.
pub fn file_name_from_url(url: &str) -> Option<String> {
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    let last = without_query.rsplit('/').next().unwrap_or("").trim();
    let candidate = std::path::Path::new(last)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    if candidate.is_empty() || candidate == "." || candidate == ".." {
        return None;
    }
    // neutralize any residual separators / drive markers
    let cleaned: String = candidate
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':') { '_' } else { c })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        None
    } else {
        Some(cleaned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_file_name_from_url() {
        assert_eq!(file_name_from_url("https://x.com/a/b/film.mkv?token=1"), Some("film.mkv".into()));
        assert_eq!(file_name_from_url("https://x.com/"), None);
        // traversal segment is rejected
        assert_eq!(file_name_from_url("https://x.com/a/.."), None);
        // percent-encoded traversal stays a literal (not decoded) segment — fine
        assert_eq!(file_name_from_url("https://x.com/a/%2e%2e"), Some("%2e%2e".into()));
    }

    #[test]
    fn proxy_urls() {
        for ok in ["http://proxy:3128", "https://moi:mdp@proxy.fr:8443"] {
            assert!(is_proxy_url(ok), "{ok}");
        }
        for bad in ["", "proxy:3128", "socks5://proxy:1080", "http://", "n'importe quoi"] {
            assert!(!is_proxy_url(bad), "{bad}");
        }
    }

    #[tokio::test]
    async fn requests_go_through_the_proxy() {
        // Ce faux proxy répond à tout ; l'hôte demandé n'existe pas.
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let addr = server.server_addr().to_ip().unwrap();
        let seen = std::thread::spawn(move || {
            let req = server.recv().unwrap();
            let url = req.url().to_string();
            req.respond(tiny_http::Response::from_string("ok")).unwrap();
            url
        });
        let f = ReqwestFetcher::new();
        f.set_proxy(&format!("http://{addr}")).unwrap();
        let r = f.clone().probe("http://hote.invalid/a.zip", &RequestHeaders::default()).await.unwrap();
        assert_eq!(r.status, 200);
        assert!(seen.join().unwrap().contains("hote.invalid/a.zip"));
    }

    #[test]
    fn range_must_be_honoured_past_offset_zero() {
        assert!(range_honoured(Some((100, 199)), 206));
        assert!(!range_honoured(Some((100, 199)), 200), "200 = corps entier, pas la plage");
        assert!(range_honoured(Some((0, 199)), 200), "depuis 0, le corps entier convient");
        assert!(range_honoured(Some((0, 199)), 206));
        assert!(range_honoured(None, 200));
    }

    #[test]
    fn is_html_detects_html_content_type() {
        assert!(is_html(&Some("text/html".to_string())));
        assert!(is_html(&Some("text/html; charset=utf-8".to_string())));
        assert!(is_html(&Some("  TEXT/HTML ".to_string())));
        assert!(!is_html(&Some("video/mp4".to_string())));
        assert!(!is_html(&Some("application/x-mpegurl".to_string())));
        assert!(!is_html(&None));
    }
}
