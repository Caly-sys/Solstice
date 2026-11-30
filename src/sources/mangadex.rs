//! MangaDex Source Provider Implementation
//!
//! Provides integration with the MangaDex REST API v5.
//! Features automatic rate limiting (200ms inter-request delay), robust JSON parsing
//! with graceful fallbacks for missing/localized fields, and local cover thumbnail caching.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Deserialize;
use tokio::sync::Mutex;

use super::SourceProvider;
use crate::types::{ChapterItem, MangaDetail, MangaItem};

const DEFAULT_API_BASE: &str = "https://api.mangadex.org";
const DEFAULT_UPLOADS_BASE: &str = "https://uploads.mangadex.org";
const USER_AGENT: &str = "Solstice/0.1 (github.com/solstice/reader)";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const RATE_LIMIT_DELAY: Duration = Duration::from_millis(200);

static COVER_DOWNLOAD_SEMAPHORE: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();

/// Provider implementation for MangaDex (https://mangadex.org)
pub struct MangaDexProvider {
    client: reqwest::Client,
    base_url: String,
    cover_base_url: String,
    preferred_language: std::sync::RwLock<String>,
    last_request: Arc<Mutex<Option<Instant>>>,
    min_request_interval: Duration,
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

    /// Sleep briefly if requests are sent faster than the allowed rate limit (200ms).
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
        let file_path = cache_dir.join(format!("{}.jpg", manga_id));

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

        // Limit concurrent cover image fetches with a Semaphore (max 4 concurrent requests)
        let sem = COVER_DOWNLOAD_SEMAPHORE.get_or_init(|| tokio::sync::Semaphore::new(4));
        let _permit = sem.acquire().await.ok();

        // Retry once on 429 / timeout with a 1-second backoff
        let mut attempts = 0;
        let bytes = loop {
            attempts += 1;
            self.rate_limit().await;

            let req_res = self.client.get(cover_url).send().await;
            match req_res {
                Ok(resp) => {
                    if resp.status() == reqwest::StatusCode::TOO_MANY_REQUESTS && attempts <= 2 {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                    match resp.error_for_status() {
                        Ok(success_resp) => match success_resp.bytes().await {
                            Ok(b) => break b,
                            Err(_e) if attempts <= 2 => {
                                tokio::time::sleep(Duration::from_secs(1)).await;
                                continue;
                            }
                            Err(e) => {
                                return Err(e).with_context(|| {
                                    format!("Failed to read cover bytes for '{}'", manga_id)
                                });
                            }
                        },
                        Err(_e) if attempts <= 2 => {
                            tokio::time::sleep(Duration::from_secs(1)).await;
                            continue;
                        }
                        Err(e) => {
                            return Err(e).with_context(|| {
                                format!("MangaDex cover download returned HTTP error for '{}'", cover_url)
                            });
                        }
                    }
                }
                Err(_e) if attempts <= 2 => {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
                Err(e) => {
                    return Err(e).with_context(|| {
                        format!("Failed to download cover from '{}'", cover_url)
                    });
                }
            }
        };

        if let Some(parent) = file_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .with_context(|| format!("Failed to create cache directory '{:?}'", parent))?;
        }

        tokio::fs::write(&file_path, &bytes)
            .await
            .with_context(|| format!("Failed to write cover cache file '{:?}'", file_path))?;

        Ok(file_path)
    }

    /// Helper to fetch a single manga metadata item.
    async fn fetch_single_manga(&self, manga_id: &str) -> Result<MangaItem> {
        self.rate_limit().await;

        let url = format!("{}/manga/{}", self.base_url, manga_id);
        let params = [
            ("includes[]", "cover_art"),
            ("includes[]", "author"),
            ("includes[]", "artist"),
        ];

        let response = self
            .client
            .get(&url)
            .query(&params)
            .send()
            .await
            .with_context(|| format!("Failed to fetch manga '{}' from MangaDex", manga_id))?;

        let response = response
            .error_for_status()
            .with_context(|| format!("MangaDex returned error for manga '{}'", manga_id))?;

        let parsed: SingleMangaResponse = response
            .json()
            .await
            .with_context(|| format!("Failed to parse JSON for manga '{}'", manga_id))?;

        let data = parsed
            .data
            .ok_or_else(|| anyhow::anyhow!("No data found in MangaDex response for '{}'", manga_id))?;

        Ok(parse_manga_data(data, &self.cover_base_url))
    }
}

impl Default for MangaDexProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait::async_trait]
impl SourceProvider for MangaDexProvider {
    fn name(&self) -> &'static str {
        "mangadex"
    }

    async fn get_popular(&self, page: u32) -> Result<Vec<MangaItem>> {
        self.rate_limit().await;

        let offset = if page <= 1 { 0 } else { (page - 1) * 24 };
        let offset_str = offset.to_string();

        let url = format!("{}/manga", self.base_url);
        let params = [
            ("limit", "24"),
            ("offset", &offset_str),
            ("includes[]", "cover_art"),
            ("includes[]", "author"),
            ("includes[]", "artist"),
            ("order[followedCount]", "desc"),
            ("contentRating[]", "safe"),
            ("contentRating[]", "suggestive"),
        ];

        let response = self
            .client
            .get(&url)
            .query(&params)
            .send()
            .await
            .context("Failed to request popular manga from MangaDex")?;

        let response = response
            .error_for_status()
            .context("MangaDex API returned error status for popular manga")?;

        let parsed: MangaListResponse = response
            .json()
            .await
            .context("Failed to parse MangaDex popular manga response")?;

        let items = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, &self.cover_base_url))
            .collect();

        Ok(items)
    }

    async fn get_latest(&self, page: u32) -> Result<Vec<MangaItem>> {
        self.rate_limit().await;

        let offset = if page <= 1 { 0 } else { (page - 1) * 24 };
        let offset_str = offset.to_string();

        let url = format!("{}/manga", self.base_url);
        let params = [
            ("limit", "24"),
            ("offset", &offset_str),
            ("includes[]", "cover_art"),
            ("includes[]", "author"),
            ("includes[]", "artist"),
            ("order[latestUploadedChapter]", "desc"),
            ("contentRating[]", "safe"),
            ("contentRating[]", "suggestive"),
        ];

        let response = self
            .client
            .get(&url)
            .query(&params)
            .send()
            .await
            .context("Failed to request latest manga from MangaDex")?;

        let response = response
            .error_for_status()
            .context("MangaDex API returned error status for latest manga")?;

        let parsed: MangaListResponse = response
            .json()
            .await
            .context("Failed to parse MangaDex latest manga response")?;

        let items = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, &self.cover_base_url))
            .collect();

        Ok(items)
    }

    async fn search(&self, query: &str, page: u32) -> Result<Vec<MangaItem>> {
        self.rate_limit().await;

        let offset = if page <= 1 { 0 } else { (page - 1) * 24 };
        let offset_str = offset.to_string();

        let url = format!("{}/manga", self.base_url);
        let params = [
            ("limit", "24"),
            ("offset", &offset_str),
            ("includes[]", "cover_art"),
            ("includes[]", "author"),
            ("includes[]", "artist"),
            ("title", query),
            ("contentRating[]", "safe"),
            ("contentRating[]", "suggestive"),
        ];

        let response = self
            .client
            .get(&url)
            .query(&params)
            .send()
            .await
            .with_context(|| format!("Failed to search manga for query '{}'", query))?;

        let response = response
            .error_for_status()
            .with_context(|| format!("MangaDex API returned error status for search '{}'", query))?;

        let parsed: MangaListResponse = response
            .json()
            .await
            .with_context(|| format!("Failed to parse MangaDex search response for '{}'", query))?;

        let items = parsed
            .data
            .into_iter()
            .map(|d| parse_manga_data(d, &self.cover_base_url))
            .collect();

        Ok(items)
    }

    async fn get_manga_details(&self, manga_id: &str) -> Result<MangaDetail> {
        let item = self.fetch_single_manga(manga_id).await?;
        let chapters = self.get_chapters(manga_id, None).await?;

        Ok(MangaDetail { item, chapters })
    }

    async fn get_chapters(&self, manga_id: &str, lang: Option<&str>) -> Result<Vec<ChapterItem>> {
        let language = lang
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.preferred_language());
        let url = format!("{}/manga/{}/feed", self.base_url, manga_id);

        let mut chapters = Vec::new();
        let mut offset: usize = 0;

        loop {
            if offset >= 2000 {
                break;
            }

            self.rate_limit().await;

            let offset_str = offset.to_string();
            let params = [
                ("limit", "100"),
                ("offset", offset_str.as_str()),
                ("translatedLanguage[]", language.as_str()),
                ("order[chapter]", "asc"),
                ("contentRating[]", "safe"),
                ("contentRating[]", "suggestive"),
            ];

            let response = self
                .client
                .get(&url)
                .query(&params)
                .send()
                .await
                .with_context(|| format!("Failed to fetch chapters for manga '{}'", manga_id))?;

            let response = response
                .error_for_status()
                .with_context(|| format!("MangaDex API returned error for chapters feed of '{}'", manga_id))?;

            let parsed: ChapterFeedResponse = response
                .json()
                .await
                .with_context(|| format!("Failed to parse chapter feed JSON for manga '{}'", manga_id))?;

            let fetched_count = parsed.data.len();
            let total = parsed.total.unwrap_or(0);

            chapters.extend(
                parsed
                    .data
                    .into_iter()
                    .map(|d| parse_chapter_data(d, manga_id)),
            );

            if fetched_count < 100 || (total > 0 && offset + fetched_count >= total) {
                break;
            }

            offset += 100;
        }

        Ok(chapters)
    }

    async fn get_page_urls(&self, chapter_id: &str) -> Result<Vec<String>> {
        self.rate_limit().await;

        let url = format!("{}/at-home/server/{}", self.base_url, chapter_id);

        let response = self
            .client
            .get(&url)
            .send()
            .await
            .with_context(|| format!("Failed to request at-home server for chapter '{}'", chapter_id))?;

        let response = response
            .error_for_status()
            .with_context(|| format!("MangaDex at-home API returned error for chapter '{}'", chapter_id))?;

        let parsed: AtHomeResponse = response
            .json()
            .await
            .with_context(|| format!("Failed to parse at-home response for chapter '{}'", chapter_id))?;

        Ok(parse_at_home_data(parsed))
    }
}

// ============================================================================
// DTOs & PARSING HELPERS
// ============================================================================

#[derive(Debug, Deserialize, Default)]
struct MangaListResponse {
    #[serde(default)]
    data: Vec<MangaData>,
}

#[derive(Debug, Deserialize, Default)]
struct SingleMangaResponse {
    #[serde(default)]
    data: Option<MangaData>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct MangaData {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub item_type: String,
    #[serde(default)]
    pub attributes: MangaAttributes,
    #[serde(default)]
    pub relationships: Vec<Relationship>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct MangaAttributes {
    #[serde(default)]
    pub title: HashMap<String, String>,
    #[serde(default, rename = "altTitles")]
    pub alt_titles: Vec<HashMap<String, String>>,
    #[serde(default)]
    pub description: HashMap<String, String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub tags: Vec<TagData>,
    #[serde(default, rename = "latestUploadedChapter")]
    pub latest_uploaded_chapter: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct TagData {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub attributes: TagAttributes,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct TagAttributes {
    #[serde(default)]
    pub name: HashMap<String, String>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct Relationship {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub rel_type: String,
    #[serde(default)]
    pub attributes: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct ChapterFeedResponse {
    #[serde(default)]
    pub data: Vec<ChapterData>,
    #[serde(default)]
    pub total: Option<usize>,
}

#[derive(Debug, Deserialize, Default)]
#[allow(dead_code)]
pub(crate) struct ChapterData {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub item_type: String,
    #[serde(default)]
    pub attributes: ChapterAttributes,
    #[serde(default)]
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
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct AtHomeResponse {
    #[serde(rename = "baseUrl", default)]
    pub base_url: String,
    #[serde(default)]
    pub chapter: Option<AtHomeChapterData>,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct AtHomeChapterData {
    #[serde(default)]
    pub hash: String,
    #[serde(default)]
    pub data: Vec<String>,
    #[serde(default, rename = "dataSaver")]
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

    MangaItem {
        id: manga_id,
        source: "mangadex".to_string(),
        title,
        author,
        cover_url,
        description,
        status,
        tags,
        latest_chapter: data.attributes.latest_uploaded_chapter,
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

    ChapterItem {
        id: data.id,
        manga_id: manga_id.to_string(),
        chapter_number,
        title,
        language,
        publish_date,
        downloaded: false,
        read: false,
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
        assert_eq!(item1.latest_chapter, Some("chapter-uuid-999".to_string()));
        assert!(!item1.in_library);

        // Item 2 (tests alt_titles fallback and missing cover)
        let item2 = &items[1];
        assert_eq!(item2.id, "b2c3d4e5-f6a7-8901-bcde-f12345678901");
        assert_eq!(item2.title, "Chainsaw Man");
        assert_eq!(item2.status, "completed");
        assert_eq!(item2.cover_url, "");
        assert_eq!(item2.description, "");
        assert!(item2.tags.is_empty());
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
}
