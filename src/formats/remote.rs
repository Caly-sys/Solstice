//! Solstice Remote Chapter Container
//!
//! Implements `BookContainer` for streaming chapters directly from MangaDex At-Home network:
//! - Retrieves page URLs via `GET https://api.mangadex.org/at-home/server/{chapter_id}`
//! - Concurrently fetches page images in memory with token refresh retry on HTTP 404 / 410
//! - Writes zero bytes to disk, preserving private/ephemeral streaming
//! - Enforces concurrency limit (max 3 concurrent page downloads) to honor MangaDex rate limits

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::formats::BookContainer;
use crate::types::{EpubSpineItem, TocItem};

const USER_AGENT: &str = "Solstice/0.1 (github.com/solstice/reader)";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Global semaphore limiting concurrent remote page downloads to 3 across the pipeline.
static REMOTE_PAGE_SEMAPHORE: OnceLock<tokio::sync::Semaphore> = OnceLock::new();

fn get_remote_semaphore() -> &'static tokio::sync::Semaphore {
    REMOTE_PAGE_SEMAPHORE.get_or_init(|| tokio::sync::Semaphore::new(3))
}

#[derive(Debug, Deserialize, Default)]
struct AtHomeResponse {
    #[serde(rename = "baseUrl", default)]
    base_url: String,
    chapter: Option<AtHomeChapterData>,
}

#[derive(Debug, Deserialize, Default)]
struct AtHomeChapterData {
    #[serde(default)]
    hash: String,
    #[serde(default)]
    data: Vec<String>,
    #[serde(default, rename = "dataSaver")]
    data_saver: Vec<String>,
}

/// Remote chapter container streaming pages directly into memory from MangaDex.
pub struct RemoteChapterContainer {
    client: reqwest::Client,
    chapter_id: String,
    data_saver: bool,
    page_urls: RwLock<Vec<String>>,
    cached_pages: RwLock<HashMap<usize, Vec<u8>>>,
    cached_dims: RwLock<HashMap<usize, (u32, u32)>>,
    refresh_counter: AtomicUsize,
}

impl RemoteChapterContainer {
    /// Opens and initializes a `RemoteChapterContainer` for a given MangaDex chapter ID.
    pub async fn open(chapter_id: &str, data_saver: bool) -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let urls = Self::fetch_page_urls(&client, chapter_id, data_saver).await?;

        Ok(Self {
            client,
            chapter_id: chapter_id.to_string(),
            data_saver,
            page_urls: RwLock::new(urls),
            cached_pages: RwLock::new(HashMap::new()),
            cached_dims: RwLock::new(HashMap::new()),
            refresh_counter: AtomicUsize::new(0),
        })
    }

    /// Fetches the At-Home server endpoint and builds full page image URLs.
    async fn fetch_page_urls(
        client: &reqwest::Client,
        chapter_id: &str,
        data_saver: bool,
    ) -> Result<Vec<String>> {
        let endpoint = format!("https://api.mangadex.org/at-home/server/{}", chapter_id);

        let resp = client
            .get(&endpoint)
            .send()
            .await
            .with_context(|| format!("Failed to request MangaDex at-home server for chapter '{chapter_id}'"))?;

        let resp = resp
            .error_for_status()
            .with_context(|| format!("MangaDex at-home server error for chapter '{chapter_id}'"))?;

        let data: AtHomeResponse = resp
            .json()
            .await
            .with_context(|| format!("Failed to parse at-home response for chapter '{chapter_id}'"))?;

        let chapter_data = data
            .chapter
            .ok_or_else(|| anyhow::anyhow!("Missing chapter data in at-home response for '{chapter_id}'"))?;

        let base_url = data.base_url.trim_end_matches('/');
        let hash = chapter_data.hash;
        let (mode_path, file_list) = if data_saver && !chapter_data.data_saver.is_empty() {
            ("data-saver", chapter_data.data_saver)
        } else if !chapter_data.data.is_empty() {
            ("data", chapter_data.data)
        } else if !chapter_data.data_saver.is_empty() {
            ("data-saver", chapter_data.data_saver)
        } else {
            ("data", chapter_data.data)
        };

        let urls: Vec<String> = file_list
            .into_iter()
            .map(|filename| format!("{base_url}/{mode_path}/{hash}/{filename}"))
            .collect();

        Ok(urls)
    }

    /// Re-fetches the at-home server endpoint to refresh expired tokens on 404/410.
    async fn refresh_urls(&self) -> Result<()> {
        let new_urls = Self::fetch_page_urls(&self.client, &self.chapter_id, self.data_saver).await?;
        if let Ok(mut lock) = self.page_urls.write() {
            *lock = new_urls;
            self.refresh_counter.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }

    /// Fetches page bytes asynchronously with automatic 404/410 token refresh retry.
    async fn fetch_page_bytes_async(&self, index: usize) -> Result<Vec<u8>> {
        let url = {
            let guard = self
                .page_urls
                .read()
                .map_err(|e| anyhow::anyhow!("URL lock poisoned: {e}"))?;
            guard
                .get(index)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Page index {index} out of bounds (len {})", guard.len()))?
        };

        // Acquire rate-limiting permit (max 3 concurrent page fetches)
        let sem = get_remote_semaphore();
        let _permit = sem.acquire().await.ok();

        let req_res = self.client.get(&url).send().await;

        let resp = match req_res {
            Ok(resp) if resp.status() == reqwest::StatusCode::NOT_FOUND || resp.status() == reqwest::StatusCode::GONE => {
                // Token or node expired: refresh URLs and retry once
                let _ = self.refresh_urls().await;
                let refreshed_url = {
                    let guard = self.page_urls.read().map_err(|e| anyhow::anyhow!("Lock poisoned: {e}"))?;
                    guard.get(index).cloned().unwrap_or(url)
                };
                self.client.get(&refreshed_url).send().await?
            }
            res => res?,
        };

        let resp = resp.error_for_status()?;
        let bytes = resp.bytes().await?.to_vec();

        // Sniff dimensions and update caches in memory
        if let Some((w, h)) = Self::sniff_dimensions(&bytes) {
            if let Ok(mut dims) = self.cached_dims.write() {
                dims.insert(index, (w, h));
            }
        }

        if let Ok(mut cache) = self.cached_pages.write() {
            cache.insert(index, bytes.clone());
        }

        Ok(bytes)
    }

    /// Sniffs image width and height from raw bytes without full raster decode.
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
        // Return from in-memory cache if already downloaded
        if let Ok(cache) = self.cached_pages.read() {
            if let Some(bytes) = cache.get(&index) {
                return Ok(bytes.clone());
            }
        }

        // Fetch over HTTP via tokio runtime
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            tokio::task::block_in_place(|| handle.block_on(self.fetch_page_bytes_async(index)))
        } else {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            rt.block_on(self.fetch_page_bytes_async(index))
        }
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
        let container = RemoteChapterContainer {
            chapter_id: "test-ch-123".to_string(),
            client: reqwest::Client::new(),
            data_saver: false,
            page_urls: RwLock::new(vec![
                "https://uploads.mangadex.org/data/hash/page1.jpg".to_string(),
                "https://uploads.mangadex.org/data/hash/page2.jpg".to_string(),
                "https://uploads.mangadex.org/data/hash/page3.jpg".to_string(),
            ]),
            cached_pages: RwLock::new(HashMap::new()),
            cached_dims: RwLock::new(HashMap::new()),
            refresh_counter: AtomicUsize::new(0),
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
}
