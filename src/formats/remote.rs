//! Solstice Remote Chapter Container
//!
//! Implements `BookContainer` for streaming chapters directly from MangaDex At-Home network:
//! - Retrieves page URLs via `GET https://api.mangadex.org/at-home/server/{chapter_id}`
//! - Concurrently fetches page images in memory with token refresh retry on HTTP 404 / 410
//! - Writes zero bytes to disk, preserving private/ephemeral streaming
//! - Enforces concurrency limit (max 3 concurrent page downloads) to honor MangaDex rate limits

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use lru::LruCache;
use serde::Deserialize;

use crate::formats::BookContainer;
use crate::sources::{apply_headers, MangaSource};
use crate::types::{EpubSpineItem, PageSource, TocItem};

const USER_AGENT: &str = "Solstice/0.1 (github.com/solstice/reader)";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_HTTP_ATTEMPTS: u32 = 3;
const MAX_RETRY_AFTER_SECS: u64 = 10;
const ERROR_SNIPPET_MAX_CHARS: usize = 300;
const MAX_CACHED_REMOTE_PAGES: usize = 16;

fn new_page_cache() -> Mutex<LruCache<usize, Vec<u8>>> {
    Mutex::new(LruCache::new(
        NonZeroUsize::new(MAX_CACHED_REMOTE_PAGES)
            .expect("MAX_CACHED_REMOTE_PAGES must be non-zero"),
    ))
}

/// Global semaphore limiting concurrent remote page downloads across the pipeline.
static REMOTE_PAGE_SEMAPHORE: OnceLock<tokio::sync::Semaphore> = OnceLock::new();

fn get_remote_semaphore() -> &'static tokio::sync::Semaphore {
    REMOTE_PAGE_SEMAPHORE.get_or_init(|| tokio::sync::Semaphore::new(4))
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    let opt = Option::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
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

#[derive(Debug, Deserialize, Default)]
struct AtHomeResponse {
    #[serde(rename = "baseUrl", default, deserialize_with = "deserialize_null_default")]
    base_url: String,
    #[serde(default)]
    chapter: Option<AtHomeChapterData>,
}

#[derive(Debug, Deserialize, Default)]
struct AtHomeChapterData {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    hash: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    data: Vec<String>,
    #[serde(default, rename = "dataSaver", deserialize_with = "deserialize_null_default")]
    data_saver: Vec<String>,
}

/// Remote chapter container streaming pages directly into memory from a `MangaSource` or MangaDex.
pub struct RemoteChapterContainer {
    client: reqwest::Client,
    auth_client: reqwest::Client,
    chapter_id: String,
    data_saver: bool,
    source: Option<Arc<dyn MangaSource>>,
    page_urls: RwLock<Vec<PageSource>>,
    cached_pages: Mutex<LruCache<usize, Vec<u8>>>,
    cached_dims: RwLock<HashMap<usize, (u32, u32)>>,
    refresh_counter: AtomicUsize,
    refresh_lock: tokio::sync::Mutex<()>,
    in_flight_locks: std::sync::Mutex<HashMap<usize, Arc<tokio::sync::Mutex<()>>>>,
}

impl RemoteChapterContainer {
    fn build_clients() -> (reqwest::Client, reqwest::Client) {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let auth_client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .redirect(crate::sources::same_origin_redirect_policy())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        (client, auth_client)
    }

    /// Opens and initializes a `RemoteChapterContainer` for a given MangaDex chapter ID.
    pub async fn open(chapter_id: &str, data_saver: bool) -> Result<Self> {
        let (client, auth_client) = Self::build_clients();

        let urls = Self::fetch_page_urls(&client, chapter_id, data_saver)
            .await?
            .into_iter()
            .map(PageSource::simple)
            .collect();

        Ok(Self {
            client,
            auth_client,
            chapter_id: chapter_id.to_string(),
            data_saver,
            source: None,
            page_urls: RwLock::new(urls),
            cached_pages: new_page_cache(),
            cached_dims: RwLock::new(HashMap::new()),
            refresh_counter: AtomicUsize::new(0),
            refresh_lock: tokio::sync::Mutex::new(()),
            in_flight_locks: std::sync::Mutex::new(HashMap::new()),
        })
    }

    /// Opens and initializes a `RemoteChapterContainer` using any `MangaSource` connector.
    pub async fn open_from_source(source: Arc<dyn MangaSource>, chapter_id: &str) -> Result<Self> {
        let (client, auth_client) = Self::build_clients();

        let pages = source.fetch_page_urls(chapter_id).await?;
        if pages.is_empty() {
            anyhow::bail!(
                "Chapter '{chapter_id}' on '{}' has 0 hosted pages",
                source.name()
            );
        }

        Ok(Self {
            client,
            auth_client,
            chapter_id: chapter_id.to_string(),
            data_saver: false,
            source: Some(source),
            page_urls: RwLock::new(pages),
            cached_pages: new_page_cache(),
            cached_dims: RwLock::new(HashMap::new()),
            refresh_counter: AtomicUsize::new(0),
            refresh_lock: tokio::sync::Mutex::new(()),
            in_flight_locks: std::sync::Mutex::new(HashMap::new()),
        })
    }

    /// Parses an `AtHomeResponse` into full page image URLs, returning a descriptive error
    /// when the chapter has 0 hosted pages (commonly external publisher chapters).
    fn extract_page_urls(
        data: AtHomeResponse,
        chapter_id: &str,
        data_saver: bool,
    ) -> Result<Vec<String>> {
        let chapter_data = data.chapter.ok_or_else(|| {
            anyhow::anyhow!(
                "Chapter '{chapter_id}' has 0 hosted pages on MangaDex (missing chapter payload; likely externally hosted on an official publisher site)"
            )
        })?;

        if chapter_data.data.is_empty() && chapter_data.data_saver.is_empty() {
            anyhow::bail!(
                "Chapter '{chapter_id}' has 0 hosted pages on MangaDex (likely externally hosted on an official publisher site)"
            );
        }

        let base_url = data.base_url.trim().trim_end_matches('/');
        if base_url.is_empty() {
            anyhow::bail!(
                "MangaDex at-home server returned empty baseUrl for chapter '{chapter_id}'"
            );
        }

        let hash = chapter_data.hash;
        let (mode_path, file_list) = if data_saver && !chapter_data.data_saver.is_empty() {
            ("data-saver", chapter_data.data_saver)
        } else if !chapter_data.data.is_empty() {
            ("data", chapter_data.data)
        } else {
            ("data-saver", chapter_data.data_saver)
        };

        let urls: Vec<String> = file_list
            .into_iter()
            .map(|filename| format!("{base_url}/{mode_path}/{hash}/{filename}"))
            .collect();

        Ok(urls)
    }

    /// Fetches the At-Home server endpoint and builds full page image URLs.
    async fn fetch_page_urls(
        client: &reqwest::Client,
        chapter_id: &str,
        data_saver: bool,
    ) -> Result<Vec<String>> {
        let endpoint = format!("https://api.mangadex.org/at-home/server/{}", chapter_id);

        let mut attempt: u32 = 0;
        loop {
            attempt += 1;

            let resp = match client.get(&endpoint).send().await {
                Ok(r) => r,
                Err(e) => {
                    if attempt < MAX_HTTP_ATTEMPTS && (e.is_timeout() || e.is_connect()) {
                        tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                        continue;
                    }
                    return Err(anyhow::anyhow!(
                        "MangaDex at-home network error for chapter '{chapter_id}' ({endpoint}): {e}"
                    ));
                }
            };

            let status = resp.status();
            let (retry_dur, retry_raw) = parse_retry_after(resp.headers());
            let retry_suffix = format_retry_after_suffix(retry_raw.as_deref());

            if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                let body = resp.text().await.unwrap_or_default();
                if attempt < MAX_HTTP_ATTEMPTS {
                    let wait = retry_dur.unwrap_or_else(|| {
                        Duration::from_secs((u64::from(attempt) * 2).min(MAX_RETRY_AFTER_SECS))
                    });
                    tokio::time::sleep(wait).await;
                    continue;
                }
                let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                return Err(anyhow::anyhow!(
                    "MangaDex at-home server rate-limited (HTTP {status}) for chapter '{chapter_id}'{retry_suffix}: {snippet}"
                ));
            }

            if !status.is_success() {
                let body = resp.text().await.unwrap_or_default();
                if status.is_server_error() && attempt < MAX_HTTP_ATTEMPTS {
                    tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                    continue;
                }
                let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                return Err(anyhow::anyhow!(
                    "MangaDex at-home server failed with HTTP {status} for chapter '{chapter_id}'{retry_suffix}: {snippet}"
                ));
            }

            let body = crate::sources::read_bounded_text(
                resp,
                crate::sources::MAX_FEED_RESPONSE_BYTES,
            )
            .await
            .map_err(|e| {
                anyhow::anyhow!(
                    "Failed reading MangaDex at-home response body for chapter '{chapter_id}': {e}"
                )
            })?;

            let data: AtHomeResponse = serde_json::from_str(&body).map_err(|e| {
                let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                anyhow::anyhow!(
                    "Failed to parse MangaDex at-home JSON for chapter '{chapter_id}': {e} | body: {snippet}"
                )
            })?;

            return Self::extract_page_urls(data, chapter_id, data_saver);
        }
    }

    /// Re-fetches the page URL list to refresh expired tokens on 404/410.
    async fn refresh_urls(&self) -> Result<()> {
        let new_urls = if let Some(source) = &self.source {
            source.fetch_page_urls(&self.chapter_id).await?
        } else {
            Self::fetch_page_urls(&self.client, &self.chapter_id, self.data_saver)
                .await?
                .into_iter()
                .map(PageSource::simple)
                .collect()
        };
        if let Ok(mut lock) = self.page_urls.write() {
            *lock = new_urls;
            self.refresh_counter.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Returns the per-page single-flight mutex so concurrent requests for the same page coalesce.
    fn page_lock(&self, index: usize) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self
            .in_flight_locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        map.entry(index)
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    /// Fetches page bytes asynchronously with automatic 404/410 token refresh and bounded 429/transient retries.
    async fn fetch_page_bytes_async(&self, index: usize) -> Result<Vec<u8>> {
        if let Ok(mut cache) = self.cached_pages.lock() {
            if let Some(bytes) = cache.get(&index) {
                return Ok(bytes.clone());
            }
        }

        let page_lock = self.page_lock(index);
        let _page_guard = page_lock.lock().await;

        if let Ok(mut cache) = self.cached_pages.lock() {
            if let Some(bytes) = cache.get(&index) {
                return Ok(bytes.clone());
            }
        }

        let mut has_refreshed = false;
        let mut attempt: u32 = 0;

        let bytes = loop {
            let (page, refresh_epoch_before) = {
                let guard = self
                    .page_urls
                    .read()
                    .map_err(|e| anyhow::anyhow!("URL lock poisoned: {e}"))?;
                let p = guard.get(index).cloned().ok_or_else(|| {
                    anyhow::anyhow!("Page index {index} out of bounds (len {})", guard.len())
                })?;
                (p, self.refresh_counter.load(Ordering::SeqCst))
            };
            let url = page.url.clone();

            // Acquire rate-limiting permit (max 4 concurrent page fetches) for this request
            let sem = get_remote_semaphore();
            let permit = sem.acquire().await.ok();

            let active_client = if page.headers.is_empty() {
                &self.client
            } else {
                &self.auth_client
            };

            let req_res = apply_headers(active_client.get(&url), &page.headers)
                .send()
                .await;

            match req_res {
                Ok(resp) => {
                    let status = resp.status();
                    let (retry_dur, retry_raw) = parse_retry_after(resp.headers());
                    let retry_suffix = format_retry_after_suffix(retry_raw.as_deref());

                    if status.is_success() {
                        match crate::sources::read_bounded_bytes(
                            resp,
                            crate::sources::MAX_IMAGE_RESPONSE_BYTES,
                        )
                        .await
                        {
                            Ok(b) => break b,
                            Err(e) => {
                                drop(permit);
                                attempt += 1;
                                if attempt < MAX_HTTP_ATTEMPTS {
                                    tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                                    continue;
                                }
                                return Err(anyhow::anyhow!(
                                    "Failed reading page {} bytes from '{url}': {e}",
                                    index + 1
                                ));
                            }
                        }
                    }

                    if (status == reqwest::StatusCode::NOT_FOUND
                        || status == reqwest::StatusCode::GONE)
                        && !has_refreshed
                    {
                        drop(permit);
                        has_refreshed = true;
                        let _guard = self.refresh_lock.lock().await;
                        if self.refresh_counter.load(Ordering::SeqCst) == refresh_epoch_before {
                            self.refresh_urls().await.map_err(|e| {
                                anyhow::anyhow!(
                                    "Page {} returned HTTP {status} and at-home URL refresh failed for chapter '{}': {e}",
                                    index + 1,
                                    self.chapter_id
                                )
                            })?;
                        }
                        continue;
                    }

                    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                        let body = resp.text().await.unwrap_or_default();
                        drop(permit);
                        attempt += 1;
                        if attempt < MAX_HTTP_ATTEMPTS {
                            let wait = retry_dur.unwrap_or_else(|| {
                                Duration::from_secs((u64::from(attempt) * 2).min(MAX_RETRY_AFTER_SECS))
                            });
                            tokio::time::sleep(wait).await;
                            continue;
                        }
                        let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                        return Err(anyhow::anyhow!(
                            "Remote page {} rate-limited (HTTP {status}) for '{url}'{retry_suffix}: {snippet}",
                            index + 1
                        ));
                    }

                    let body = resp.text().await.unwrap_or_default();
                    drop(permit);
                    attempt += 1;
                    if status.is_server_error() && attempt < MAX_HTTP_ATTEMPTS {
                        tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                        continue;
                    }
                    let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                    return Err(anyhow::anyhow!(
                        "Remote page {} failed with HTTP {status} for '{url}'{retry_suffix}: {snippet}",
                        index + 1
                    ));
                }
                Err(e) => {
                    drop(permit);
                    attempt += 1;
                    if attempt < MAX_HTTP_ATTEMPTS && (e.is_timeout() || e.is_connect()) {
                        tokio::time::sleep(Duration::from_millis(500 * u64::from(attempt))).await;
                        continue;
                    }
                    return Err(anyhow::anyhow!(
                        "Remote page {} network error for '{url}': {e}",
                        index + 1
                    ));
                }
            }
        };

        // Sniff dimensions from magic bytes (never relies on URL file extensions)
        if let Some((w, h)) = Self::sniff_dimensions(&bytes) {
            if let Ok(mut dims) = self.cached_dims.write() {
                dims.insert(index, (w, h));
            }
        }

        if let Ok(mut cache) = self.cached_pages.lock() {
            cache.put(index, bytes.clone());
        }

        Ok(bytes)
    }

    /// Sniffs image width and height from raw bytes without full raster decode or URL extensions.
    fn sniff_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
        if let Ok(reader) = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format() {
            if let Ok(dims) = reader.into_dimensions() {
                return Some(dims);
            }
        }
        None
    }
}

impl BookContainer for RemoteChapterContainer {
    fn page_count(&self) -> usize {
        self.page_urls.read().map(|urls| urls.len()).unwrap_or(0)
    }

    fn load_page_bytes(&self, index: usize) -> Result<Vec<u8>> {
        // Return from in-memory LRU cache if already downloaded
        if let Ok(mut cache) = self.cached_pages.lock() {
            if let Some(bytes) = cache.get(&index) {
                return Ok(bytes.clone());
            }
        }

        // Fetch over HTTP via tokio runtime without ever panicking in CurrentThread runtimes
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread {
                return tokio::task::block_in_place(|| {
                    handle.block_on(self.fetch_page_bytes_async(index))
                });
            }
        }

        std::thread::scope(|s| {
            s.spawn(|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| {
                        anyhow::anyhow!("Failed to build Tokio runtime for remote page fetch: {e}")
                    })?;
                rt.block_on(self.fetch_page_bytes_async(index))
            })
            .join()
            .map_err(|_| anyhow::anyhow!("Remote page fetch worker thread panicked"))?
        })
    }

    fn load_cover_bytes(&self) -> Result<Option<Vec<u8>>> {
        if self.page_count() > 0 {
            self.load_page_bytes(0).map(Some)
        } else {
            Ok(None)
        }
    }

    fn get_page_dimensions(&self, index: usize) -> Result<(u32, u32)> {
        if let Ok(dims) = self.cached_dims.read() {
            if let Some(&(w, h)) = dims.get(&index) {
                return Ok((w, h));
            }
        }

        // Default estimate if not yet fetched
        Ok((800, 1200))
    }

    fn is_spread(&self, index: usize) -> bool {
        if let Ok(dims) = self.cached_dims.read() {
            if let Some(&(w, h)) = dims.get(&index) {
                return w > h;
            }
        }
        false
    }

    fn toc(&self) -> Vec<TocItem> {
        Vec::new()
    }

    fn load_epub_spine(&self, _index: usize) -> Result<EpubSpineItem> {
        anyhow::bail!("Remote chapter stream does not support EPUB spines")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_remote_container_initial_properties() {
        let (client, auth_client) = RemoteChapterContainer::build_clients();
        let container = RemoteChapterContainer {
            chapter_id: "test-ch-123".to_string(),
            client,
            auth_client,
            data_saver: false,
            source: None,
            page_urls: RwLock::new(vec![
                PageSource::simple("https://uploads.mangadex.org/data/hash/page1.jpg".to_string()),
                PageSource::simple("https://uploads.mangadex.org/data/hash/page2.jpg".to_string()),
                PageSource::simple("https://uploads.mangadex.org/data/hash/page3.jpg".to_string()),
            ]),
            cached_pages: new_page_cache(),
            cached_dims: RwLock::new(HashMap::new()),
            refresh_counter: AtomicUsize::new(0),
            refresh_lock: tokio::sync::Mutex::new(()),
            in_flight_locks: std::sync::Mutex::new(HashMap::new()),
        };

        assert_eq!(container.page_count(), 3);
        assert_eq!(container.get_page_dimensions(0).unwrap(), (800, 1200));
        assert!(!container.is_spread(0));
        assert!(container.toc().is_empty());
        assert!(container.load_epub_spine(0).is_err());

        // Test dimension caching & spread detection
        if let Ok(mut dims) = container.cached_dims.write() {
            dims.insert(1, (1600, 1200));
        }
        assert!(container.is_spread(1));
    }

    #[test]
    fn test_extract_page_urls_empty_returns_descriptive_error() {
        let resp: AtHomeResponse = serde_json::from_str(
            r#"{
                "baseUrl": "https://uploads.mangadex.org",
                "chapter": {
                    "hash": "abc",
                    "data": [],
                    "dataSaver": []
                }
            }"#,
        )
        .expect("Should deserialize empty at-home response");

        let err = RemoteChapterContainer::extract_page_urls(resp, "ext-ch-1", false)
            .expect_err("Empty chapter should error");
        let msg = err.to_string();
        assert!(msg.contains("0 hosted pages"), "Unexpected error: {msg}");
        assert!(msg.contains("externally hosted"), "Unexpected error: {msg}");
    }

    #[test]
    fn test_sniff_dimensions_from_raw_png_bytes() {
        // Minimal valid 1x1 PNG encoded via image crate
        let img = image::RgbaImage::new(2, 3);
        let mut buf = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut buf);
        img.write_to(&mut cursor, image::ImageFormat::Png)
            .expect("Encode test PNG");

        assert_eq!(RemoteChapterContainer::sniff_dimensions(&buf), Some((2, 3)));
    }

    #[test]
    fn test_page_lock_deduplicates_per_index() {
        let (client, auth_client) = RemoteChapterContainer::build_clients();
        let container = RemoteChapterContainer {
            chapter_id: "test-ch-lock".to_string(),
            client,
            auth_client,
            data_saver: false,
            source: None,
            page_urls: RwLock::new(vec![
                PageSource::simple("https://example.com/1.png".to_string()),
                PageSource::simple("https://example.com/2.png".to_string()),
            ]),
            cached_pages: new_page_cache(),
            cached_dims: RwLock::new(HashMap::new()),
            refresh_counter: AtomicUsize::new(0),
            refresh_lock: tokio::sync::Mutex::new(()),
            in_flight_locks: std::sync::Mutex::new(HashMap::new()),
        };

        assert!(Arc::ptr_eq(&container.page_lock(0), &container.page_lock(0)));
        assert!(!Arc::ptr_eq(&container.page_lock(0), &container.page_lock(1)));
    }

    #[test]
    fn test_cached_pages_lru_evicts_beyond_cap() {
        let (client, auth_client) = RemoteChapterContainer::build_clients();
        let container = RemoteChapterContainer {
            chapter_id: "test-ch-lru".to_string(),
            client,
            auth_client,
            data_saver: false,
            source: None,
            page_urls: RwLock::new(Vec::new()),
            cached_pages: new_page_cache(),
            cached_dims: RwLock::new(HashMap::new()),
            refresh_counter: AtomicUsize::new(0),
            refresh_lock: tokio::sync::Mutex::new(()),
            in_flight_locks: std::sync::Mutex::new(HashMap::new()),
        };

        {
            let mut cache = container.cached_pages.lock().expect("cache lock");
            for idx in 0..25usize {
                cache.put(idx, vec![idx as u8; 16]);
                assert!(
                    cache.len() <= MAX_CACHED_REMOTE_PAGES,
                    "LRU cache exceeded capacity cap ({})",
                    MAX_CACHED_REMOTE_PAGES
                );
            }
            assert_eq!(cache.len(), MAX_CACHED_REMOTE_PAGES);
            // Pages 0..9 should have been evicted; pages 9..25 should remain cached
            for evicted in 0..9usize {
                assert!(
                    cache.peek(&evicted).is_none(),
                    "Expected older page {evicted} to be evicted"
                );
            }
            for kept in 9..25usize {
                assert!(
                    cache.peek(&kept).is_some(),
                    "Expected recent page {kept} to remain in LRU cache"
                );
            }
        }
    }

    #[test]
    fn test_load_page_bytes_from_current_thread_runtime_does_not_panic() {
        use std::io::{Read, Write};

        // Build a valid tiny PNG for a real local HTTP response
        let img = image::RgbaImage::new(2, 3);
        let mut png_bytes = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .expect("Encode test PNG");

        // Serve one HTTP response on a dedicated OS thread so blocking CurrentThread cannot deadlock
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("mock server addr");
        let response_body = png_bytes.clone();
        let server_thread = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0u8; 512];
                let _ = stream.read(&mut req_buf);
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n",
                    response_body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&response_body);
            }
        });

        let (client, auth_client) = RemoteChapterContainer::build_clients();
        let container = RemoteChapterContainer {
            chapter_id: "test-ch-current-thread".to_string(),
            client,
            auth_client,
            data_saver: false,
            source: None,
            page_urls: RwLock::new(vec![PageSource::simple(format!(
                "http://{addr}/page0.png"
            ))]),
            cached_pages: new_page_cache(),
            cached_dims: RwLock::new(HashMap::new()),
            refresh_counter: AtomicUsize::new(0),
            refresh_lock: tokio::sync::Mutex::new(()),
            in_flight_locks: std::sync::Mutex::new(HashMap::new()),
        };

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build current-thread runtime");

        rt.block_on(async {
            // Uncached out-of-bounds fetch inside CurrentThread runtime must return Err, not panic
            let oob = container.load_page_bytes(99);
            assert!(oob.is_err(), "Out-of-bounds page should return Err");

            // Uncached HTTP fetch inside CurrentThread runtime must succeed without block_in_place panic
            let fetched = container
                .load_page_bytes(0)
                .expect("HTTP fetch inside CurrentThread runtime should succeed");
            assert_eq!(fetched, png_bytes);
            assert_eq!(container.get_page_dimensions(0).unwrap(), (2, 3));

            // Subsequent fetch hits LRU cache cleanly
            let cached = container
                .load_page_bytes(0)
                .expect("Cached fetch inside CurrentThread runtime should succeed");
            assert_eq!(cached, png_bytes);
        });

        let _ = server_thread.join();
    }
}
