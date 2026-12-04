//! Declarative JSON Manifest Source Connector
//!
//! Allows power users to paste or import a lightweight JSON descriptor defining
//! endpoints and dot-path field selectors for custom JSON manga catalogs.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::{
    apply_headers, filter_headers_for_url, read_bounded_text, resolve_relative_url,
    same_origin_redirect_policy, sanitize_error_text, validate_source_url, MangaSource,
    MAX_CHAPTER_PAGES, MAX_FEED_RESPONSE_BYTES,
};
use crate::types::{
    CatalogFilter, CatalogSort, ChapterItem, CustomSourceConfig, MangaDetail, MangaItem,
    PageSource, RemoteManga, SourceAuth, SourceCapabilities, SourceKind,
};

const USER_AGENT: &str = "Solstice/0.3 (github.com/Caly-sys/Solstice)";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const ITEM_CACHE_CAPACITY: usize = 512;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JsonSourceEndpoints {
    #[serde(default)]
    pub popular: Option<String>,
    #[serde(default)]
    pub latest: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub chapters: Option<String>,
    #[serde(default)]
    pub pages: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonSourceSelectors {
    #[serde(default)]
    pub items_path: Option<String>,
    #[serde(default)]
    pub total_path: Option<String>,
    #[serde(default = "default_id_path")]
    pub id_path: String,
    #[serde(default = "default_title_path")]
    pub title_path: String,
    #[serde(default)]
    pub cover_path: Option<String>,
    #[serde(default)]
    pub description_path: Option<String>,
    #[serde(default)]
    pub status_path: Option<String>,
    #[serde(default)]
    pub chapter_items_path: Option<String>,
    #[serde(default = "default_id_path")]
    pub chapter_id_path: String,
    #[serde(default = "default_chapter_num_path")]
    pub chapter_number_path: String,
    #[serde(default)]
    pub chapter_title_path: Option<String>,
    #[serde(default)]
    pub pages_path: Option<String>,
    #[serde(default)]
    pub page_url_path: Option<String>,
}

fn default_id_path() -> String {
    "id".to_string()
}

fn default_title_path() -> String {
    "title".to_string()
}

fn default_chapter_num_path() -> String {
    "chapter".to_string()
}

impl Default for JsonSourceSelectors {
    fn default() -> Self {
        Self {
            items_path: None,
            total_path: None,
            id_path: default_id_path(),
            title_path: default_title_path(),
            cover_path: Some("cover".to_string()),
            description_path: Some("description".to_string()),
            status_path: Some("status".to_string()),
            chapter_items_path: None,
            chapter_id_path: default_id_path(),
            chapter_number_path: default_chapter_num_path(),
            chapter_title_path: Some("title".to_string()),
            pages_path: None,
            page_url_path: Some("url".to_string()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonSourceManifest {
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    pub endpoints: JsonSourceEndpoints,
    #[serde(default)]
    pub selectors: JsonSourceSelectors,
}

/// Validates and parses a user-supplied JSON manifest string.
pub fn parse_and_validate_manifest(raw_json: &str) -> Result<JsonSourceManifest> {
    let manifest: JsonSourceManifest = serde_json::from_str(raw_json)
        .map_err(|e| anyhow::anyhow!("Invalid JSON manifest: {e}"))?;

    if manifest.name.trim().is_empty() {
        anyhow::bail!("JSON manifest 'name' cannot be empty");
    }
    let normalized_base = validate_source_url(&manifest.base_url)?;

    let has_catalog_endpoint = manifest
        .endpoints
        .popular
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || manifest
            .endpoints
            .latest
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        || manifest
            .endpoints
            .search
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());

    if !has_catalog_endpoint {
        anyhow::bail!(
            "JSON manifest must define at least one of endpoints.popular, endpoints.latest, or endpoints.search"
        );
    }

    for (label, maybe_tmpl) in [
        ("popular", manifest.endpoints.popular.as_deref()),
        ("latest", manifest.endpoints.latest.as_deref()),
        ("search", manifest.endpoints.search.as_deref()),
        ("chapters", manifest.endpoints.chapters.as_deref()),
        ("pages", manifest.endpoints.pages.as_deref()),
    ] {
        if let Some(tmpl) = maybe_tmpl.map(str::trim).filter(|s| !s.is_empty()) {
            if tmpl.chars().any(char::is_control) {
                anyhow::bail!("Manifest endpoint '{label}' contains control characters");
            }
            if tmpl.contains("://")
                && !tmpl.starts_with("http://")
                && !tmpl.starts_with("https://")
            {
                anyhow::bail!("Manifest endpoint '{label}' must use http:// or https://");
            }
            if !tmpl.contains('{') {
                let _ = resolve_relative_url(&normalized_base, tmpl)?;
            }
        }
    }

    Ok(JsonSourceManifest {
        base_url: normalized_base,
        ..manifest
    })
}

/// Extracts a nested JSON value using a dot-separated path (e.g. `"data.items"` or `"images.0.url"`).
pub fn extract_dot_path<'a>(
    val: &'a serde_json::Value,
    path: &str,
) -> Option<&'a serde_json::Value> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Some(val);
    }
    let mut cur = val;
    for seg in trimmed.split('.') {
        if seg.is_empty() {
            continue;
        }
        if let Some(obj) = cur.as_object() {
            cur = obj.get(seg)?;
        } else {
            let arr = cur.as_array()?;
            let idx: usize = seg.parse().ok()?;
            cur = arr.get(idx)?;
        }
    }
    Some(cur)
}

fn value_as_string(val: &serde_json::Value) -> Option<String> {
    match val {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Expands template variables (`{query}`, `{page}`, `{offset}`, `{limit}`, `{manga_id}`, `{chapter_id}`, `{id}`)
/// and joins relative endpoints onto `base_url`.
pub fn expand_template(base_url: &str, template: &str, vars: &[(&str, &str)]) -> Result<String> {
    let mut expanded = template.trim().to_string();
    for (key, val) in vars {
        let placeholder = format!("{{{key}}}");
        let replacement = if *key == "query" {
            percent_encode(val)
        } else {
            val.to_string()
        };
        expanded = expanded.replace(&placeholder, &replacement);
    }
    resolve_relative_url(base_url, &expanded)
}

pub struct JsonManifestSource {
    id: String,
    name: String,
    manifest: JsonSourceManifest,
    auth: SourceAuth,
    client: reqwest::Client,
    item_cache: Mutex<lru::LruCache<String, RemoteManga>>,
}

impl JsonManifestSource {
    pub fn new(config: &CustomSourceConfig) -> Result<Self> {
        let raw_manifest = config
            .manifest_json
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("JSON Manifest source requires manifest_json"))?;

        let mut manifest = parse_and_validate_manifest(raw_manifest)?;
        if !config.base_url.trim().is_empty() {
            manifest.base_url = validate_source_url(&config.base_url)?;
        }
        let name = if config.name.trim().is_empty() {
            manifest.name.clone()
        } else {
            config.name.trim().to_string()
        };

        let mut builder = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(REQUEST_TIMEOUT);
        if !matches!(config.auth, SourceAuth::None) || !manifest.headers.is_empty() {
            builder = builder.redirect(same_origin_redirect_policy());
        }
        let client = builder.build().unwrap_or_else(|_| reqwest::Client::new());

        let cap = NonZeroUsize::new(ITEM_CACHE_CAPACITY).expect("non-zero cache capacity");

        Ok(Self {
            id: config.id.clone(),
            name,
            manifest,
            auth: config.auth.clone(),
            client,
            item_cache: Mutex::new(lru::LruCache::new(cap)),
        })
    }

    fn cache_items(&self, items: &[RemoteManga]) {
        if let Ok(mut cache) = self.item_cache.lock() {
            for item in items {
                cache.put(item.id.clone(), item.clone());
            }
        }
    }

    fn is_unpaginated_catalog(&self) -> bool {
        let tmpl = self
            .manifest
            .endpoints
            .popular
            .as_deref()
            .or(self.manifest.endpoints.latest.as_deref());
        tmpl.is_some_and(|t| !t.contains("{page}") && !t.contains("{offset}"))
    }

    fn get_cached_item(&self, manga_id: &str) -> Option<RemoteManga> {
        self.item_cache
            .lock()
            .ok()
            .and_then(|mut cache| cache.get(manga_id).cloned())
    }

    pub fn chapters_url(&self, manga_id: &str) -> Result<String> {
        let tmpl = self
            .manifest
            .endpoints
            .chapters
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("Manifest does not define endpoints.chapters"))?;
        expand_template(
            &self.manifest.base_url,
            tmpl,
            &[("manga_id", manga_id), ("id", manga_id)],
        )
    }

    pub fn pages_url(&self, chapter_id: &str) -> Result<String> {
        let tmpl = self
            .manifest
            .endpoints
            .pages
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("Manifest does not define endpoints.pages"))?;
        expand_template(
            &self.manifest.base_url,
            tmpl,
            &[("chapter_id", chapter_id), ("id", chapter_id)],
        )
    }

    fn merged_headers(&self) -> Vec<(String, String)> {
        let mut headers = self.auth.auth_headers();
        for (k, v) in &self.manifest.headers {
            headers.push((k.clone(), v.clone()));
        }
        headers
    }

    async fn get_json(&self, url: &str) -> Result<serde_json::Value> {
        let merged = self.merged_headers();
        let safe_headers = filter_headers_for_url(&self.manifest.base_url, url, &merged);
        let req = apply_headers(self.client.get(url), &safe_headers);
        let resp = req.send().await.map_err(|e| {
            anyhow::anyhow!(
                "JSON source request failed: {}",
                sanitize_error_text(&e.to_string(), &self.auth)
            )
        })?;
        let status = resp.status();
        if !status.is_success() {
            let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                .await
                .unwrap_or_default();
            anyhow::bail!(
                "JSON source HTTP {}: {}",
                status.as_u16(),
                sanitize_error_text(&body, &self.auth)
                    .chars()
                    .take(240)
                    .collect::<String>()
            );
        }
        let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "JSON source response read failed: {}",
                    sanitize_error_text(&e.to_string(), &self.auth)
                )
            })?;
        serde_json::from_str(&body)
            .map_err(|e| anyhow::anyhow!("Failed parsing JSON source response: {e}"))
    }

    pub fn parse_catalog_value(
        &self,
        val: &serde_json::Value,
    ) -> Result<(Vec<RemoteManga>, usize)> {
        let items_val = match self.manifest.selectors.items_path.as_deref() {
            Some(path) if !path.trim().is_empty() => extract_dot_path(val, path)
                .ok_or_else(|| anyhow::anyhow!("Manifest items_path '{path}' not found"))?,
            _ => val,
        };
        let arr = items_val
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Expected JSON array for catalog items"))?;

        let mut items = Vec::with_capacity(arr.len());
        for entry in arr {
            let id = extract_dot_path(entry, &self.manifest.selectors.id_path)
                .and_then(value_as_string)
                .unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let title = extract_dot_path(entry, &self.manifest.selectors.title_path)
                .and_then(value_as_string)
                .unwrap_or_else(|| id.clone());
            let cover_url = self
                .manifest
                .selectors
                .cover_path
                .as_deref()
                .and_then(|p| extract_dot_path(entry, p))
                .and_then(value_as_string)
                .and_then(|raw| resolve_relative_url(&self.manifest.base_url, &raw).ok())
                .unwrap_or_default();
            let description = self
                .manifest
                .selectors
                .description_path
                .as_deref()
                .and_then(|p| extract_dot_path(entry, p))
                .and_then(value_as_string)
                .unwrap_or_default();
            let status = self
                .manifest
                .selectors
                .status_path
                .as_deref()
                .and_then(|p| extract_dot_path(entry, p))
                .and_then(value_as_string)
                .unwrap_or_else(|| "unknown".to_string());

            items.push(MangaItem {
                id,
                source: self.id.clone(),
                title,
                cover_url,
                description,
                status,
                tags: Vec::new(),
                author: None,
                latest_chapter: None,
                updated_at: None,
                in_library: false,
            });
        }

        let total = self
            .manifest
            .selectors
            .total_path
            .as_deref()
            .and_then(|p| extract_dot_path(val, p))
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(items.len());

        Ok((items, total))
    }

    pub fn parse_chapters_value(
        &self,
        val: &serde_json::Value,
        manga_id: &str,
    ) -> Result<Vec<ChapterItem>> {
        let ch_val = match self.manifest.selectors.chapter_items_path.as_deref() {
            Some(path) if !path.trim().is_empty() => extract_dot_path(val, path)
                .ok_or_else(|| anyhow::anyhow!("Manifest chapter_items_path '{path}' not found"))?,
            _ => val,
        };
        let arr = ch_val
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Expected JSON array for chapters"))?;

        let mut chapters = Vec::with_capacity(arr.len());
        for entry in arr {
            let id = extract_dot_path(entry, &self.manifest.selectors.chapter_id_path)
                .and_then(value_as_string)
                .unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let chapter_number =
                extract_dot_path(entry, &self.manifest.selectors.chapter_number_path)
                    .and_then(value_as_string)
                    .unwrap_or_else(|| "0".to_string());
            let title = self
                .manifest
                .selectors
                .chapter_title_path
                .as_deref()
                .and_then(|p| extract_dot_path(entry, p))
                .and_then(value_as_string)
                .unwrap_or_else(|| format!("Chapter {chapter_number}"));

            chapters.push(ChapterItem {
                id,
                manga_id: manga_id.to_string(),
                source_id: self.id.clone(),
                chapter_number,
                title,
                language: "en".to_string(),
                publish_date: String::new(),
                downloaded: false,
                read: false,
                external_url: None,
            });
        }
        Ok(chapters)
    }

    pub fn parse_pages_value(&self, val: &serde_json::Value) -> Result<Vec<PageSource>> {
        let pages_val = match self.manifest.selectors.pages_path.as_deref() {
            Some(path) if !path.trim().is_empty() => extract_dot_path(val, path)
                .ok_or_else(|| anyhow::anyhow!("Manifest pages_path '{path}' not found"))?,
            _ => val,
        };
        let arr = pages_val
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Expected JSON array for pages"))?;

        let headers = self.merged_headers();
        let cap = arr.len().min(MAX_CHAPTER_PAGES);
        let mut pages = Vec::with_capacity(cap);
        for entry in arr.iter().take(MAX_CHAPTER_PAGES) {
            let raw_url = if let Some(s) = entry.as_str() {
                Some(s.to_string())
            } else {
                self.manifest
                    .selectors
                    .page_url_path
                    .as_deref()
                    .and_then(|p| extract_dot_path(entry, p))
                    .and_then(value_as_string)
            };
            if let Some(raw) = raw_url {
                if let Ok(resolved) = resolve_relative_url(&self.manifest.base_url, &raw) {
                    let page_headers =
                        filter_headers_for_url(&self.manifest.base_url, &resolved, &headers);
                    pages.push(PageSource::with_headers(resolved, page_headers));
                }
            }
        }
        Ok(pages)
    }
}

#[async_trait::async_trait]
impl MangaSource for JsonManifestSource {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> SourceKind {
        SourceKind::JsonManifest
    }

    fn capabilities(&self) -> SourceCapabilities {
        SourceCapabilities {
            supports_discovery_shelves: false,
            supports_hot_toggle: false,
            supports_language_filter: false,
            supports_origin_filter: false,
            supports_search: self
                .manifest
                .endpoints
                .search
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
                || self.is_unpaginated_catalog(),
            supports_pagination: true,
        }
    }

    fn origin_url(&self) -> Option<&str> {
        Some(&self.manifest.base_url)
    }

    fn image_headers(&self) -> Vec<(String, String)> {
        self.merged_headers()
    }

    async fn test_connection(&self) -> Result<String> {
        let tmpl = self
            .manifest
            .endpoints
            .popular
            .as_deref()
            .or(self.manifest.endpoints.latest.as_deref())
            .or(self.manifest.endpoints.search.as_deref())
            .ok_or_else(|| anyhow::anyhow!("No testable catalog endpoint in manifest"))?;
        let url = expand_template(
            &self.manifest.base_url,
            tmpl,
            &[("page", "1"), ("offset", "0"), ("limit", "5"), ("query", "")],
        )?;
        let val = self.get_json(&url).await?;
        let (items, _) = self.parse_catalog_value(&val)?;
        Ok(format!(
            "Connected to {} ({} items)",
            self.name,
            items.len()
        ))
    }

    async fn fetch_catalog(
        &self,
        filter: &CatalogFilter,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<RemoteManga>, usize)> {
        let query = filter.query.as_deref().map(str::trim).unwrap_or("");
        let tmpl = if !query.is_empty() {
            self.manifest
                .endpoints
                .search
                .as_deref()
                .or(self.manifest.endpoints.popular.as_deref())
        } else if filter.sort == CatalogSort::Latest {
            self.manifest
                .endpoints
                .latest
                .as_deref()
                .or(self.manifest.endpoints.popular.as_deref())
        } else {
            self.manifest
                .endpoints
                .popular
                .as_deref()
                .or(self.manifest.endpoints.latest.as_deref())
        }
        .ok_or_else(|| anyhow::anyhow!("Manifest has no matching endpoint"))?;

        let tmpl_unpaginated = !tmpl.contains("{page}") && !tmpl.contains("{offset}");
        let page = (offset / limit.max(1)) + 1;
        let url = expand_template(
            &self.manifest.base_url,
            tmpl,
            &[
                ("query", query),
                ("page", &page.to_string()),
                ("offset", &offset.to_string()),
                ("limit", &limit.to_string()),
            ],
        )?;
        let val = self.get_json(&url).await?;
        let (mut items, mut total) = self.parse_catalog_value(&val)?;
        self.cache_items(&items);
        if tmpl_unpaginated {
            if !query.is_empty() && self.manifest.endpoints.search.is_none() {
                let q_lower = query.to_ascii_lowercase();
                items.retain(|m| m.title.to_ascii_lowercase().contains(&q_lower));
                total = items.len();
            } else if total == items.len() {
                total = items.len();
            }
            items = items.into_iter().skip(offset).take(limit.max(1)).collect();
        }
        Ok((items, total))
    }

    async fn get_manga_details(&self, manga_id: &str) -> Result<MangaDetail> {
        let item = if let Some(cached) = self.get_cached_item(manga_id) {
            cached
        } else {
            let (items, _) = self
                .fetch_catalog(&CatalogFilter::default(), 48, 0)
                .await
                .unwrap_or_default();
            items
                .into_iter()
                .find(|m| m.id == manga_id)
                .unwrap_or_else(|| MangaItem {
                    id: manga_id.to_string(),
                    source: self.id.clone(),
                    title: format!("Series {manga_id}"),
                    cover_url: String::new(),
                    description: String::new(),
                    status: "unknown".to_string(),
                    tags: Vec::new(),
                    author: None,
                    latest_chapter: None,
                    updated_at: None,
                    in_library: false,
                })
        };
        let chapters = self.fetch_chapters(manga_id, "").await?;
        Ok(MangaDetail { item, chapters })
    }

    async fn fetch_chapters(
        &self,
        manga_id: &str,
        _preferred_lang: &str,
    ) -> Result<Vec<ChapterItem>> {
        let url = self.chapters_url(manga_id)?;
        let val = self.get_json(&url).await?;
        self.parse_chapters_value(&val, manga_id)
    }

    async fn fetch_page_urls(&self, chapter_id: &str) -> Result<Vec<PageSource>> {
        let url = self.pages_url(chapter_id)?;
        let val = self.get_json(&url).await?;
        self.parse_pages_value(&val)
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            b' ' => out.push_str("%20"),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_MANIFEST: &str = r#"{
        "name": "Custom JSON Source",
        "base_url": "https://api.example.com/",
        "endpoints": {
            "popular": "/v1/manga?sort=popular&page={page}",
            "latest": "/v1/manga?sort=latest&page={page}",
            "search": "/v1/manga?q={query}&page={page}",
            "chapters": "/v1/manga/{manga_id}/chapters",
            "pages": "/v1/chapters/{chapter_id}/pages"
        },
        "selectors": {
            "items_path": "data.items",
            "total_path": "data.total",
            "id_path": "id",
            "title_path": "meta.title",
            "cover_path": "meta.cover",
            "chapter_items_path": "chapters",
            "chapter_id_path": "id",
            "chapter_number_path": "num",
            "chapter_title_path": "name",
            "pages_path": "images",
            "page_url_path": "src"
        }
    }"#;

    #[test]
    fn test_manifest_validation_rejects_bad_urls_and_missing_endpoints() {
        assert!(parse_and_validate_manifest(SAMPLE_MANIFEST).is_ok());

        let bad_scheme = r#"{
            "name": "Bad",
            "base_url": "file:///etc/passwd",
            "endpoints": { "popular": "/items" }
        }"#;
        assert!(parse_and_validate_manifest(bad_scheme).is_err());

        let missing_endpoints = r#"{
            "name": "Empty",
            "base_url": "https://api.example.com",
            "endpoints": {}
        }"#;
        assert!(parse_and_validate_manifest(missing_endpoints).is_err());
    }

    #[test]
    fn test_dot_path_extraction_and_relative_url_joining() {
        let cfg = CustomSourceConfig {
            id: "json-1".to_string(),
            name: "Custom JSON".to_string(),
            kind: SourceKind::JsonManifest,
            base_url: "https://api.example.com".to_string(),
            auth: SourceAuth::None,
            manifest_json: Some(SAMPLE_MANIFEST.to_string()),
            enabled: true,
        };
        let source = JsonManifestSource::new(&cfg).unwrap();

        let catalog_json = serde_json::json!({
            "data": {
                "total": 100,
                "items": [
                    {
                        "id": "m-42",
                        "meta": {
                            "title": "Tower of God",
                            "cover": "/covers/42.jpg"
                        }
                    }
                ]
            }
        });
        let (items, total) = source.parse_catalog_value(&catalog_json).unwrap();
        assert_eq!(total, 100);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Tower of God");
        assert_eq!(items[0].cover_url, "https://api.example.com/covers/42.jpg");

        let pages_json = serde_json::json!({
            "images": [
                { "src": "/img/ch1/001.webp" },
                { "src": "https://cdn.example.com/002.webp" }
            ]
        });
        let pages = source.parse_pages_value(&pages_json).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].url, "https://api.example.com/img/ch1/001.webp");
        assert_eq!(pages[1].url, "https://cdn.example.com/002.webp");
    }

    #[test]
    fn test_chapters_and_pages_placeholder_expansion_including_id_alias() {
        let primary_cfg = CustomSourceConfig {
            id: "json-primary".to_string(),
            name: "Primary Placeholders".to_string(),
            kind: SourceKind::JsonManifest,
            base_url: "https://api.example.com".to_string(),
            auth: SourceAuth::None,
            manifest_json: Some(SAMPLE_MANIFEST.to_string()),
            enabled: true,
        };
        let primary_src = JsonManifestSource::new(&primary_cfg).unwrap();
        assert_eq!(
            primary_src.chapters_url("manga-99").unwrap(),
            "https://api.example.com/v1/manga/manga-99/chapters"
        );
        assert_eq!(
            primary_src.pages_url("ch-77").unwrap(),
            "https://api.example.com/v1/chapters/ch-77/pages"
        );

        let alias_manifest = r#"{
            "name": "Alias JSON Source",
            "base_url": "https://api.example.com",
            "endpoints": {
                "popular": "/v1/manga?page={page}",
                "chapters": "/v1/series/{id}/chapters",
                "pages": "/v1/chapter/{id}/images"
            }
        }"#;
        let alias_cfg = CustomSourceConfig {
            id: "json-alias".to_string(),
            name: "Alias Placeholders".to_string(),
            kind: SourceKind::JsonManifest,
            base_url: "https://api.example.com".to_string(),
            auth: SourceAuth::None,
            manifest_json: Some(alias_manifest.to_string()),
            enabled: true,
        };
        let alias_src = JsonManifestSource::new(&alias_cfg).unwrap();
        assert_eq!(
            alias_src.chapters_url("manga-99").unwrap(),
            "https://api.example.com/v1/series/manga-99/chapters"
        );
        assert_eq!(
            alias_src.pages_url("ch-77").unwrap(),
            "https://api.example.com/v1/chapter/ch-77/images"
        );
    }

    #[test]
    fn test_cross_origin_page_source_strips_auth_headers() {
        let cfg = CustomSourceConfig {
            id: "json-auth".to_string(),
            name: "Authed JSON".to_string(),
            kind: SourceKind::JsonManifest,
            base_url: "https://api.example.com".to_string(),
            auth: SourceAuth::Bearer {
                token: "super-secret-token".to_string(),
            },
            manifest_json: Some(SAMPLE_MANIFEST.to_string()),
            enabled: true,
        };
        let source = JsonManifestSource::new(&cfg).unwrap();
        assert_eq!(source.origin_url(), Some("https://api.example.com"));
        assert!(!source
            .image_headers_for_url("https://api.example.com/covers/42.jpg")
            .is_empty());
        assert!(source
            .image_headers_for_url("https://cdn.evil.com/covers/42.jpg")
            .is_empty());

        let pages_json = serde_json::json!({
            "images": [
                { "src": "/img/ch1/001.webp" },
                { "src": "https://cdn.other-domain.com/002.webp" }
            ]
        });
        let pages = source.parse_pages_value(&pages_json).unwrap();
        assert_eq!(pages.len(), 2);
        assert_eq!(
            pages[0].headers,
            vec![(
                "Authorization".to_string(),
                "Bearer super-secret-token".to_string()
            )]
        );
        assert!(pages[1].headers.is_empty());
    }

    #[tokio::test]
    async fn test_cached_page2_get_manga_details_resolves_real_metadata() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while buf.len() < 8192 {
                        let n = stream.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let req = String::from_utf8_lossy(&buf);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");

                    let body = if path.contains("page=2") {
                        r#"{
                            "data": {
                                "total": 40,
                                "items": [
                                    {
                                        "id": "m-p2",
                                        "meta": {
                                            "title": "Page Two Epic",
                                            "cover": "/covers/p2.jpg"
                                        },
                                        "description": "Synopsis from page 2"
                                    }
                                ]
                            }
                        }"#
                    } else if path == "/v1/manga/m-p2/chapters" {
                        r#"{
                            "chapters": [
                                { "id": "ch-1", "num": "1", "name": "Prologue" }
                            ]
                        }"#
                    } else {
                        r#"{
                            "data": {
                                "total": 40,
                                "items": [
                                    {
                                        "id": "m-p1",
                                        "meta": {
                                            "title": "Page One Title",
                                            "cover": "/covers/p1.jpg"
                                        }
                                    }
                                ]
                            }
                        }"#
                    };

                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        let base_url = format!("http://{addr}");
        let manifest_with_desc = r#"{
            "name": "Cached JSON Source",
            "base_url": "https://api.example.com/",
            "endpoints": {
                "popular": "/v1/manga?sort=popular&page={page}",
                "chapters": "/v1/manga/{manga_id}/chapters"
            },
            "selectors": {
                "items_path": "data.items",
                "total_path": "data.total",
                "id_path": "id",
                "title_path": "meta.title",
                "cover_path": "meta.cover",
                "description_path": "description",
                "chapter_items_path": "chapters",
                "chapter_id_path": "id",
                "chapter_number_path": "num",
                "chapter_title_path": "name"
            }
        }"#;
        let cfg = CustomSourceConfig {
            id: "json-cache".to_string(),
            name: "Cached JSON".to_string(),
            kind: SourceKind::JsonManifest,
            base_url: base_url.clone(),
            auth: SourceAuth::None,
            manifest_json: Some(manifest_with_desc.to_string()),
            enabled: true,
        };
        let source = JsonManifestSource::new(&cfg).unwrap();

        let (page2_items, _) = source
            .fetch_catalog(&CatalogFilter::default(), 20, 20)
            .await
            .unwrap();
        assert_eq!(page2_items.len(), 1);
        assert_eq!(page2_items[0].id, "m-p2");

        let detail = source.get_manga_details("m-p2").await.unwrap();
        assert_eq!(detail.item.title, "Page Two Epic");
        assert_eq!(detail.item.cover_url, format!("{base_url}/covers/p2.jpg"));
        assert_eq!(detail.item.description, "Synopsis from page 2");
        assert_eq!(detail.chapters.len(), 1);
        assert_eq!(detail.chapters[0].id, "ch-1");

        server.abort();
    }

    #[tokio::test]
    async fn test_unpaginated_json_catalog_slices_and_searches_locally() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf).await;
                    let body = r#"{
                        "comics": [
                            { "slug": "c1", "title": "Crimson Echo", "thumbnail": "/c1.jpg" },
                            { "slug": "c2", "title": "Solar Drift", "thumbnail": "/c2.jpg" },
                            { "slug": "c3", "title": "Crimson Dawn", "thumbnail": "/c3.jpg" }
                        ]
                    }"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        let pizza_manifest = r#"{
            "name": "PizzaReader Test",
            "base_url": "https://pizza.example.com",
            "endpoints": {
                "popular": "/api/comics",
                "chapters": "/api/comics/{id}",
                "pages": "/api{chapter_id}"
            },
            "selectors": {
                "items_path": "comics",
                "id_path": "slug",
                "title_path": "title",
                "cover_path": "thumbnail",
                "chapter_items_path": "comic.chapters",
                "chapter_id_path": "url",
                "chapter_number_path": "chapter",
                "pages_path": "chapter.pages"
            }
        }"#;
        let cfg = CustomSourceConfig {
            id: "pizza-test".to_string(),
            name: "PizzaReader Test".to_string(),
            kind: SourceKind::JsonManifest,
            base_url: format!("http://{addr}"),
            auth: SourceAuth::None,
            manifest_json: Some(pizza_manifest.to_string()),
            enabled: true,
        };
        let src = JsonManifestSource::new(&cfg).unwrap();
        assert!(src.capabilities().supports_search);

        let (p2, total) = src.fetch_catalog(&CatalogFilter::default(), 2, 2).await.unwrap();
        assert_eq!(total, 3);
        assert_eq!(p2.len(), 1);
        assert_eq!(p2[0].id, "c3");

        let q = CatalogFilter {
            query: Some("crimson".to_string()),
            ..Default::default()
        };
        let (matched, mtotal) = src.fetch_catalog(&q, 10, 0).await.unwrap();
        assert_eq!(mtotal, 2);
        assert_eq!(matched.len(), 2);

        server.abort();
    }
}
