pub mod json_manifest;
pub mod mangadex;
pub mod opds;
pub mod suwayomi;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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

/// Downloads and caches a cover thumbnail image locally using optional per-source headers.
pub async fn download_image_to_cache(
    client: &reqwest::Client,
    cache_key: &str,
    image_url: &str,
    headers: &[(String, String)],
    cache_dir: &Path,
) -> anyhow::Result<PathBuf> {
    let safe_key: String = cache_key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let file_path = cache_dir.join(format!("{safe_key}.jpg"));

    if file_path.is_file() {
        if let Ok(meta) = tokio::fs::metadata(&file_path).await {
            if meta.len() > 0 {
                return Ok(file_path);
            }
        }
    }

    if image_url.trim().is_empty() {
        anyhow::bail!("Cannot cache empty cover URL for '{cache_key}'");
    }

    let validated = validate_source_url(image_url)
        .or_else(|_| resolve_relative_url(image_url, image_url))?;
    let req = apply_headers(client.get(&validated), headers);
    let resp = req
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| anyhow::anyhow!("Cover download failed: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        anyhow::bail!("Cover download returned HTTP {}", status.as_u16());
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| anyhow::anyhow!("Failed reading cover bytes: {e}"))?;
    if bytes.is_empty() {
        anyhow::bail!("Cover image response was empty");
    }

    if let Some(parent) = file_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&file_path, &bytes).await?;
    Ok(file_path)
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

    /// Optional HTTP headers needed to fetch covers or page images from this source.
    fn image_headers(&self) -> Vec<(String, String)> {
        Vec::new()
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
    }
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
}
