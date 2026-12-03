//! MangaDex Source Provider Implementation
//!
//! Provides integration with the MangaDex REST API v5.
//! Features automatic rate limiting (200ms inter-request delay), robust JSON parsing
//! with graceful fallbacks for missing/localized fields, and local cover thumbnail caching.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::Deserialize;
use tokio::sync::Mutex;

use super::{
    cover_cache_path, read_bounded_bytes, read_bounded_text, write_file_atomic, MangaSource,
    MAX_FEED_RESPONSE_BYTES, MAX_IMAGE_RESPONSE_BYTES, PRIMARY_SOURCE_ID,
};
use crate::types::{
    CatalogFilter, CatalogSort, ChapterItem, DiscoverySectionKind, MangaDetail, MangaItem,
    OriginLangFilter, PageSource, SourceCapabilities, SourceKind,
};

const DEFAULT_API_BASE: &str = "https://api.mangadex.org";
const DEFAULT_UPLOADS_BASE: &str = "https://uploads.mangadex.org";
const USER_AGENT: &str = "Solstice/0.1 (github.com/solstice/reader)";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const RATE_LIMIT_DELAY: Duration = Duration::from_millis(200);
const COVER_RATE_LIMIT_DELAY: Duration = Duration::from_millis(40);
const CHAPTER_FEED_LIMIT: usize = 500;
const CHAPTER_FEED_MAX_OFFSET: usize = 10_000;
const MAX_HTTP_ATTEMPTS: u32 = 3;
const MAX_RETRY_AFTER_SECS: u64 = 10;
const ERROR_SNIPPET_MAX_CHARS: usize = 300;

static COVER_DOWNLOAD_SEMAPHORE: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();

/// Normalizes a language label or code to a lowercase MangaDex ISO language code.
///
/// Returns `None` when the input is `"all"`, `"any"`, empty, or unrecognized so callers
/// can omit `translatedLanguage[]` from `/manga/{id}/feed` queries.
pub fn normalize_language_code(lang: &str) -> Option<String> {
    let normalized = lang.trim().to_ascii_lowercase();
    if normalized.is_empty()
        || matches!(
            normalized.as_str(),
            "all" | "any" | "all languages" | "*"
        )
    {
        return None;
    }

    let mapped = match normalized.as_str() {
        "english" | "eng" => Some("en"),
        "japanese" | "jpn" | "jp" => Some("ja"),
        "japanese (romanized)" | "ja-ro" => Some("ja-ro"),
        "spanish" | "español" | "espanol" | "spa" => Some("es"),
        "spanish (la)" | "latin american spanish" | "es-la" => Some("es-la"),
        "french" | "français" | "francais" | "fra" | "fre" => Some("fr"),
        "german" | "deutsch" | "deu" | "ger" => Some("de"),
        "portuguese" | "portuguese (br)" | "brazilian portuguese" | "português" | "portugues"
        | "pt-br" | "por" => Some("pt-br"),
        "portuguese (pt)" | "european portuguese" => Some("pt"),
        "korean" | "kor" | "kr" => Some("ko"),
        "korean (romanized)" | "ko-ro" => Some("ko-ro"),
        "chinese" | "chinese (simplified)" | "zho" | "chi" | "cn" => Some("zh"),
        "chinese (traditional)" | "zh-hk" => Some("zh-hk"),
        "chinese (romanized)" | "zh-ro" => Some("zh-ro"),
        "italian" | "italiano" | "ita" => Some("it"),
        "russian" | "rus" => Some("ru"),
        "indonesian" | "bahasa indonesia" | "ind" => Some("id"),
        "vietnamese" | "vie" => Some("vi"),
        "thai" | "tha" => Some("th"),
        "polish" | "pol" => Some("pl"),
        "turkish" | "tur" => Some("tr"),
        "arabic" | "ara" => Some("ar"),
        "dutch" | "nld" | "dut" => Some("nl"),
        "ukrainian" | "ukr" => Some("uk"),
        _ => None,
    };

    if let Some(code) = mapped {
        return Some(code.to_string());
    }

    // Accept valid lowercase ISO-like language codes: `xx`, `xxx`, `xx-yy`, `xx-yyyy`
    let mut parts = normalized.split('-');
    let primary = parts.next()?;
    let primary_ok = (2..=3).contains(&primary.len())
        && primary.chars().all(|c| c.is_ascii_lowercase());
    if !primary_ok {
        return None;
    }

    match (parts.next(), parts.next()) {
        (None, _) => Some(normalized),
        (Some(subtag), None)
            if (2..=4).contains(&subtag.len())
                && subtag
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()) =>
        {
            Some(normalized)
        }
        _ => None,
    }
}

fn truncate_snippet(body: &str, max_chars: usize) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "<empty body>".to_string();
    }
    let mut chars = trimmed.chars();
    let snippet: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{snippet}...")
    } else {
        snippet
    }
}

fn parse_retry_after(headers: &reqwest::header::HeaderMap) -> (Option<Duration>, Option<String>) {
    let raw = headers
        .get("x-ratelimit-retry-after")
        .or_else(|| headers.get(reqwest::header::RETRY_AFTER))
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let duration = raw.as_deref().and_then(|val| {
        let parsed = val.parse::<u64>().ok()?;
        let wait_secs = if parsed > 1_000_000_000 {
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            parsed.saturating_sub(now_secs).max(1)
        } else {
            parsed.max(1)
        };
        Some(Duration::from_secs(wait_secs.min(MAX_RETRY_AFTER_SECS)))
    });

    (duration, raw)
}

fn format_retry_after_suffix(raw: Option<&str>) -> String {
    match raw {
        Some(val) => format!(" [retry-after={val}]"),
        None => String::new(),
    }
}

/// Formats a Unix timestamp (seconds since 1970-01-01T00:00:00Z) as `YYYY-MM-DDTHH:MM:SS` (UTC),
/// without a trailing `Z` or timezone offset, matching MangaDex v5 query parameter requirements.
fn format_unix_secs_utc(unix_secs: u64) -> String {
    let secs_of_day = unix_secs % 86_400;
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's civil_from_days algorithm (exact for all proleptic Gregorian dates)
    let days = (unix_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}")
}

/// Returns a UTC timestamp formatted as `YYYY-MM-DDTHH:MM:SS` (no `Z` or timezone suffix,
/// per MangaDex v5 API spec) representing `days_ago` days prior to the current UTC time.
pub fn format_mangadex_since_days_ago(days_ago: u64) -> String {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let target_secs = now_secs.saturating_sub(days_ago.saturating_mul(86_400));
    format_unix_secs_utc(target_secs)
}

/// Builds query parameters for `/manga` catalog and discovery requests from a `CatalogFilter`.
pub fn build_catalog_query_params(
    filter: &CatalogFilter,
    limit: usize,
    offset: usize,
    now_days_since_90: &str,
) -> Vec<(&'static str, String)> {
    let mut params = vec![
        ("limit", limit.to_string()),
        ("offset", offset.to_string()),
        ("includes[]", "cover_art".to_string()),
        ("includes[]", "author".to_string()),
        ("includes[]", "artist".to_string()),
        ("contentRating[]", "safe".to_string()),
        ("contentRating[]", "suggestive".to_string()),
    ];

    if let Some(ref query) = filter.query {
        let trimmed = query.trim();
        if !trimmed.is_empty() {
            params.push(("title", trimmed.to_string()));
        }
    }

    if let Some(lang_code) = filter.origin_lang.lang_code() {
        params.push(("originalLanguage[]", lang_code.to_string()));
    }

    match filter.sort {
        CatalogSort::Popular => {
            params.push(("order[followedCount]", "desc".to_string()));
        }
        CatalogSort::Latest => {
            params.push(("order[latestUploadedChapter]", "desc".to_string()));
        }
        CatalogSort::TopRated => {
            params.push(("order[rating]", "desc".to_string()));
        }
        CatalogSort::NewFollows => {
            params.push(("order[followedCount]", "desc".to_string()));
            params.push(("createdAtSince", now_days_since_90.to_string()));
        }
    }

    params
}

/// Builds query parameters for `/manga` latest-updates feeds (`hot == true` uses `updatedAtSince`
/// with `order[followedCount]=desc`; `hot == false` uses `order[latestUploadedChapter]=desc`).
pub fn build_latest_updates_query_params(
    hot: bool,
    limit: usize,
    offset: usize,
    updated_at_since_14d: &str,
) -> Vec<(&'static str, String)> {
    let mut params = vec![
        ("limit", limit.to_string()),
        ("offset", offset.to_string()),
        ("includes[]", "cover_art".to_string()),
        ("includes[]", "author".to_string()),
        ("includes[]", "artist".to_string()),
        ("contentRating[]", "safe".to_string()),
        ("contentRating[]", "suggestive".to_string()),
    ];

    if hot {
        params.push(("order[followedCount]", "desc".to_string()));
        params.push(("updatedAtSince", updated_at_since_14d.to_string()));
    } else {
        params.push(("order[latestUploadedChapter]", "desc".to_string()));
    }

    params
}

/// Provider implementation for MangaDex (https://mangadex.org)
pub struct MangaDexProvider {
    client: reqwest::Client,
    base_url: String,
    cover_base_url: String,
    preferred_language: std::sync::RwLock<String>,
    last_request: Arc<Mutex<Option<Instant>>>,
    min_request_interval: Duration,
    last_cover_request: Arc<Mutex<Option<Instant>>>,
    min_cover_request_interval: Duration,
}

impl MangaDexProvider {
    /// Constructs a standard MangaDex provider using official endpoints.
    pub fn new() -> Self {
        Self::with_base_urls(DEFAULT_API_BASE, DEFAULT_UPLOADS_BASE)
    }

    /// Constructs a MangaDex provider with custom API and upload URLs (useful for testing or mirrors).
    pub fn with_base_urls(api_base: &str, uploads_base: &str) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            client,
            base_url: api_base.trim_end_matches('/').to_string(),
            cover_base_url: format!("{}/covers", uploads_base.trim_end_matches('/')),
            preferred_language: std::sync::RwLock::new("en".to_string()),
            last_request: Arc::new(Mutex::new(None)),
            min_request_interval: RATE_LIMIT_DELAY,
            last_cover_request: Arc::new(Mutex::new(None)),
            min_cover_request_interval: COVER_RATE_LIMIT_DELAY,
        }
    }

    /// Sets the preferred chapter language when no explicit language override is passed.
    pub fn set_preferred_language(&self, lang: &str) {
        let trimmed = lang.trim();
        if !trimmed.is_empty() {
            if let Ok(mut guard) = self.preferred_language.write() {
                *guard = trimmed.to_string();
            }
        }
    }

    /// Returns the currently configured preferred chapter language.
    pub fn preferred_language(&self) -> String {
        self.preferred_language
            .read()
            .map(|guard| guard.clone())
            .unwrap_or_else(|_| "en".to_string())
    }

    /// Sleep briefly if API requests are sent faster than the allowed rate limit (200ms).
    async fn rate_limit(&self) {
        let mut last = self.last_request.lock().await;
        if let Some(prev) = *last {
            let elapsed = prev.elapsed();
            if elapsed < self.min_request_interval {
                tokio::time::sleep(self.min_request_interval - elapsed).await;
            }
        }
        *last = Some(Instant::now());
    }

    /// Independent limiter for MangaDex CDN cover requests so thumbnail bursts never starve API calls.
    async fn cover_rate_limit(&self) {
        let mut last = self.last_cover_request.lock().await;
        if let Some(prev) = *last {
            let elapsed = prev.elapsed();
            if elapsed < self.min_cover_request_interval {
                tokio::time::sleep(self.min_cover_request_interval - elapsed).await;
            }
        }
        *last = Some(Instant::now());
    }

    /// Shared HTTP GET helper with polite rate limiting, bounded 429/transient retries,
    /// and direct, unmasked error reporting (HTTP status, retry-after header, body snippet, serde/reqwest error).
    async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        query: &[(&str, &str)],
        action: &str,
    ) -> Result<T> {
        let mut attempt: u32 = 0;
        loop {
            attempt += 1;
            self.rate_limit().await;

            let mut req = self.client.get(url);
            if !query.is_empty() {
                req = req.query(query);
            }

            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    if attempt < MAX_HTTP_ATTEMPTS && (e.is_timeout() || e.is_connect()) {
                        tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                        continue;
                    }
                    return Err(anyhow::anyhow!(
                        "MangaDex {action} network error ({url}): {e}"
                    ));
                }
            };

            let status = resp.status();
            let (retry_dur, retry_raw) = parse_retry_after(resp.headers());
            let retry_suffix = format_retry_after_suffix(retry_raw.as_deref());

            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                    .await
                    .unwrap_or_default();
                if attempt < MAX_HTTP_ATTEMPTS {
                    let wait = retry_dur
                        .unwrap_or_else(|| Duration::from_secs((u64::from(attempt) * 2).min(MAX_RETRY_AFTER_SECS)));
                    tokio::time::sleep(wait).await;
                    continue;
                }
                let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                return Err(anyhow::anyhow!(
                    "MangaDex {action} rate-limited (HTTP {status}) for {url}{retry_suffix}: {snippet}"
                ));
            }

            if !status.is_success() {
                let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                    .await
                    .unwrap_or_default();
                if status.is_server_error() && attempt < MAX_HTTP_ATTEMPTS {
                    tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                    continue;
                }
                let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                return Err(anyhow::anyhow!(
                    "MangaDex {action} failed with HTTP {status} for {url}{retry_suffix}: {snippet}"
                ));
            }

            let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                .await
                .map_err(|e| {
                    anyhow::anyhow!("MangaDex {action} failed reading response body for {url}: {e}")
                })?;

            return serde_json::from_str::<T>(&body).map_err(|e| {
                let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                anyhow::anyhow!(
                    "MangaDex {action} JSON decode failed for {url}: {e} | body: {snippet}"
                )
            });
        }
    }

    /// Helper to fetch and cache a manga cover image locally.
    ///
    /// If `<cache_dir>/{manga_id}.jpg` already exists and is not empty, returns the path immediately.
    /// Otherwise, downloads the bytes and saves them to `<cache_dir>/{manga_id}.jpg`.
    pub async fn download_cover_to_cache(
        &self,
        manga_id: &str,
        cover_url: &str,
        cache_dir: &Path,
    ) -> Result<PathBuf> {
        let file_path = cover_cache_path(cache_dir, PRIMARY_SOURCE_ID, manga_id);

        if file_path.is_file() {
            if let Ok(meta) = tokio::fs::metadata(&file_path).await {
                if meta.len() > 0 {
                    return Ok(file_path);
                }
            }
        }

        if cover_url.trim().is_empty() {
            anyhow::bail!("Cannot cache empty cover URL for manga '{}'", manga_id);
        }

        // Limit concurrent cover image fetches with a Semaphore (max 6 concurrent requests)
        let sem = COVER_DOWNLOAD_SEMAPHORE.get_or_init(|| tokio::sync::Semaphore::new(6));
        let _permit = sem.acquire().await.ok();

        let mut attempts: u32 = 0;
        let bytes = loop {
            attempts += 1;
            self.cover_rate_limit().await;

            let req_res = self.client.get(cover_url).send().await;
            match req_res {
                Ok(resp) => {
                    let status = resp.status();
                    let (retry_dur, retry_raw) = parse_retry_after(resp.headers());
                    let retry_suffix = format_retry_after_suffix(retry_raw.as_deref());

                    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                        let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                            .await
                            .unwrap_or_default();
                        if attempts < MAX_HTTP_ATTEMPTS {
                            let wait = retry_dur.unwrap_or_else(|| {
                                Duration::from_secs((u64::from(attempts) * 2).min(MAX_RETRY_AFTER_SECS))
                            });
                            tokio::time::sleep(wait).await;
                            continue;
                        }
                        let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                        anyhow::bail!(
                            "MangaDex cover download rate-limited (HTTP {status}) for '{cover_url}'{retry_suffix}: {snippet}"
                        );
                    }

                    if !status.is_success() {
                        let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                            .await
                            .unwrap_or_default();
                        if status.is_server_error() && attempts < MAX_HTTP_ATTEMPTS {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                            continue;
                        }
                        let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                        anyhow::bail!(
                            "MangaDex cover download failed with HTTP {status} for '{cover_url}'{retry_suffix}: {snippet}"
                        );
                    }

                    match read_bounded_bytes(resp, MAX_IMAGE_RESPONSE_BYTES).await {
                        Ok(b) => break b,
                        Err(_e) if attempts < MAX_HTTP_ATTEMPTS => {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                            continue;
                        }
                        Err(e) => {
                            anyhow::bail!(
                                "Failed to read cover bytes for manga '{manga_id}' from '{cover_url}': {e}"
                            );
                        }
                    }
                }
                Err(_e) if attempts < MAX_HTTP_ATTEMPTS => {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
                Err(e) => {
                    anyhow::bail!(
                        "Failed to download cover for manga '{manga_id}' from '{cover_url}': {e}"
                    );
                }
            }
        };

        if bytes.is_empty() {
            anyhow::bail!("MangaDex cover image response was empty for '{manga_id}'");
        }

        write_file_atomic(&file_path, &bytes).await.map_err(|e| {
            anyhow::anyhow!("Failed to write cover cache file '{file_path:?}': {e}")
        })?;

        Ok(file_path)
    }

    /// Helper to fetch a single manga metadata item.
    async fn fetch_single_manga(&self, manga_id: &str) -> Result<MangaItem> {
        let url = format!("{}/manga/{}", self.base_url, manga_id);
        let params = [
            ("includes[]", "cover_art"),
            ("includes[]", "author"),
            ("includes[]", "artist"),
        ];

        let parsed: SingleMangaResponse = self
            .get_json(&url, &params, &format!("manga '{manga_id}'"))
            .await?;

        let data = parsed
            .data
            .ok_or_else(|| anyhow::anyhow!("No data found in MangaDex response for '{}'", manga_id))?;

        Ok(parse_manga_data(data, &self.cover_base_url))
    }

    /// Shared helper to execute a `/manga` list query and return `(items, total)`.
    async fn fetch_manga_list(
        &self,
        params: &[(&str, String)],
        action: &str,
    ) -> Result<(Vec<MangaItem>, usize)> {
        let url = format!("{}/manga", self.base_url);
        let query_refs: Vec<(&str, &str)> = params.iter().map(|(k, v)| (*k, v.as_str())).collect();

        let parsed: MangaListResponse = self.get_json(&url, &query_refs, action).await?;

        let items: Vec<MangaItem> = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, &self.cover_base_url))
            .collect();
        let total = parsed.total.unwrap_or(items.len());

        Ok((items, total))
    }

    /// Fetches newly created manga (within the last 90 days) ordered by follower count descending.
    pub async fn fetch_most_follows_new(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<MangaItem>, usize)> {
        let filter = CatalogFilter {
            sort: CatalogSort::NewFollows,
            origin_lang: OriginLangFilter::All,
            query: None,
        };
        let since_90 = format_mangadex_since_days_ago(90);
        let params = build_catalog_query_params(&filter, limit, offset, &since_90);
        self.fetch_manga_list(&params, "most follows new").await
    }

    /// Fetches the most popular manga overall ordered by follower count descending.
    pub async fn fetch_most_popular(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<MangaItem>, usize)> {
        let filter = CatalogFilter {
            sort: CatalogSort::Popular,
            origin_lang: OriginLangFilter::All,
            query: None,
        };
        let params = build_catalog_query_params(&filter, limit, offset, "");
        self.fetch_manga_list(&params, "most popular").await
    }

    /// Fetches latest chapter updates.
    /// When `hot == true`, prioritizes popular series updated within the last 14 days
    /// (`order[followedCount]=desc` + `updatedAtSince`).
    /// When `hot == false`, orders by `order[latestUploadedChapter]=desc`.
    pub async fn fetch_latest_updates(
        &self,
        hot: bool,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<MangaItem>, usize)> {
        let since_14 = format_mangadex_since_days_ago(14);
        let params = build_latest_updates_query_params(hot, limit, offset, &since_14);
        let action = if hot {
            "latest updates (hot)"
        } else {
            "latest updates (new)"
        };
        self.fetch_manga_list(&params, action).await
    }

    /// Fetches top-rated manga ordered by MangaDex Bayesian rating descending.
    pub async fn fetch_top_rated(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<MangaItem>, usize)> {
        let filter = CatalogFilter {
            sort: CatalogSort::TopRated,
            origin_lang: OriginLangFilter::All,
            query: None,
        };
        let params = build_catalog_query_params(&filter, limit, offset, "");
        self.fetch_manga_list(&params, "top rated").await
    }

    /// Fetches popular Korean manhwa (`originalLanguage[]=ko`, `order[followedCount]=desc`).
    pub async fn fetch_manhwa_spotlight(
        &self,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<MangaItem>, usize)> {
        let filter = CatalogFilter {
            sort: CatalogSort::Popular,
            origin_lang: OriginLangFilter::Manhwa,
            query: None,
        };
        let params = build_catalog_query_params(&filter, limit, offset, "");
        self.fetch_manga_list(&params, "manhwa spotlight").await
    }

    /// Fetches a paginated catalog slice combining title search, sort order, and original language filter.
    pub async fn fetch_catalog(
        &self,
        filter: &CatalogFilter,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<MangaItem>, usize)> {
        let since_90 = format_mangadex_since_days_ago(90);
        let params = build_catalog_query_params(filter, limit, offset, &since_90);
        self.fetch_manga_list(&params, "catalog").await
    }
}

impl Default for MangaDexProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl MangaSource for MangaDexProvider {
    fn id(&self) -> &str {
        PRIMARY_SOURCE_ID
    }

    fn name(&self) -> &str {
        "MangaDex"
    }

    fn kind(&self) -> SourceKind {
        SourceKind::MangaDex
    }

    fn capabilities(&self) -> SourceCapabilities {
        SourceCapabilities::full()
    }

    async fn test_connection(&self) -> Result<String> {
        let url = format!("{}/ping", self.base_url);
        self.rate_limit().await;
        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("MangaDex connection test failed: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            let body = read_bounded_text(resp, MAX_FEED_RESPONSE_BYTES)
                .await
                .unwrap_or_default();
            anyhow::bail!(
                "MangaDex ping returned HTTP {}: {}",
                status.as_u16(),
                truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS)
            );
        }
        Ok("MangaDex API reachable".to_string())
    }

    async fn fetch_catalog(
        &self,
        filter: &CatalogFilter,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<MangaItem>, usize)> {
        MangaDexProvider::fetch_catalog(self, filter, limit, offset).await
    }

    async fn fetch_discovery(
        &self,
        section: DiscoverySectionKind,
        limit: usize,
    ) -> Result<Vec<MangaItem>> {
        let (items, _) = match section {
            DiscoverySectionKind::ContinueReading => return Ok(Vec::new()),
            DiscoverySectionKind::MostFollowsNew => self.fetch_most_follows_new(limit, 0).await?,
            DiscoverySectionKind::MostPopular => self.fetch_most_popular(limit, 0).await?,
            DiscoverySectionKind::LatestUpdatesHot => {
                self.fetch_latest_updates(true, limit, 0).await?
            }
            DiscoverySectionKind::LatestUpdatesNew => {
                self.fetch_latest_updates(false, limit, 0).await?
            }
            DiscoverySectionKind::TopRated => self.fetch_top_rated(limit, 0).await?,
            DiscoverySectionKind::ManhwaSpotlight => self.fetch_manhwa_spotlight(limit, 0).await?,
        };
        Ok(items)
    }

    async fn get_manga_details(&self, manga_id: &str) -> Result<MangaDetail> {
        let item = self.fetch_single_manga(manga_id).await?;
        let chapters = self.get_chapters(manga_id, None).await?;

        Ok(MangaDetail { item, chapters })
    }

    async fn fetch_chapters(
        &self,
        manga_id: &str,
        preferred_lang: &str,
    ) -> Result<Vec<ChapterItem>> {
        let lang_opt = if preferred_lang.trim().is_empty() {
            None
        } else {
            Some(preferred_lang)
        };
        self.get_chapters(manga_id, lang_opt).await
    }

    async fn fetch_page_urls(&self, chapter_id: &str) -> Result<Vec<PageSource>> {
        let urls = self.get_page_urls(chapter_id).await?;
        Ok(urls.into_iter().map(PageSource::simple).collect())
    }
}

impl MangaDexProvider {
    pub async fn get_popular(&self, page: u32) -> Result<Vec<MangaItem>> {
        let offset = if page <= 1 { 0 } else { (page - 1) * 24 };
        let offset_str = offset.to_string();

        let url = format!("{}/manga", self.base_url);
        let params = [
            ("limit", "24"),
            ("offset", offset_str.as_str()),
            ("includes[]", "cover_art"),
            ("includes[]", "author"),
            ("includes[]", "artist"),
            ("order[followedCount]", "desc"),
            ("contentRating[]", "safe"),
            ("contentRating[]", "suggestive"),
        ];

        let parsed: MangaListResponse = self.get_json(&url, &params, "popular manga").await?;

        let items = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, &self.cover_base_url))
            .collect();

        Ok(items)
    }

    pub async fn get_latest(&self, page: u32) -> Result<Vec<MangaItem>> {
        let offset = if page <= 1 { 0 } else { (page - 1) * 24 };
        let offset_str = offset.to_string();

        let url = format!("{}/manga", self.base_url);
        let params = [
            ("limit", "24"),
            ("offset", offset_str.as_str()),
            ("includes[]", "cover_art"),
            ("includes[]", "author"),
            ("includes[]", "artist"),
            ("order[latestUploadedChapter]", "desc"),
            ("contentRating[]", "safe"),
            ("contentRating[]", "suggestive"),
        ];

        let parsed: MangaListResponse = self.get_json(&url, &params, "latest manga").await?;

        let items = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, &self.cover_base_url))
            .collect();

        Ok(items)
    }

    pub async fn search(&self, query: &str, page: u32) -> Result<Vec<MangaItem>> {
        let offset = if page <= 1 { 0 } else { (page - 1) * 24 };
        let offset_str = offset.to_string();

        let url = format!("{}/manga", self.base_url);
        let params = [
            ("limit", "24"),
            ("offset", offset_str.as_str()),
            ("includes[]", "cover_art"),
            ("includes[]", "author"),
            ("includes[]", "artist"),
            ("title", query),
            ("contentRating[]", "safe"),
            ("contentRating[]", "suggestive"),
        ];

        let parsed: MangaListResponse = self
            .get_json(&url, &params, &format!("search '{query}'"))
            .await?;

        let items = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, &self.cover_base_url))
            .collect();

        Ok(items)
    }

    pub async fn get_chapters(&self, manga_id: &str, lang: Option<&str>) -> Result<Vec<ChapterItem>> {
        let normalized_lang = match lang {
            Some(explicit) => normalize_language_code(explicit),
            None => normalize_language_code(&self.preferred_language()),
        };
        let url = format!("{}/manga/{}/feed", self.base_url, manga_id);
        let limit_str = CHAPTER_FEED_LIMIT.to_string();

        let mut chapters = Vec::new();
        let mut offset: usize = 0;

        loop {
            if offset >= CHAPTER_FEED_MAX_OFFSET {
                break;
            }

            let offset_str = offset.to_string();
            let mut params: Vec<(&str, &str)> = vec![
                ("limit", limit_str.as_str()),
                ("offset", offset_str.as_str()),
                ("order[chapter]", "asc"),
                ("contentRating[]", "safe"),
                ("contentRating[]", "suggestive"),
            ];
            if let Some(ref lang_code) = normalized_lang {
                params.push(("translatedLanguage[]", lang_code.as_str()));
            }

            let parsed: ChapterFeedResponse = self
                .get_json(
                    &url,
                    &params,
                    &format!("chapters feed for manga '{manga_id}' (offset={offset})"),
                )
                .await?;

            let fetched_count = parsed.data.len();
            let total = parsed.total.unwrap_or(0);

            chapters.extend(
                parsed
                    .data
                    .into_iter()
                    .map(|d| parse_chapter_data(d, manga_id)),
            );

            if fetched_count == 0
                || fetched_count < CHAPTER_FEED_LIMIT
                || (total > 0 && offset + fetched_count >= total)
            {
                break;
            }

            offset += CHAPTER_FEED_LIMIT;
        }

        Ok(chapters)
    }

    pub async fn get_page_urls(&self, chapter_id: &str) -> Result<Vec<String>> {
        let url = format!("{}/at-home/server/{}", self.base_url, chapter_id);

        let parsed: AtHomeResponse = self
            .get_json(&url, &[], &format!("at-home server for chapter '{chapter_id}'"))
            .await?;

        Ok(parse_at_home_data(parsed))
    }
}

// ============================================================================
// DTOs & PARSING HELPERS
// ============================================================================

/// Deserializes `null` as `T::default()` so nullable MangaDex API fields never fail decoding.
fn deserialize_null_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    let opt = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

/// Deserializes a nullable map of string -> nullable string, dropping entries whose value is `null`.
fn deserialize_null_string_map<'de, D>(
    deserializer: D,
) -> std::result::Result<HashMap<String, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<HashMap<String, Option<String>>>::deserialize(deserializer)?;
    Ok(opt
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(k, v)| v.map(|val| (k, val)))
        .collect())
}

/// Deserializes a nullable list of nullable string maps (e.g. `altTitles`), dropping null map values.
fn deserialize_null_string_map_vec<'de, D>(
    deserializer: D,
) -> std::result::Result<Vec<HashMap<String, String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<Vec<Option<HashMap<String, Option<String>>>>>::deserialize(deserializer)?;
    Ok(opt
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .map(|m| {
            m.into_iter()
                .filter_map(|(k, v)| v.map(|val| (k, val)))
                .collect()
        })
        .collect())
}

#[derive(Debug, Deserialize, Default)]
struct MangaListResponse {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    data: Vec<MangaData>,
    #[serde(default)]
    total: Option<usize>,
}

#[derive(Debug, Deserialize, Default)]
struct SingleMangaResponse {
    #[serde(default)]
    data: Option<MangaData>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct MangaData {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(rename = "type", default, deserialize_with = "deserialize_null_default")]
    pub item_type: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub attributes: MangaAttributes,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub relationships: Vec<Relationship>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct MangaAttributes {
    #[serde(default, deserialize_with = "deserialize_null_string_map")]
    pub title: HashMap<String, String>,
    #[serde(default, rename = "altTitles", deserialize_with = "deserialize_null_string_map_vec")]
    pub alt_titles: Vec<HashMap<String, String>>,
    #[serde(default, deserialize_with = "deserialize_null_string_map")]
    pub description: HashMap<String, String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub tags: Vec<TagData>,
    #[serde(default, rename = "lastChapter")]
    pub last_chapter: Option<String>,
    #[serde(default, rename = "updatedAt")]
    pub updated_at: Option<String>,
    #[serde(default, rename = "latestUploadedChapter")]
    pub latest_uploaded_chapter: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct TagData {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub attributes: TagAttributes,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct TagAttributes {
    #[serde(default, deserialize_with = "deserialize_null_string_map")]
    pub name: HashMap<String, String>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct Relationship {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(rename = "type", default, deserialize_with = "deserialize_null_default")]
    pub rel_type: String,
    #[serde(default)]
    pub attributes: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct ChapterFeedResponse {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub data: Vec<ChapterData>,
    #[serde(default)]
    pub total: Option<usize>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct ChapterData {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(rename = "type", default, deserialize_with = "deserialize_null_default")]
    pub item_type: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub attributes: ChapterAttributes,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub relationships: Vec<Relationship>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct ChapterAttributes {
    #[serde(default)]
    pub volume: Option<String>,
    #[serde(default)]
    pub chapter: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, rename = "translatedLanguage")]
    pub translated_language: Option<String>,
    #[serde(default, rename = "publishAt")]
    pub publish_at: Option<String>,
    #[serde(default)]
    pub pages: Option<usize>,
    #[serde(default, rename = "externalUrl")]
    pub external_url: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct AtHomeResponse {
    #[serde(rename = "baseUrl", default, deserialize_with = "deserialize_null_default")]
    pub base_url: String,
    #[serde(default)]
    pub chapter: Option<AtHomeChapterData>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct AtHomeChapterData {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub hash: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub data: Vec<String>,
    #[serde(default, rename = "dataSaver", deserialize_with = "deserialize_null_default")]
    pub data_saver: Vec<String>,
}

/// Convert a MangaDex `MangaData` element into a `MangaItem`.
pub(crate) fn parse_manga_data(data: MangaData, cover_base_url: &str) -> MangaItem {
    let manga_id = data.id;

    // Prefer English title (main or alt), then romanized Japanese, then first available
    let alt_en = data
        .attributes
        .alt_titles
        .iter()
        .find_map(|m| m.get("en").or_else(|| m.get("en-us")));
    let alt_ja_ro = data
        .attributes
        .alt_titles
        .iter()
        .find_map(|m| m.get("ja-ro"));

    let title = data
        .attributes
        .title
        .get("en")
        .or_else(|| data.attributes.title.get("en-us"))
        .or(alt_en)
        .or_else(|| data.attributes.title.get("ja-ro"))
        .or(alt_ja_ro)
        .or_else(|| data.attributes.title.values().next())
        .or_else(|| {
            data.attributes
                .alt_titles
                .iter()
                .find_map(|map| map.values().next())
        })
        .cloned()
        .unwrap_or_else(|| "Unknown Title".to_string());

    let description = data
        .attributes
        .description
        .get("en")
        .or_else(|| data.attributes.description.values().next())
        .cloned()
        .unwrap_or_default();

    let status = data.attributes.status.unwrap_or_else(|| "unknown".to_string());

    let tags = data
        .attributes
        .tags
        .into_iter()
        .filter_map(|tag| {
            tag.attributes
                .name
                .get("en")
                .or_else(|| tag.attributes.name.values().next())
                .cloned()
        })
        .collect();

    // Extract author or artist name from relationships
    let author = data
        .relationships
        .iter()
        .find(|r| r.rel_type == "author" || r.rel_type == "artist")
        .and_then(|r| r.attributes.as_ref())
        .and_then(|attrs| attrs.get("name"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Look for cover_art relationship fileName
    let cover_filename = data
        .relationships
        .iter()
        .find(|r| r.rel_type == "cover_art")
        .and_then(|r| r.attributes.as_ref())
        .and_then(|attrs| attrs.get("fileName"))
        .and_then(|v| v.as_str());

    let cover_url = match cover_filename {
        Some(name) if !name.trim().is_empty() => {
            format!("{}/{}/{}.512.jpg", cover_base_url, manga_id, name)
        }
        _ => String::new(),
    };

    let latest_chapter = data
        .attributes
        .last_chapter
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let updated_at = data
        .attributes
        .updated_at
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    MangaItem {
        id: manga_id,
        source: "mangadex".to_string(),
        title,
        author,
        cover_url,
        description,
        status,
        tags,
        latest_chapter,
        updated_at,
        in_library: false,
    }
}

/// Convert a MangaDex `ChapterData` element into a `ChapterItem`.
pub(crate) fn parse_chapter_data(data: ChapterData, manga_id: &str) -> ChapterItem {
    let chapter_number = data
        .attributes
        .chapter
        .clone()
        .unwrap_or_else(|| "0".to_string());

    let title = match data.attributes.title {
        Some(ref t) if !t.trim().is_empty() => t.clone(),
        _ => {
            if let Some(vol) = &data.attributes.volume {
                format!("Vol. {} Ch. {}", vol, chapter_number)
            } else if chapter_number != "0" {
                format!("Chapter {}", chapter_number)
            } else {
                "Oneshot".to_string()
            }
        }
    };

    let language = data
        .attributes
        .translated_language
        .unwrap_or_else(|| "en".to_string());

    let publish_date = data
        .attributes
        .publish_at
        .as_deref()
        .and_then(|p| p.split('T').next())
        .unwrap_or("")
        .to_string();

    let external_url = data
        .attributes
        .external_url
        .map(|u| u.trim().to_string())
        .filter(|u| !u.is_empty());

    ChapterItem {
        id: data.id,
        manga_id: manga_id.to_string(),
        source_id: PRIMARY_SOURCE_ID.to_string(),
        chapter_number,
        title,
        language,
        publish_date,
        downloaded: false,
        read: false,
        external_url,
    }
}

/// Extract full page URLs from an At-Home response.
pub(crate) fn parse_at_home_data(resp: AtHomeResponse) -> Vec<String> {
    let base_url = resp.base_url.trim_end_matches('/');
    let Some(chapter) = resp.chapter else {
        return Vec::new();
    };

    let hash = chapter.hash;
    let (mode_path, files) = if !chapter.data.is_empty() {
        ("data", chapter.data)
    } else {
        ("data-saver", chapter.data_saver)
    };

    files
        .into_iter()
        .map(|filename| format!("{}/{}/{}/{}", base_url, mode_path, hash, filename))
        .collect()
}

// ============================================================================
// UNIT TESTS & FIXTURES
// ============================================================================

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const SAMPLE_MANGA_LIST: &str = r#"{
        "result": "ok",
        "response": "collection",
        "data": [
            {
                "id": "a1b2c3d4-e5f6-7890-abcd-ef1234567890",
                "type": "manga",
                "attributes": {
                    "title": {
                        "en": "Frieren: Beyond Journey's End",
                        "ja": "葬送のフリーレン"
                    },
                    "altTitles": [
                        {"ja-ro": "Sousou no Frieren"}
                    ],
                    "description": {
                        "en": "The adventure is over, but life goes on for an elf mage."
                    },
                    "status": "ongoing",
                    "tags": [
                        {
                            "id": "391b0423-d847-456f-aff0-8b0cfc03066b",
                            "type": "tag",
                            "attributes": {
                                "name": {"en": "Action"}
                            }
                        },
                        {
                            "id": "cdc585f5-c3af-444b-90f7-111111111111",
                            "type": "tag",
                            "attributes": {
                                "name": {"en": "Fantasy"}
                            }
                        }
                    ],
                    "lastChapter": "127",
                    "updatedAt": "2024-05-10T14:30:00+00:00",
                    "latestUploadedChapter": "chapter-uuid-999"
                },
                "relationships": [
                    {
                        "id": "author-uuid-1",
                        "type": "author",
                        "attributes": {
                            "name": "Kanehito Yamada"
                        }
                    },
                    {
                        "id": "cover-uuid-1",
                        "type": "cover_art",
                        "attributes": {
                            "fileName": "frieren_vol1.jpg"
                        }
                    }
                ]
            },
            {
                "id": "b2c3d4e5-f6a7-8901-bcde-f12345678901",
                "type": "manga",
                "attributes": {
                    "title": {
                        "ja": "チェンソーマン"
                    },
                    "altTitles": [
                        {"en": "Chainsaw Man"}
                    ],
                    "description": {},
                    "status": "completed",
                    "tags": []
                },
                "relationships": []
            }
        ],
        "limit": 24,
        "offset": 0,
        "total": 2
    }"#;

    const SAMPLE_CHAPTER_FEED: &str = r#"{
        "result": "ok",
        "response": "collection",
        "data": [
            {
                "id": "ch-uuid-1",
                "type": "chapter",
                "attributes": {
                    "volume": "1",
                    "chapter": "1",
                    "title": "The End of the Journey",
                    "translatedLanguage": "en",
                    "publishAt": "2020-04-28T12:00:00+00:00",
                    "pages": 50
                },
                "relationships": []
            },
            {
                "id": "ch-uuid-2",
                "type": "chapter",
                "attributes": {
                    "volume": null,
                    "chapter": "2",
                    "title": null,
                    "translatedLanguage": "en",
                    "publishAt": "2020-05-05T15:30:00+00:00",
                    "pages": 24
                },
                "relationships": []
            },
            {
                "id": "ch-uuid-3",
                "type": "chapter",
                "attributes": {
                    "volume": null,
                    "chapter": null,
                    "title": "A Special Tale",
                    "translatedLanguage": "en",
                    "publishAt": "2021-01-01T00:00:00+00:00",
                    "pages": 18
                },
                "relationships": []
            }
        ],
        "limit": 100,
        "offset": 0,
        "total": 3
    }"#;

    const SAMPLE_AT_HOME: &str = r#"{
        "result": "ok",
        "baseUrl": "https://uploads.mangadex.org",
        "chapter": {
            "hash": "abcdef1234567890",
            "data": [
                "1-x100.png",
                "2-x101.png",
                "3-x102.png"
            ],
            "dataSaver": [
                "1-x100.jpg",
                "2-x101.jpg"
            ]
        }
    }"#;

    #[test]
    fn test_parse_manga_list_fixture() {
        let parsed: MangaListResponse = serde_json::from_str(SAMPLE_MANGA_LIST)
            .expect("Should deserialize sample manga list");

        assert_eq!(parsed.data.len(), 2);
        assert_eq!(parsed.total, Some(2));

        let items: Vec<MangaItem> = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, "https://uploads.mangadex.org/covers"))
            .collect();

        // Item 1
        let item1 = &items[0];
        assert_eq!(item1.id, "a1b2c3d4-e5f6-7890-abcd-ef1234567890");
        assert_eq!(item1.title, "Frieren: Beyond Journey's End");
        assert_eq!(item1.author.as_deref(), Some("Kanehito Yamada"));
        assert_eq!(item1.status, "ongoing");
        assert_eq!(
            item1.cover_url,
            "https://uploads.mangadex.org/covers/a1b2c3d4-e5f6-7890-abcd-ef1234567890/frieren_vol1.jpg.512.jpg"
        );
        assert_eq!(
            item1.description,
            "The adventure is over, but life goes on for an elf mage."
        );
        assert_eq!(item1.tags, vec!["Action", "Fantasy"]);
        assert_eq!(item1.latest_chapter, Some("127".to_string()));
        assert_eq!(item1.updated_at, Some("2024-05-10T14:30:00+00:00".to_string()));
        assert!(!item1.in_library);

        // Item 2 (tests alt_titles fallback and missing cover)
        let item2 = &items[1];
        assert_eq!(item2.id, "b2c3d4e5-f6a7-8901-bcde-f12345678901");
        assert_eq!(item2.title, "Chainsaw Man");
        assert_eq!(item2.status, "completed");
        assert_eq!(item2.cover_url, "");
        assert_eq!(item2.description, "");
        assert!(item2.tags.is_empty());
        assert_eq!(item2.latest_chapter, None);
        assert_eq!(item2.updated_at, None);
    }

    #[test]
    fn test_parse_chapter_feed_fixture() {
        let parsed: ChapterFeedResponse = serde_json::from_str(SAMPLE_CHAPTER_FEED)
            .expect("Should deserialize sample chapter feed");

        assert_eq!(parsed.data.len(), 3);

        let chapters: Vec<ChapterItem> = parsed
            .data
            .into_iter()
            .map(|d| parse_chapter_data(d, "manga-123"))
            .collect();

        // Chapter 1: Has title and volume
        assert_eq!(chapters[0].id, "ch-uuid-1");
        assert_eq!(chapters[0].manga_id, "manga-123");
        assert_eq!(chapters[0].chapter_number, "1");
        assert_eq!(chapters[0].title, "The End of the Journey");
        assert_eq!(chapters[0].language, "en");
        assert_eq!(chapters[0].publish_date, "2020-04-28");
        assert!(!chapters[0].downloaded);
        assert!(!chapters[0].read);

        // Chapter 2: No title, should generate "Chapter 2"
        assert_eq!(chapters[1].id, "ch-uuid-2");
        assert_eq!(chapters[1].chapter_number, "2");
        assert_eq!(chapters[1].title, "Chapter 2");
        assert_eq!(chapters[1].publish_date, "2020-05-05");

        // Chapter 3: Null chapter number, has title
        assert_eq!(chapters[2].id, "ch-uuid-3");
        assert_eq!(chapters[2].chapter_number, "0");
        assert_eq!(chapters[2].title, "A Special Tale");
    }

    #[test]
    fn test_parse_at_home_fixture() {
        let parsed: AtHomeResponse = serde_json::from_str(SAMPLE_AT_HOME)
            .expect("Should deserialize sample at-home response");

        let urls = parse_at_home_data(parsed);
        assert_eq!(urls.len(), 3);
        assert_eq!(
            urls[0],
            "https://uploads.mangadex.org/data/abcdef1234567890/1-x100.png"
        );
        assert_eq!(
            urls[1],
            "https://uploads.mangadex.org/data/abcdef1234567890/2-x101.png"
        );
        assert_eq!(
            urls[2],
            "https://uploads.mangadex.org/data/abcdef1234567890/3-x102.png"
        );
    }

    #[test]
    fn test_missing_and_corrupt_fields_graceful() {
        let empty_json = r#"{"result": "ok", "data": [{}]}"#;
        let parsed: MangaListResponse = serde_json::from_str(empty_json)
            .expect("Empty manga element should parse via defaults");

        assert_eq!(parsed.data.len(), 1);
        let item = parse_manga_data(parsed.data.into_iter().next().unwrap(), "https://uploads.mangadex.org/covers");
        assert_eq!(item.id, "");
        assert_eq!(item.title, "Unknown Title");
        assert_eq!(item.status, "unknown");
        assert_eq!(item.cover_url, "");
        assert_eq!(item.description, "");
        assert!(item.tags.is_empty());
    }

    #[tokio::test]
    async fn test_cover_cache_already_exists() {
        let temp_dir = tempfile::tempdir().expect("Create temp dir");
        let manga_id = "test-manga-id-123";
        let cache_file = temp_dir.path().join(format!("{}.jpg", manga_id));

        // Pre-create the cached cover file
        tokio::fs::write(&cache_file, b"fake jpeg image data")
            .await
            .expect("Write fake cover");

        let provider = MangaDexProvider::new();
        let result_path = provider
            .download_cover_to_cache(manga_id, "https://example.com/cover.jpg", temp_dir.path())
            .await
            .expect("Should return cached path without network call");

        assert_eq!(result_path, cache_file);
        let contents = tokio::fs::read(&result_path).await.expect("Read cached file");
        assert_eq!(contents, b"fake jpeg image data");
    }

    #[tokio::test]
    async fn test_cover_cache_sanitizes_traversal_manga_id() {
        let temp_dir = tempfile::tempdir().expect("Create temp dir");
        let malicious_id = "../../outside/evil";
        let expected_path = cover_cache_path(temp_dir.path(), PRIMARY_SOURCE_ID, malicious_id);
        assert_eq!(expected_path.parent(), Some(temp_dir.path()));

        write_file_atomic(&expected_path, b"safe bytes")
            .await
            .expect("Atomic write should succeed");

        let provider = MangaDexProvider::new();
        let result_path = provider
            .download_cover_to_cache(malicious_id, "https://example.com/cover.jpg", temp_dir.path())
            .await
            .expect("Should resolve sanitized cache path inside cache_dir");

        assert_eq!(result_path, expected_path);
        assert_eq!(result_path.parent(), Some(temp_dir.path()));
    }

    #[tokio::test]
    async fn test_rate_limiter_timing() {
        let provider = MangaDexProvider::new();
        let start = Instant::now();
        provider.rate_limit().await;
        provider.rate_limit().await;
        let elapsed = start.elapsed();
        // The second call should have slept to respect the 200ms rate limit
        assert!(
            elapsed >= Duration::from_millis(180),
            "Expected rate limiter to throttle requests, elapsed: {:?}",
            elapsed
        );
    }

    #[test]
    fn test_parse_at_home_data_saver_fallback() {
        let json = r#"{
            "baseUrl": "https://uploads.mangadex.org/",
            "chapter": {
                "hash": "hash123",
                "data": [],
                "dataSaver": ["1.jpg", "2.jpg"]
            }
        }"#;
        let parsed: AtHomeResponse = serde_json::from_str(json).expect("Should parse dataSaver response");
        let urls = parse_at_home_data(parsed);
        assert_eq!(
            urls,
            vec![
                "https://uploads.mangadex.org/data-saver/hash123/1.jpg",
                "https://uploads.mangadex.org/data-saver/hash123/2.jpg",
            ]
        );
    }

    #[test]
    fn test_preferred_language_accessors() {
        let provider = MangaDexProvider::new();
        assert_eq!(provider.preferred_language(), "en");

        provider.set_preferred_language("  ja ");
        assert_eq!(provider.preferred_language(), "ja");

        provider.set_preferred_language("   ");
        assert_eq!(provider.preferred_language(), "ja");
    }

    #[test]
    fn test_chapter_feed_response_total_optional() {
        let with_total: ChapterFeedResponse =
            serde_json::from_str(SAMPLE_CHAPTER_FEED).expect("Should parse total");
        assert_eq!(with_total.total, Some(3));

        let without_total: ChapterFeedResponse =
            serde_json::from_str(r#"{"data": []}"#).expect("Should parse without total");
        assert_eq!(without_total.total, None);
    }

    #[test]
    fn test_normalize_language_code() {
        assert_eq!(normalize_language_code("English"), Some("en".to_string()));
        assert_eq!(normalize_language_code("  japanese  "), Some("ja".to_string()));
        assert_eq!(normalize_language_code("Portuguese"), Some("pt-br".to_string()));
        assert_eq!(normalize_language_code("Spanish"), Some("es".to_string()));
        assert_eq!(normalize_language_code("French"), Some("fr".to_string()));
        assert_eq!(normalize_language_code("German"), Some("de".to_string()));
        assert_eq!(normalize_language_code("Korean"), Some("ko".to_string()));
        assert_eq!(normalize_language_code("Chinese"), Some("zh".to_string()));
        assert_eq!(normalize_language_code("en"), Some("en".to_string()));
        assert_eq!(normalize_language_code("PT-BR"), Some("pt-br".to_string()));
        assert_eq!(normalize_language_code("ja-ro"), Some("ja-ro".to_string()));
        assert_eq!(normalize_language_code("all"), None);
        assert_eq!(normalize_language_code("All"), None);
        assert_eq!(normalize_language_code("any"), None);
        assert_eq!(normalize_language_code("   "), None);
        assert_eq!(normalize_language_code("not a valid language!"), None);
    }

    #[test]
    fn test_external_url_and_nullable_json_fields() {
        let json = r#"{
            "data": [
                {
                    "id": null,
                    "type": null,
                    "attributes": {
                        "volume": null,
                        "chapter": "10",
                        "title": null,
                        "translatedLanguage": null,
                        "publishAt": null,
                        "pages": 0,
                        "externalUrl": "  https://mangaplus.shueisha.co.jp/viewer/12345  "
                    },
                    "relationships": null
                },
                {
                    "id": "ch-empty-ext",
                    "attributes": {
                        "chapter": "11",
                        "externalUrl": "   "
                    }
                },
                {
                    "id": "ch-null-attrs",
                    "attributes": null
                }
            ],
            "total": null
        }"#;

        let parsed: ChapterFeedResponse =
            serde_json::from_str(json).expect("Nullable chapter fields should deserialize");
        assert_eq!(parsed.data.len(), 3);

        let items: Vec<ChapterItem> = parsed
            .data
            .into_iter()
            .map(|d| parse_chapter_data(d, "manga-ext"))
            .collect();

        assert_eq!(
            items[0].external_url.as_deref(),
            Some("https://mangaplus.shueisha.co.jp/viewer/12345")
        );
        assert_eq!(items[1].external_url, None);
        assert_eq!(items[2].chapter_number, "0");
        assert_eq!(items[2].external_url, None);
    }

    #[test]
    fn test_parse_retry_after_header() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-ratelimit-retry-after", "3".parse().unwrap());
        let (dur, raw) = parse_retry_after(&headers);
        assert_eq!(dur, Some(Duration::from_secs(3)));
        assert_eq!(raw.as_deref(), Some("3"));

        // Capped at MAX_RETRY_AFTER_SECS (10s)
        headers.insert("x-ratelimit-retry-after", "120".parse().unwrap());
        let (dur_capped, _) = parse_retry_after(&headers);
        assert_eq!(dur_capped, Some(Duration::from_secs(MAX_RETRY_AFTER_SECS)));
    }

    #[test]
    fn test_format_mangadex_since_days_ago_format() {
        // Known epoch timestamps
        assert_eq!(format_unix_secs_utc(0), "1970-01-01T00:00:00");
        assert_eq!(format_unix_secs_utc(1_709_210_096), "2024-02-29T12:34:56");

        // Current-time relative formatter must strictly match YYYY-MM-DDTHH:MM:SS (no 'Z' or offset)
        for days in [0_u64, 14, 90] {
            let formatted = format_mangadex_since_days_ago(days);
            assert_eq!(
                formatted.len(),
                19,
                "Expected YYYY-MM-DDTHH:MM:SS (19 chars), got '{formatted}'"
            );
            assert!(!formatted.ends_with('Z'));
            let bytes = formatted.as_bytes();
            assert_eq!(bytes[4], b'-');
            assert_eq!(bytes[7], b'-');
            assert_eq!(bytes[10], b'T');
            assert_eq!(bytes[13], b':');
            assert_eq!(bytes[16], b':');
            for (idx, b) in bytes.iter().enumerate() {
                if !matches!(idx, 4 | 7 | 10 | 13 | 16) {
                    assert!(
                        b.is_ascii_digit(),
                        "Expected ASCII digit at index {idx} in '{formatted}'"
                    );
                }
            }
        }
    }

    #[test]
    fn test_build_catalog_query_most_follows_new() {
        let filter = CatalogFilter {
            sort: CatalogSort::NewFollows,
            origin_lang: OriginLangFilter::All,
            query: None,
        };
        let params = build_catalog_query_params(&filter, 12, 0, "2025-01-01T00:00:00");

        assert!(params.contains(&("limit", "12".to_string())));
        assert!(params.contains(&("offset", "0".to_string())));
        assert!(params.contains(&("order[followedCount]", "desc".to_string())));
        assert!(params.contains(&("createdAtSince", "2025-01-01T00:00:00".to_string())));
        assert!(!params.iter().any(|(k, _)| *k == "originalLanguage[]"));
        assert!(!params.iter().any(|(k, _)| *k == "title"));
    }

    #[test]
    fn test_build_latest_updates_hot_vs_new() {
        let hot_params = build_latest_updates_query_params(true, 16, 32, "2025-03-15T12:00:00");
        assert!(hot_params.contains(&("limit", "16".to_string())));
        assert!(hot_params.contains(&("offset", "32".to_string())));
        assert!(hot_params.contains(&("order[followedCount]", "desc".to_string())));
        assert!(hot_params.contains(&("updatedAtSince", "2025-03-15T12:00:00".to_string())));
        assert!(!hot_params.iter().any(|(k, _)| *k == "order[latestUploadedChapter]"));

        let new_params = build_latest_updates_query_params(false, 24, 48, "2025-03-15T12:00:00");
        assert!(new_params.contains(&("limit", "24".to_string())));
        assert!(new_params.contains(&("offset", "48".to_string())));
        assert!(new_params.contains(&("order[latestUploadedChapter]", "desc".to_string())));
        assert!(!new_params.iter().any(|(k, _)| *k == "updatedAtSince"));
        assert!(!new_params.iter().any(|(k, _)| *k == "order[followedCount]"));
    }

    #[test]
    fn test_build_catalog_query_manhwa_spotlight_and_pagination() {
        let manhwa_filter = CatalogFilter {
            sort: CatalogSort::Popular,
            origin_lang: OriginLangFilter::Manhwa,
            query: None,
        };
        let params = build_catalog_query_params(&manhwa_filter, 24, 48, "");
        assert!(params.contains(&("originalLanguage[]", "ko".to_string())));
        assert!(params.contains(&("order[followedCount]", "desc".to_string())));
        assert!(params.contains(&("limit", "24".to_string())));
        assert!(params.contains(&("offset", "48".to_string())));

        let search_filter = CatalogFilter {
            sort: CatalogSort::TopRated,
            origin_lang: OriginLangFilter::Manga,
            query: Some("  Frieren  ".to_string()),
        };
        let search_params = build_catalog_query_params(&search_filter, 20, 40, "");
        assert!(search_params.contains(&("title", "Frieren".to_string())));
        assert!(search_params.contains(&("originalLanguage[]", "ja".to_string())));
        assert!(search_params.contains(&("order[rating]", "desc".to_string())));
        assert!(search_params.contains(&("limit", "20".to_string())));
        assert!(search_params.contains(&("offset", "40".to_string())));
    }

    #[test]
    fn test_parse_manga_last_chapter_prefers_number_over_uuid() {
        let json = r#"{
            "data": [
                {
                    "id": "uuid-only-manga",
                    "attributes": {
                        "title": { "en": "No Last Chapter" },
                        "lastChapter": "",
                        "latestUploadedChapter": "e1f2a3b4-uuid-should-not-leak",
                        "updatedAt": null
                    }
                },
                {
                    "id": "numbered-manga",
                    "attributes": {
                        "title": { "en": "Numbered Manga" },
                        "lastChapter": "  42.5 ",
                        "latestUploadedChapter": "c5d6e7f8-uuid-ignored",
                        "updatedAt": "2025-02-01T08:15:00+00:00"
                    }
                }
            ],
            "total": 150
        }"#;

        let parsed: MangaListResponse =
            serde_json::from_str(json).expect("Should parse manga list response");
        assert_eq!(parsed.total, Some(150));
        let items: Vec<MangaItem> = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, "https://uploads.mangadex.org/covers"))
            .collect();

        assert_eq!(items[0].latest_chapter, None);
        assert_eq!(items[0].updated_at, None);
        assert_eq!(items[1].latest_chapter.as_deref(), Some("42.5"));
        assert_eq!(
            items[1].updated_at.as_deref(),
            Some("2025-02-01T08:15:00+00:00")
        );
    }

    #[tokio::test]
    async fn test_cover_rate_limit_does_not_wait_on_api_rate_limit() {
        let provider = MangaDexProvider::new();
        let _api_guard = provider.last_request.lock().await;
        let result = tokio::time::timeout(
            Duration::from_millis(250),
            provider.cover_rate_limit(),
        )
        .await;
        assert!(
            result.is_ok(),
            "cover_rate_limit must not contend on API last_request mutex"
        );
    }
}
