pub mod catalog;
pub mod html_template;
pub mod json_manifest;
pub mod mangadex;
pub mod opds;
pub mod suwayomi;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub use html_template::HtmlTemplateSource;
pub use json_manifest::JsonManifestSource;
pub use mangadex::MangaDexProvider;
pub use opds::OpdsSource;
pub use suwayomi::SuwayomiSource;

use crate::types::{
    CatalogFilter, CatalogSort, ChapterItem, CustomSourceConfig, DiscoverySectionKind, MangaDetail,
    OriginLangFilter, PageSource, RemoteManga, SourceAuth, SourceCapabilities, SourceKind,
    SourceSummary,
};

pub const PRIMARY_SOURCE_ID: &str = "mangadex";

/// Hard upper bound on chapter page counts parsed from untrusted remote feeds.
pub const MAX_CHAPTER_PAGES: usize = 2_000;

/// Maximum byte size accepted when downloading a single remote image (64 MiB).
pub const MAX_IMAGE_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

/// Maximum byte size accepted when fetching a remote JSON/XML feed response (10 MiB).
pub const MAX_FEED_RESPONSE_BYTES: usize = 10 * 1024 * 1024;

static ATOMIC_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static SAME_ORIGIN_IMAGE_CLIENT: OnceLock<reqwest::Client> = OnceLock::new();

fn auth_safe_image_client() -> &'static reqwest::Client {
    SAME_ORIGIN_IMAGE_CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("Solstice/", env!("CARGO_PKG_VERSION")))
            .redirect(same_origin_redirect_policy())
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Returns `true` when `base_url` and `target_url` share the exact same HTTP(S) origin
/// `(scheme, host, port_or_known_default)`.
pub fn same_origin(base_url: &str, target_url: &str) -> bool {
    let Ok(base) = url::Url::parse(base_url.trim()) else {
        return false;
    };
    let Ok(target) = url::Url::parse(target_url.trim()) else {
        return false;
    };
    if !matches!(base.scheme(), "http" | "https") || !matches!(target.scheme(), "http" | "https") {
        return false;
    }
    let (Some(base_host), Some(target_host)) = (base.host_str(), target.host_str()) else {
        return false;
    };
    base.scheme() == target.scheme()
        && base_host.eq_ignore_ascii_case(target_host)
        && base.port_or_known_default() == target.port_or_known_default()
}

/// Redirect policy that permits up to 10 redirects strictly within the same origin
/// as the initial request URL, preventing `Authorization` or custom API-key headers
/// from being forwarded across origins.
pub fn same_origin_redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 10 {
            return attempt.error("Too many redirects");
        }
        if let Some(first) = attempt.previous().first() {
            if !same_origin(first.as_str(), attempt.url().as_str()) {
                return attempt.error("Cross-origin redirect blocked for authenticated request");
            }
        }
        attempt.follow()
    })
}

/// Filters `headers` so they are only returned when `target_url` is same-origin with `base_url`.
pub fn filter_headers_for_url(
    base_url: &str,
    target_url: &str,
    headers: &[(String, String)],
) -> Vec<(String, String)> {
    if headers.is_empty() || !same_origin(base_url, target_url) {
        Vec::new()
    } else {
        headers.to_vec()
    }
}

/// Streams a `reqwest::Response` into a `Vec<u8>`, aborting if the body exceeds `max_bytes`.
pub async fn read_bounded_bytes(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> anyhow::Result<Vec<u8>> {
    if let Some(len) = resp.content_length() {
        if len > max_bytes as u64 {
            anyhow::bail!(
                "Response size ({len} bytes) exceeds maximum allowed limit ({max_bytes} bytes)"
            );
        }
    }
    let initial_cap = resp
        .content_length()
        .map(|l| (l as usize).min(max_bytes).min(1024 * 1024))
        .unwrap_or(0);
    let mut buf = Vec::with_capacity(initial_cap);
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| anyhow::anyhow!("Failed reading response chunk: {e}"))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            anyhow::bail!(
                "Response body exceeded maximum allowed limit ({max_bytes} bytes)"
            );
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// Streams a `reqwest::Response` into a UTF-8 `String`, aborting if the body exceeds `max_bytes`.
pub async fn read_bounded_text(
    resp: reqwest::Response,
    max_bytes: usize,
) -> anyhow::Result<String> {
    let bytes = read_bounded_bytes(resp, max_bytes).await?;
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

fn sanitize_cache_segment(raw: &str) -> String {
    let sanitized: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if sanitized.is_empty() {
        "unnamed".to_string()
    } else {
        sanitized
    }
}

/// Computes a safe, canonical cover cache file path under `cache_dir` for `(source_id, manga_id)`.
/// Neutralizes path traversal characters while keeping primary (`mangadex`) filenames backwards-compatible.
pub fn cover_cache_path(cache_dir: &Path, source_id: &str, manga_id: &str) -> PathBuf {
    let trimmed_source = source_id.trim();
    let safe_manga = sanitize_cache_segment(manga_id);
    if trimmed_source.is_empty() || trimmed_source == PRIMARY_SOURCE_ID {
        cache_dir.join(format!("{safe_manga}.jpg"))
    } else {
        let safe_source = sanitize_cache_segment(trimmed_source);
        cache_dir.join(format!("{safe_source}_{safe_manga}.jpg"))
    }
}

/// Atomically writes `bytes` to `target` via a unique sibling temp file so concurrent
/// cover downloads never leave partial/corrupted files on disk.
pub async fn write_file_atomic(target: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(parent) = target.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("cache.jpg");
    let tmp_path = target.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));

    if let Err(e) = tokio::fs::write(&tmp_path, bytes).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e.into());
    }

    match tokio::fs::rename(&tmp_path, target).await {
        Ok(()) => Ok(()),
        Err(first_err) => {
            // On Windows, rename fails if destination already exists; remove and retry once.
            if target.exists() {
                let _ = tokio::fs::remove_file(target).await;
                if tokio::fs::rename(&tmp_path, target).await.is_ok() {
                    return Ok(());
                }
            }
            let _ = tokio::fs::remove_file(&tmp_path).await;
            // If a concurrent writer already finished writing a non-empty file, treat as success.
            if let Ok(meta) = tokio::fs::metadata(target).await {
                if meta.len() > 0 {
                    return Ok(());
                }
            }
            Err(first_err.into())
        }
    }
}

/// Validates and normalizes a user-provided source base URL.
/// Allows ONLY `http` and `https` schemes with a host, rejects control characters/newlines,
/// and strips trailing slashes from the normalized URL.
pub fn validate_source_url(raw: &str) -> anyhow::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("Source URL cannot be empty");
    }
    if trimmed.chars().any(char::is_control) {
        anyhow::bail!("Source URL contains invalid control characters");
    }
    let parsed = url::Url::parse(trimmed)
        .map_err(|e| anyhow::anyhow!("Invalid source URL: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            anyhow::bail!("Unsupported URL scheme '{other}': only http and https are allowed");
        }
    }
    if !parsed.has_host() {
        anyhow::bail!("Source URL must include a host");
    }
    let normalized = parsed.as_str().trim_end_matches('/').to_string();
    Ok(normalized)
}

/// Resolves a potentially relative URL or path against a validated base URL.
/// Rejects non-http(s) schemes and control characters.
pub fn resolve_relative_url(base_url: &str, href: &str) -> anyhow::Result<String> {
    let trimmed = href.trim();
    if trimmed.is_empty() {
        anyhow::bail!("URL or path is empty");
    }
    if trimmed.chars().any(char::is_control) {
        anyhow::bail!("URL contains invalid control characters");
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let parsed = url::Url::parse(trimmed)
            .map_err(|e| anyhow::anyhow!("Invalid URL: {e}"))?;
        if !matches!(parsed.scheme(), "http" | "https") || !parsed.has_host() {
            anyhow::bail!("Resolved URL must use http or https with a host");
        }
        return Ok(parsed.as_str().to_string());
    }

    let base_with_slash = if base_url.ends_with('/') {
        base_url.to_string()
    } else {
        format!("{base_url}/")
    };
    let base = url::Url::parse(&base_with_slash)
        .map_err(|e| anyhow::anyhow!("Invalid base URL: {e}"))?;
    let joined = base
        .join(trimmed)
        .map_err(|e| anyhow::anyhow!("Failed to resolve relative URL '{trimmed}': {e}"))?;
    match joined.scheme() {
        "http" | "https" if joined.has_host() => Ok(joined.as_str().to_string()),
        other => anyhow::bail!("Resolved URL uses unsupported scheme '{other}'"),
    }
}

/// Redacts any credentials or auth header values from error strings before surfacing to UI/logs.
pub fn sanitize_error_text(msg: &str, auth: &SourceAuth) -> String {
    let mut out = msg.to_string();
    match auth {
        SourceAuth::None => {}
        SourceAuth::Basic { username, password } => {
            if !password.is_empty() {
                out = out.replace(password, "***");
            }
            if !username.is_empty() && !password.is_empty() {
                use base64::Engine;
                let encoded =
                    base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
                out = out.replace(&encoded, "***");
            }
        }
        SourceAuth::Bearer { token } => {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                out = out.replace(trimmed, "***");
            }
        }
        SourceAuth::ApiKey { value, .. } => {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                out = out.replace(trimmed, "***");
            }
        }
    }
    out
}

/// Applies source-configured headers onto a `reqwest::RequestBuilder`.
pub fn apply_headers(
    mut req: reqwest::RequestBuilder,
    headers: &[(String, String)],
) -> reqwest::RequestBuilder {
    for (name, value) in headers {
        if !name.trim().is_empty() {
            req = req.header(name.as_str(), value.as_str());
        }
    }
    req
}

/// Downloads and caches a cover thumbnail image directly to `file_path`, using bounded reads,
/// same-origin redirect enforcement whenever `headers` is non-empty, and atomic file replacement.
pub async fn download_image_to_cache_path(
    client: &reqwest::Client,
    file_path: &Path,
    image_url: &str,
    headers: &[(String, String)],
) -> anyhow::Result<PathBuf> {
    if file_path.is_file() {
        if let Ok(meta) = tokio::fs::metadata(file_path).await {
            if meta.len() > 0 {
                return Ok(file_path.to_path_buf());
            }
        }
    }

    if image_url.trim().is_empty() {
        anyhow::bail!(
            "Cannot cache empty cover URL for '{}'",
            file_path.display()
        );
    }

    let validated = validate_source_url(image_url)
        .or_else(|_| resolve_relative_url(image_url, image_url))?;
    // When attaching auth/custom headers, enforce same-origin redirect policy so
    // credentials cannot be forwarded across hosts via 3xx redirects.
    let active_client = if headers.is_empty() {
        client
    } else {
        auth_safe_image_client()
    };
    let req = apply_headers(active_client.get(&validated), headers);
    let resp = req
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Cover download failed: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        anyhow::bail!("Cover download returned HTTP {}", status.as_u16());
    }
    let bytes = read_bounded_bytes(resp, MAX_IMAGE_RESPONSE_BYTES)
        .await
        .map_err(|e| anyhow::anyhow!("Failed reading cover bytes: {e}"))?;
    if bytes.is_empty() {
        anyhow::bail!("Cover image response was empty");
    }

    write_file_atomic(file_path, &bytes).await?;
    Ok(file_path.to_path_buf())
}

/// Downloads and caches a cover thumbnail image locally using optional per-source headers.
pub async fn download_image_to_cache(
    client: &reqwest::Client,
    cache_key: &str,
    image_url: &str,
    headers: &[(String, String)],
    cache_dir: &Path,
) -> anyhow::Result<PathBuf> {
    let safe_key = sanitize_cache_segment(cache_key);
    let file_path = cache_dir.join(format!("{safe_key}.jpg"));
    download_image_to_cache_path(client, &file_path, image_url, headers).await
}

/// Downloads and caches a cover image using the canonical `(source_id, manga_id)` cache path.
pub async fn download_cover_for_source(
    client: &reqwest::Client,
    source_id: &str,
    manga_id: &str,
    image_url: &str,
    headers: &[(String, String)],
    cache_dir: &Path,
) -> anyhow::Result<PathBuf> {
    let file_path = cover_cache_path(cache_dir, source_id, manga_id);
    download_image_to_cache_path(client, &file_path, image_url, headers).await
}

/// Abstract multi-source provider trait implemented by MangaDex, Suwayomi, OPDS, and JSON Manifest sources.
#[async_trait::async_trait]
pub trait MangaSource: Send + Sync {
    /// Stable identifier of the source (e.g. `"mangadex"`, or custom UUID/slug).
    fn id(&self) -> &str;

    /// Display name of the source (e.g. `"MangaDex"`, `"My Suwayomi"`).
    fn name(&self) -> &str;

    /// Connector kind.
    fn kind(&self) -> SourceKind;

    /// Capabilities exposed by this source.
    fn capabilities(&self) -> SourceCapabilities;

    /// True only for the primary built-in MangaDex source.
    fn is_primary(&self) -> bool {
        self.id() == PRIMARY_SOURCE_ID
    }

    /// Optional base origin URL used to restrict auth headers strictly to same-origin requests.
    fn origin_url(&self) -> Option<&str> {
        None
    }

    /// Optional HTTP headers needed to fetch covers or page images from this source.
    fn image_headers(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Returns image headers safe to attach to `target_url` (same-origin guarded when `origin_url` is set).
    fn image_headers_for_url(&self, target_url: &str) -> Vec<(String, String)> {
        let headers = self.image_headers();
        if headers.is_empty() {
            return headers;
        }
        match self.origin_url() {
            Some(base) => filter_headers_for_url(base, target_url, &headers),
            None => headers,
        }
    }

    /// Lightweight connectivity & auth verification returning a human-readable summary.
    async fn test_connection(&self) -> anyhow::Result<String>;

    /// Fetch a paginated slice of manga matching `filter`. Returns `(items, total_available)`.
    async fn fetch_catalog(
        &self,
        filter: &CatalogFilter,
        limit: usize,
        offset: usize,
    ) -> anyhow::Result<(Vec<RemoteManga>, usize)>;

    /// Fetch items for a Discovery shelf. Sources without custom shelves default to `fetch_catalog`.
    async fn fetch_discovery(
        &self,
        section: DiscoverySectionKind,
        limit: usize,
    ) -> anyhow::Result<Vec<RemoteManga>> {
        let filter = match section {
            DiscoverySectionKind::MostPopular => CatalogFilter {
                sort: CatalogSort::Popular,
                ..Default::default()
            },
            DiscoverySectionKind::MostFollowsNew => CatalogFilter {
                sort: CatalogSort::NewFollows,
                ..Default::default()
            },
            DiscoverySectionKind::TopRated => CatalogFilter {
                sort: CatalogSort::TopRated,
                ..Default::default()
            },
            DiscoverySectionKind::ManhwaSpotlight => CatalogFilter {
                sort: CatalogSort::Popular,
                origin_lang: OriginLangFilter::Manhwa,
                query: None,
            },
            DiscoverySectionKind::LatestUpdatesHot | DiscoverySectionKind::LatestUpdatesNew => {
                CatalogFilter {
                    sort: CatalogSort::Latest,
                    ..Default::default()
                }
            }
            DiscoverySectionKind::ContinueReading => return Ok(Vec::new()),
        };
        let (items, _) = self.fetch_catalog(&filter, limit, 0).await?;
        Ok(items)
    }

    /// Retrieve full manga detail including metadata and chapters.
    async fn get_manga_details(&self, manga_id: &str) -> anyhow::Result<MangaDetail>;

    /// Retrieve chapters list for a given manga ID and preferred language code.
    async fn fetch_chapters(
        &self,
        manga_id: &str,
        preferred_lang: &str,
    ) -> anyhow::Result<Vec<ChapterItem>>;

    /// Retrieve ordered page image sources (URL + optional headers) for a chapter.
    async fn fetch_page_urls(&self, chapter_id: &str) -> anyhow::Result<Vec<PageSource>>;
}

/// Builds a concrete `MangaSource` instance from a persisted `CustomSourceConfig`.
pub fn build_source_from_config(
    config: &CustomSourceConfig,
) -> anyhow::Result<Arc<dyn MangaSource>> {
    match config.kind {
        SourceKind::MangaDex => Ok(Arc::new(MangaDexProvider::new())),
        SourceKind::Suwayomi => Ok(Arc::new(SuwayomiSource::new(config)?)),
        SourceKind::Opds => Ok(Arc::new(OpdsSource::new(config)?)),
        SourceKind::JsonManifest => Ok(Arc::new(JsonManifestSource::new(config)?)),
        SourceKind::HtmlTemplate => Ok(Arc::new(HtmlTemplateSource::new(config)?)),
    }
}

/// Validates credentials for control characters and required fields.
pub fn validate_source_auth(auth: &SourceAuth) -> Result<(), String> {
    match auth {
        SourceAuth::None => Ok(()),
        SourceAuth::Basic { username, password } => {
            if username.trim().is_empty() {
                return Err("Username is required for Basic auth".to_string());
            }
            if username.chars().any(char::is_control) || password.chars().any(char::is_control) {
                return Err("Credentials cannot contain control characters".to_string());
            }
            Ok(())
        }
        SourceAuth::Bearer { token } => {
            let tok = token.trim();
            if tok.is_empty() {
                return Err("Bearer token cannot be empty".to_string());
            }
            if tok.chars().any(char::is_control) {
                return Err("Bearer token contains invalid control characters".to_string());
            }
            Ok(())
        }
        SourceAuth::ApiKey { header_name, value } => {
            let hdr = header_name.trim();
            let val = value.trim();
            if hdr.is_empty() || val.is_empty() {
                return Err("Both header name and API key value are required".to_string());
            }
            if hdr
                .chars()
                .any(|c| c.is_control() || c == ':' || c.is_whitespace())
            {
                return Err("Invalid HTTP header name for API key".to_string());
            }
            if val.chars().any(char::is_control) {
                return Err("API key contains invalid control characters".to_string());
            }
            Ok(())
        }
    }
}

/// Generates a URL-safe, unique slug ID that never collides with `"mangadex"`.
pub fn generate_source_slug(name: &str, existing: &[CustomSourceConfig]) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    let base = if trimmed.is_empty() || trimmed == PRIMARY_SOURCE_ID {
        "custom-source"
    } else {
        trimmed
    };

    let used: std::collections::HashSet<&str> = existing.iter().map(|s| s.id.as_str()).collect();
    if !used.contains(base) && base != PRIMARY_SOURCE_ID {
        return base.to_string();
    }
    for n in 2..=1000 {
        let candidate = format!("{base}-{n}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(1001);
    format!("{base}-{ts}")
}

/// Validates and builds a normalized `CustomSourceConfig` shared across GUI forms and IPC.
#[allow(clippy::too_many_arguments)]
pub fn build_validated_custom_config(
    explicit_id: Option<&str>,
    name: &str,
    kind: SourceKind,
    base_url: &str,
    auth: Option<SourceAuth>,
    manifest_json: Option<&str>,
    editing_existing: Option<&CustomSourceConfig>,
    existing_sources: &[CustomSourceConfig],
) -> Result<CustomSourceConfig, String> {
    let trimmed_name = name.trim();
    if trimmed_name.is_empty() {
        return Err("Source name is required".to_string());
    }
    if kind == SourceKind::MangaDex {
        return Err("MangaDex is already configured as the built-in primary source".to_string());
    }

    let normalized_url = validate_source_url(base_url).map_err(|e| e.to_string())?;
    let resolved_auth = match auth {
        Some(a) => a,
        None => editing_existing
            .map(|ex| ex.auth.clone())
            .unwrap_or(SourceAuth::None),
    };
    validate_source_auth(&resolved_auth)?;

    let validated_manifest = match kind {
        SourceKind::JsonManifest => {
            let trimmed = manifest_json
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "JSON manifest definition is required".to_string())?;
            let _ = json_manifest::parse_and_validate_manifest(trimmed)
                .map_err(|e| e.to_string())?;
            Some(trimmed.to_string())
        }
        SourceKind::HtmlTemplate => {
            let trimmed = manifest_json
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(r#"{"preset":"WordPressMadara"}"#);
            let _ = html_template::parse_html_template_config(Some(trimmed))
                .map_err(|e| e.to_string())?;
            Some(trimmed.to_string())
        }
        SourceKind::Suwayomi | SourceKind::Opds | SourceKind::MangaDex => None,
    };

    let target_id = if let Some(ex) = editing_existing {
        ex.id.clone()
    } else if let Some(raw_id) = explicit_id.map(str::trim).filter(|s| !s.is_empty()) {
        if raw_id.eq_ignore_ascii_case(PRIMARY_SOURCE_ID) {
            return Err("Custom source ID cannot overwrite 'mangadex'".to_string());
        }
        raw_id.to_string()
    } else {
        generate_source_slug(trimmed_name, existing_sources)
    };

    if target_id == PRIMARY_SOURCE_ID {
        return Err("Custom source ID cannot overwrite 'mangadex'".to_string());
    }

    Ok(CustomSourceConfig {
        id: target_id,
        name: trimmed_name.to_string(),
        kind,
        base_url: normalized_url,
        auth: resolved_auth,
        manifest_json: validated_manifest,
        enabled: editing_existing.map(|e| e.enabled).unwrap_or(true),
    })
}

/// Thread-safe registry holding active `MangaSource` implementations with MangaDex pinned primary.
#[derive(Clone)]
pub struct SourceRegistry {
    sources: HashMap<String, Arc<dyn MangaSource>>,
    order: Vec<String>,
    mangadex: Arc<MangaDexProvider>,
}

impl SourceRegistry {
    /// Creates a new `SourceRegistry` pre-populated with MangaDex pinned as primary.
    pub fn new() -> Self {
        Self::with_mangadex(Arc::new(MangaDexProvider::new()))
    }

    /// Creates a `SourceRegistry` sharing an existing `MangaDexProvider` instance.
    pub fn with_mangadex(mangadex: Arc<MangaDexProvider>) -> Self {
        let mut sources: HashMap<String, Arc<dyn MangaSource>> = HashMap::new();
        sources.insert(PRIMARY_SOURCE_ID.to_string(), mangadex.clone());
        Self {
            sources,
            order: vec![PRIMARY_SOURCE_ID.to_string()],
            mangadex,
        }
    }

    /// Returns the pinned primary source ID (`"mangadex"`).
    pub fn default_source_id(&self) -> &'static str {
        PRIMARY_SOURCE_ID
    }

    /// Returns the shared `MangaDexProvider`.
    pub fn mangadex(&self) -> Arc<MangaDexProvider> {
        self.mangadex.clone()
    }

    /// Registers a source. MangaDex remains pinned at index 0 and cannot be overwritten by non-primary sources.
    pub fn register(&mut self, source: Arc<dyn MangaSource>) {
        let id = source.id().to_string();
        if id == PRIMARY_SOURCE_ID {
            if !source.is_primary() {
                return;
            }
            self.sources.insert(id, source);
            return;
        }
        if !self.sources.contains_key(&id) {
            self.order.push(id.clone());
        }
        self.sources.insert(id, source);
    }

    /// Rebuilds custom sources from database configs while keeping MangaDex pinned first.
    /// Returns any non-fatal warning strings for invalid custom configs.
    pub fn reload_custom_sources(&mut self, configs: &[CustomSourceConfig]) -> Vec<String> {
        let mut warnings = Vec::new();
        self.sources.clear();
        self.order.clear();

        self.sources
            .insert(PRIMARY_SOURCE_ID.to_string(), self.mangadex.clone());
        self.order.push(PRIMARY_SOURCE_ID.to_string());

        for cfg in configs {
            if !cfg.enabled || cfg.id == PRIMARY_SOURCE_ID || cfg.kind == SourceKind::MangaDex {
                continue;
            }
            match build_source_from_config(cfg) {
                Ok(src) => self.register(src),
                Err(err) => warnings.push(format!("Source '{}' skipped: {}", cfg.name, err)),
            }
        }
        warnings
    }

    /// Retrieves a source by ID if registered and enabled.
    pub fn get(&self, source_id: &str) -> Option<Arc<dyn MangaSource>> {
        self.sources.get(source_id).cloned()
    }

    /// Resolves a source by ID or returns a clear user-facing error if removed/disabled.
    pub fn resolve_or_err(&self, source_id: &str) -> anyhow::Result<Arc<dyn MangaSource>> {
        let effective_id = if source_id.trim().is_empty() {
            PRIMARY_SOURCE_ID
        } else {
            source_id.trim()
        };
        self.sources.get(effective_id).cloned().ok_or_else(|| {
            anyhow::anyhow!(
                "Source '{effective_id}' was removed or disabled. Re-enable it in Settings > Sources."
            )
        })
    }

    /// Retrieves the primary source (MangaDex).
    pub fn default_source(&self) -> Arc<dyn MangaSource> {
        self.sources
            .get(PRIMARY_SOURCE_ID)
            .cloned()
            .unwrap_or_else(|| self.mangadex.clone())
    }

    /// Lists active source IDs with MangaDex pinned first.
    pub fn list_sources(&self) -> Vec<String> {
        self.order.clone()
    }

    /// Lists UI-ready summaries with MangaDex pinned first.
    pub fn list_summaries(&self) -> Vec<SourceSummary> {
        self.order
            .iter()
            .filter_map(|id| self.sources.get(id))
            .map(|src| SourceSummary {
                id: src.id().to_string(),
                name: src.name().to_string(),
                kind: src.kind(),
                is_primary: src.is_primary(),
                capabilities: src.capabilities(),
            })
            .collect()
    }
}

impl Default for SourceRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Convenience factory returning the primary `MangaSource` (MangaDex).
pub fn default_source() -> Arc<dyn MangaSource> {
    Arc::new(MangaDexProvider::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_source_url_rules() {
        assert_eq!(
            validate_source_url("https://komga.example.com/opds/v1.2/catalog/").unwrap(),
            "https://komga.example.com/opds/v1.2/catalog"
        );
        assert_eq!(
            validate_source_url("  http://localhost:4567/ ").unwrap(),
            "http://localhost:4567"
        );

        assert!(validate_source_url("").is_err());
        assert!(validate_source_url("file:///C:/manga").is_err());
        assert!(validate_source_url("javascript:alert(1)").is_err());
        assert!(validate_source_url("ftp://example.com").is_err());
        assert!(validate_source_url("https://example.com/bad\nline").is_err());
        assert!(validate_source_url("https://").is_err());
    }

    #[test]
    fn test_auth_debug_and_sanitize_error_never_leak_credentials() {
        let basic = SourceAuth::Basic {
            username: "reader".to_string(),
            password: "super-secret-password".to_string(),
        };
        let debug_str = format!("{basic:?}");
        assert!(!debug_str.contains("super-secret-password"));
        assert!(debug_str.contains("***"));

        let bearer = SourceAuth::Bearer {
            token: "tok_live_987654".to_string(),
        };
        let sanitized = sanitize_error_text("HTTP 401 with token tok_live_987654 rejected", &bearer);
        assert!(!sanitized.contains("tok_live_987654"));
        assert!(sanitized.contains("***"));

        let api_key = SourceAuth::ApiKey {
            header_name: "X-API-Key".to_string(),
            value: "key-abc-123".to_string(),
        };
        let sanitized_key = sanitize_error_text("Header value key-abc-123 failed", &api_key);
        assert!(!sanitized_key.contains("key-abc-123"));
        assert!(sanitized_key.contains("***"));
    }

    #[test]
    fn test_source_registry_keeps_mangadex_primary_and_handles_disabled_sources() {
        let mut registry = SourceRegistry::new();
        assert_eq!(registry.default_source_id(), "mangadex");
        assert!(registry.default_source().is_primary());

        let cfg = CustomSourceConfig {
            id: "suwayomi-home".to_string(),
            name: "Home Suwayomi".to_string(),
            kind: SourceKind::Suwayomi,
            base_url: "http://127.0.0.1:4567".to_string(),
            auth: SourceAuth::None,
            manifest_json: None,
            enabled: true,
        };
        let warnings = registry.reload_custom_sources(std::slice::from_ref(&cfg));
        assert!(warnings.is_empty());

        let summaries = registry.list_summaries();
        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].id, "mangadex");
        assert!(summaries[0].is_primary);
        assert_eq!(summaries[1].id, "suwayomi-home");
        assert!(!summaries[1].is_primary);

        // Disabling removes custom source cleanly while MangaDex stays pinned
        let mut disabled = cfg;
        disabled.enabled = false;
        registry.reload_custom_sources(&[disabled]);
        assert_eq!(registry.list_summaries().len(), 1);
        assert_eq!(registry.list_summaries()[0].id, "mangadex");

        let err = registry.resolve_or_err("suwayomi-home").err().unwrap();
        assert!(err.to_string().contains("removed or disabled"));
    }

    #[test]
    fn test_same_origin_blocks_cross_origin_auth_headers() {
        let headers = vec![
            ("Authorization".to_string(), "Bearer secret".to_string()),
            ("X-API-Key".to_string(), "key-123".to_string()),
        ];

        assert!(same_origin(
            "https://komga.example.com/opds",
            "https://komga.example.com:443/api/cover.jpg"
        ));
        assert!(same_origin(
            "http://127.0.0.1:4567/api",
            "http://127.0.0.1:4567/images/1.jpg"
        ));

        // Different host, port, or scheme must fail same-origin check
        assert!(!same_origin(
            "https://komga.example.com",
            "https://cdn.other.com/cover.jpg"
        ));
        assert!(!same_origin(
            "https://komga.example.com",
            "http://komga.example.com/cover.jpg"
        ));
        assert!(!same_origin(
            "http://127.0.0.1:4567",
            "http://127.0.0.1:8080/cover.jpg"
        ));

        assert_eq!(
            filter_headers_for_url(
                "https://komga.example.com",
                "https://komga.example.com/img/1.jpg",
                &headers
            )
            .len(),
            2
        );
        assert!(filter_headers_for_url(
            "https://komga.example.com",
            "https://evil-cdn.example.net/img/1.jpg",
            &headers
        )
        .is_empty());
    }

    #[test]
    fn test_cover_cache_path_neutralizes_traversal_and_separates_sources() {
        let cache_dir = Path::new("/tmp/covers");

        // Primary MangaDex keeps clean backwards-compatible filename
        let md = cover_cache_path(cache_dir, PRIMARY_SOURCE_ID, "abc-123");
        assert_eq!(md, cache_dir.join("abc-123.jpg"));

        // Non-primary source is namespaced separately from MangaDex and other sources
        let suw = cover_cache_path(cache_dir, "suwayomi-home", "1");
        let opds = cover_cache_path(cache_dir, "opds-1", "1");
        assert_eq!(suw, cache_dir.join("suwayomi-home_1.jpg"));
        assert_eq!(opds, cache_dir.join("opds-1_1.jpg"));
        assert_ne!(suw, opds);
        assert_ne!(suw, cover_cache_path(cache_dir, PRIMARY_SOURCE_ID, "1"));

        // Path traversal characters are neutralized and file stays strictly under cache_dir
        let traversal = cover_cache_path(cache_dir, "../evil", "../../etc/passwd");
        assert_eq!(traversal.parent(), Some(cache_dir));
        let file_name = traversal.file_name().unwrap().to_string_lossy();
        assert!(!file_name.contains('/'));
        assert!(!file_name.contains('\\'));
        assert!(!file_name.contains(".."));
    }
}
