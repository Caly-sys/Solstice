//! Solstice Chapter Downloader & CBZ Packer
//!
//! Mihon-style concurrent chapter downloader with automatic CBZ packaging,
//! SQLite library indexing, and cover thumbnail caching.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::Notify;

use crate::db::Database;
use crate::sources::{apply_headers, MangaSource, SourceRegistry};
use crate::types::{BookFormat, BookMetadata, ChapterItem, DownloadStatus, DownloadTask};

/// Default concurrency limit for downloading page images within an active chapter.
const DEFAULT_CONCURRENT_PAGE_DOWNLOADS: usize = 4;
const MAX_PAGE_ATTEMPTS: u32 = 3;
const MAX_RETRY_AFTER_SECS: u64 = 10;
const ERROR_SNIPPET_MAX_CHARS: usize = 300;

fn page_retry_backoff(attempt: u32) -> Duration {
    match attempt {
        0 | 1 => Duration::from_millis(500),
        2 => Duration::from_millis(1500),
        _ => Duration::from_millis(3000),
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

/// Internal shared state of the Downloader.
struct DownloaderInner {
    db: Database,
    download_dir: Mutex<PathBuf>,
    tasks: Mutex<Vec<DownloadTask>>,
    providers: Mutex<HashMap<String, Arc<dyn MangaSource>>>,
    source_registry: Mutex<Option<Arc<std::sync::RwLock<SourceRegistry>>>>,
    notify: Arc<Notify>,
    interrupt_notify: Notify,
    client: reqwest::Client,
    auth_client: reqwest::Client,
    max_concurrent_pages: AtomicUsize,
}

/// Mihon-style Chapter Downloader and CBZ Packer.
#[derive(Clone)]
pub struct Downloader {
    inner: Arc<DownloaderInner>,
}

impl Downloader {
    /// Creates a new `Downloader` and spawns its asynchronous worker task.
    pub fn new(db: Database, download_dir: PathBuf) -> Self {
        let client = reqwest::Client::builder()
            .user_agent("Solstice/0.1 (github.com/solstice/reader)")
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let auth_client = reqwest::Client::builder()
            .user_agent("Solstice/0.1 (github.com/solstice/reader)")
            .redirect(crate::sources::same_origin_redirect_policy())
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let initial_tasks = db.load_download_tasks().unwrap_or_default();

        let inner = Arc::new(DownloaderInner {
            db,
            download_dir: Mutex::new(download_dir),
            tasks: Mutex::new(initial_tasks),
            providers: Mutex::new(HashMap::new()),
            source_registry: Mutex::new(None),
            notify: Arc::new(Notify::new()),
            interrupt_notify: Notify::new(),
            client,
            auth_client,
            max_concurrent_pages: AtomicUsize::new(DEFAULT_CONCURRENT_PAGE_DOWNLOADS),
        });

        let downloader = Self {
            inner: inner.clone(),
        };

        tokio::spawn(async move {
            worker_loop(inner).await;
        });

        downloader
    }

    /// Attaches the shared `SourceRegistry` so paused/persisted tasks can resume across custom sources.
    pub fn set_source_registry(&self, registry: Arc<std::sync::RwLock<SourceRegistry>>) {
        if let Ok(mut guard) = self.inner.source_registry.lock() {
            *guard = Some(registry);
        }
    }

    /// Enqueues a chapter for download.
    /// If the task is already pending or downloading, this is a no-op.
    /// If the task was previously paused or failed, its state is reset to `Pending`.
    pub fn enqueue(
        &self,
        manga_id: &str,
        manga_title: &str,
        chapter: &ChapterItem,
        provider: Arc<dyn MangaSource>,
    ) -> anyhow::Result<()> {
        let mut tasks = self
            .inner
            .tasks
            .lock()
            .map_err(|e| anyhow::anyhow!("Tasks lock poisoned: {e}"))?;
        let mut providers = self
            .inner
            .providers
            .lock()
            .map_err(|e| anyhow::anyhow!("Providers lock poisoned: {e}"))?;

        if let Some(existing) = tasks.iter_mut().find(|t| t.id == chapter.id) {
            let task_to_persist = match existing.status {
                DownloadStatus::Failed(_) | DownloadStatus::Paused => {
                    existing.status = DownloadStatus::Pending;
                    if !chapter.source_id.trim().is_empty() {
                        existing.source_id = chapter.source_id.clone();
                    }
                    providers.insert(chapter.id.clone(), provider);
                    Some(existing.clone())
                }
                DownloadStatus::Completed
                | DownloadStatus::Pending
                | DownloadStatus::Downloading { .. } => {
                    // Already in queue or completed
                    None
                }
            };
            drop(tasks);
            drop(providers);

            if let Some(task) = task_to_persist {
                let _ = self.inner.db.upsert_download_task(&task);
                self.inner.notify.notify_one();
            }
            return Ok(());
        }

        let source_id = if chapter.source_id.trim().is_empty() {
            provider.id().to_string()
        } else {
            chapter.source_id.clone()
        };

        let task = DownloadTask {
            id: chapter.id.clone(),
            manga_id: manga_id.to_string(),
            manga_title: manga_title.to_string(),
            chapter_id: chapter.id.clone(),
            chapter_number: chapter.chapter_number.clone(),
            total_pages: 0,
            downloaded_pages: 0,
            status: DownloadStatus::Pending,
            source_id,
        };

        tasks.push(task.clone());
        providers.insert(chapter.id.clone(), provider);
        drop(tasks);
        drop(providers);

        let _ = self.inner.db.upsert_download_task(&task);
        self.inner.notify.notify_one();
        Ok(())
    }

    /// Pauses an active or queued download task.
    pub fn pause(&self, task_id: &str) {
        let updated = if let Ok(mut tasks) = self.inner.tasks.lock() {
            if let Some(task) = tasks.iter_mut().find(|t| t.id == task_id) {
                match task.status {
                    DownloadStatus::Pending | DownloadStatus::Downloading { .. } => {
                        task.status = DownloadStatus::Paused;
                        Some(task.clone())
                    }
                    _ => None,
                }
            } else {
                None
            }
        } else {
            None
        };

        if let Some(task) = updated {
            let _ = self.inner.db.upsert_download_task(&task);
            self.inner.interrupt_notify.notify_waiters();
        }
    }

    /// Resumes a paused or failed download task.
    pub fn resume(&self, task_id: &str) {
        let resumed_task = if let Ok(mut tasks) = self.inner.tasks.lock() {
            if let Some(task) = tasks.iter_mut().find(|t| t.id == task_id) {
                match task.status {
                    DownloadStatus::Paused | DownloadStatus::Failed(_) => {
                        task.status = DownloadStatus::Pending;
                        Some(task.clone())
                    }
                    _ => None,
                }
            } else {
                None
            }
        } else {
            None
        };

        if let Some(task) = resumed_task {
            let resolved = resolve_source_for_task(&self.inner, &task);
            if let Ok(mut providers) = self.inner.providers.lock() {
                if !providers.contains_key(&task.chapter_id) {
                    if let Ok(src) = resolved {
                        providers.entry(task.id.clone()).or_insert(src);
                    }
                }
            }
            let _ = self.inner.db.upsert_download_task(&task);
            self.inner.notify.notify_one();
        }
    }

    /// Cancels and removes a download task from the queue and deletes any staged page files.
    pub fn cancel(&self, task_id: &str) {
        let removed_task = if let Ok(mut tasks) = self.inner.tasks.lock() {
            let found = tasks.iter().find(|t| t.id == task_id).cloned();
            tasks.retain(|t| t.id != task_id);
            found
        } else {
            None
        };
        if let Ok(mut providers) = self.inner.providers.lock() {
            providers.remove(task_id);
        }
        let _ = self.inner.db.remove_download_task(task_id);
        self.inner.interrupt_notify.notify_waiters();

        if let Some(task) = removed_task {
            let download_dir = self.download_dir();
            let staging_dir =
                staging_dir_for_task(&download_dir, &task.manga_title, &task.chapter_id);
            if staging_dir.exists() {
                let _ = std::fs::remove_dir_all(&staging_dir);
            }
        }
    }

    /// Removes all completed download tasks from the queue and database.
    pub fn clear_completed(&self) {
        let completed_ids: Vec<String> = if let Ok(mut tasks) = self.inner.tasks.lock() {
            let ids: Vec<String> = tasks
                .iter()
                .filter(|t| matches!(t.status, DownloadStatus::Completed))
                .map(|t| t.id.clone())
                .collect();
            tasks.retain(|t| !matches!(t.status, DownloadStatus::Completed));
            ids
        } else {
            Vec::new()
        };

        if !completed_ids.is_empty() {
            if let Ok(mut providers) = self.inner.providers.lock() {
                for id in &completed_ids {
                    providers.remove(id);
                }
            }
            for id in &completed_ids {
                let _ = self.inner.db.remove_download_task(id);
            }
        }
    }

    /// Updates the maximum number of concurrent page downloads (clamped to `1..=8`).
    pub fn set_concurrent_downloads(&self, limit: usize) {
        self.inner
            .max_concurrent_pages
            .store(limit.clamp(1, 8), Ordering::Relaxed);
    }

    /// Returns a snapshot of all download tasks in queue order.
    pub fn get_tasks(&self) -> Vec<DownloadTask> {
        self.inner
            .tasks
            .lock()
            .map(|tasks| tasks.clone())
            .unwrap_or_default()
    }

    /// Returns the current download directory.
    pub fn download_dir(&self) -> PathBuf {
        self.inner
            .download_dir
            .lock()
            .map(|d| d.clone())
            .unwrap_or_else(|_| PathBuf::from("./downloads"))
    }

    /// Sets a new download directory.
    pub fn set_download_dir(&self, dir: PathBuf) {
        if let Ok(mut d) = self.inner.download_dir.lock() {
            *d = dir;
        }
    }

    /// Returns the number of tasks queued (`Pending`) or actively downloading right now.
    pub fn active_downloads_count(&self) -> usize {
        self.inner
            .tasks
            .lock()
            .map(|tasks| {
                tasks
                    .iter()
                    .filter(|t| {
                        matches!(
                            t.status,
                            DownloadStatus::Pending | DownloadStatus::Downloading { .. }
                        )
                    })
                    .count()
            })
            .unwrap_or(0)
    }
}

fn resolve_source_for_task(
    inner: &DownloaderInner,
    task: &DownloadTask,
) -> anyhow::Result<Arc<dyn MangaSource>> {
    if let Ok(providers) = inner.providers.lock() {
        if let Some(p) = providers
            .get(&task.id)
            .or_else(|| providers.get(&task.chapter_id))
        {
            return Ok(p.clone());
        }
    }

    let source_id = if task.source_id.trim().is_empty() {
        crate::sources::PRIMARY_SOURCE_ID
    } else {
        task.source_id.trim()
    };

    if let Ok(reg_guard) = inner.source_registry.lock() {
        if let Some(reg_arc) = reg_guard.as_ref() {
            if let Ok(reg) = reg_arc.read() {
                return reg.resolve_or_err(source_id);
            }
        }
    }

    if source_id == crate::sources::PRIMARY_SOURCE_ID {
        Ok(Arc::new(crate::sources::mangadex::MangaDexProvider::new()))
    } else {
        Err(anyhow::anyhow!(
            "Source '{source_id}' is not registered or disabled"
        ))
    }
}

/// Asynchronous background worker loop processing queued download tasks.
async fn worker_loop(inner: Arc<DownloaderInner>) {
    loop {
        // Pick the next Pending task and atomically transition it to Downloading
        // while preserving any previously downloaded page progress.
        let next_task = {
            let mut tasks = match inner.tasks.lock() {
                Ok(guard) => guard,
                Err(_) => break, // poisoned mutex, terminate loop
            };
            if let Some(task) = tasks.iter_mut().find(|t| t.status == DownloadStatus::Pending) {
                task.status = DownloadStatus::Downloading {
                    current_page: task.downloaded_pages,
                    total_pages: task.total_pages,
                };
                Some(task.clone())
            } else {
                None
            }
        };

        let Some(mut task) = next_task else {
            inner.notify.notified().await;
            continue;
        };

        let _ = inner.db.upsert_download_task(&task);

        let provider = match resolve_source_for_task(&inner, &task) {
            Ok(p) => p,
            Err(err) => {
                set_task_status(&inner, &task.id, DownloadStatus::Failed(err.to_string()));
                continue;
            }
        };

        match process_task(&inner, &mut task, provider).await {
            Ok(()) => {
                if matches!(get_task_status(&inner, &task.id), Some(DownloadStatus::Paused)) {
                    persist_task_if_present(&inner, &task.id);
                }
            }
            Err(err) => {
                let current = get_task_status(&inner, &task.id);
                match current {
                    Some(DownloadStatus::Paused) => {
                        // Task was intentionally paused; persist Paused state with latest progress
                        persist_task_if_present(&inner, &task.id);
                    }
                    None => {
                        // Task was cancelled / removed; no state to update
                    }
                    _ => {
                        set_task_status(&inner, &task.id, DownloadStatus::Failed(err.to_string()));
                    }
                }
            }
        }
    }
}

/// Executes page fetching, concurrent downloading, CBZ packaging, and SQLite indexing.
async fn process_task(
    inner: &Arc<DownloaderInner>,
    task: &mut DownloadTask,
    provider: Arc<dyn MangaSource>,
) -> anyhow::Result<()> {
    // 1. Fetch page URLs from source provider
    let pages_meta = provider
        .fetch_page_urls(&task.chapter_id)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to retrieve page URLs: {e}"))?;

    if pages_meta.is_empty() {
        return Err(anyhow::anyhow!(
            "Chapter '{}' has 0 hosted pages (likely externally hosted on an official publisher site)",
            task.chapter_id
        ));
    }

    let total_pages = pages_meta.len();
    task.total_pages = total_pages;

    if is_task_interrupted(inner, &task.id)? {
        return Ok(());
    }

    // Prepare per-chapter staging directory on disk and scan for already-downloaded pages
    let canonical_title = canonical_series_title(&task.manga_title);
    let download_dir = inner
        .download_dir
        .lock()
        .map(|d| d.clone())
        .unwrap_or_else(|_| PathBuf::from("./downloads"));
    let target_dir = target_dir_for_task(&download_dir, &task.manga_title);
    let staging_dir = staging_dir_for_task(&download_dir, &task.manga_title, &task.chapter_id);

    std::fs::create_dir_all(&staging_dir)
        .map_err(|e| anyhow::anyhow!("Failed to create staging directory {staging_dir:?}: {e}"))?;

    let mut missing_indices = Vec::new();
    let mut downloaded_count = 0usize;
    for page_idx in 0..total_pages {
        let page_path = staged_page_path(&staging_dir, page_idx);
        let is_staged = std::fs::metadata(&page_path)
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false);
        if is_staged {
            downloaded_count += 1;
        } else {
            missing_indices.push(page_idx);
        }
    }

    task.downloaded_pages = downloaded_count;
    set_task_progress(inner, &task.id, downloaded_count, total_pages);

    // 2. Concurrently download only missing pages (bounded by semaphore) with retries & 404/410 URL refresh
    let max_concurrent = inner
        .max_concurrent_pages
        .load(Ordering::Relaxed)
        .clamp(1, 8);
    let semaphore = Arc::new(tokio::sync::Semaphore::new(max_concurrent));
    let shared_urls = Arc::new(tokio::sync::RwLock::new(pages_meta));
    let refresh_epoch = Arc::new(tokio::sync::Mutex::new(0u64));
    let mut join_set = tokio::task::JoinSet::new();

    for page_idx in missing_indices {
        let sem = semaphore.clone();
        let client = inner.client.clone();
        let auth_client = inner.auth_client.clone();
        let provider_clone = provider.clone();
        let chapter_id = task.chapter_id.clone();
        let shared_urls = shared_urls.clone();
        let refresh_epoch = refresh_epoch.clone();

        join_set.spawn(async move {
            let mut has_refreshed = false;
            let mut attempt: u32 = 0;

            loop {
                let epoch_before = *refresh_epoch.lock().await;
                let page_source = {
                    let guard = shared_urls.read().await;
                    guard.get(page_idx).cloned().ok_or_else(|| {
                        anyhow::anyhow!(
                            "Page {} out of bounds (available URLs: {})",
                            page_idx + 1,
                            guard.len()
                        )
                    })?
                };
                let url = page_source.url.clone();

                let permit = sem
                    .acquire()
                    .await
                    .map_err(|_| anyhow::anyhow!("Concurrency semaphore closed"))?;

                let active_client = if page_source.headers.is_empty() {
                    &client
                } else {
                    &auth_client
                };

                match apply_headers(active_client.get(&url), &page_source.headers)
                    .send()
                    .await
                {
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
                                Ok(bytes) => {
                                    return Ok::<(usize, Vec<u8>), anyhow::Error>((
                                        page_idx,
                                        bytes,
                                    ));
                                }
                                Err(e) => {
                                    drop(permit);
                                    attempt += 1;
                                    if attempt < MAX_PAGE_ATTEMPTS {
                                        tokio::time::sleep(page_retry_backoff(attempt)).await;
                                        continue;
                                    }
                                    return Err(anyhow::anyhow!(
                                        "Page {} failed reading response bytes for {url}: {e}",
                                        page_idx + 1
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
                            let mut epoch_guard = refresh_epoch.lock().await;
                            if *epoch_guard == epoch_before {
                                let fresh_urls = provider_clone
                                    .fetch_page_urls(&chapter_id)
                                    .await
                                    .map_err(|e| {
                                        anyhow::anyhow!(
                                            "Page {} got HTTP {status} and URL refresh failed for chapter '{chapter_id}': {e}",
                                            page_idx + 1
                                        )
                                    })?;
                                if page_idx >= fresh_urls.len() {
                                    return Err(anyhow::anyhow!(
                                        "Page {} got HTTP {status} and refreshed URL list only has {} pages for chapter '{chapter_id}'",
                                        page_idx + 1,
                                        fresh_urls.len()
                                    ));
                                }
                                *shared_urls.write().await = fresh_urls;
                                *epoch_guard += 1;
                            }
                            drop(epoch_guard);
                            continue;
                        }

                        if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                            let body = resp.text().await.unwrap_or_default();
                            drop(permit);
                            attempt += 1;
                            if attempt < MAX_PAGE_ATTEMPTS {
                                let wait = retry_dur.unwrap_or_else(|| page_retry_backoff(attempt));
                                tokio::time::sleep(wait).await;
                                continue;
                            }
                            let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                            return Err(anyhow::anyhow!(
                                "Page {} rate-limited (HTTP {status}) for {url}{retry_suffix}: {snippet}",
                                page_idx + 1
                            ));
                        }

                        let body = resp.text().await.unwrap_or_default();
                        drop(permit);
                        attempt += 1;
                        if status.is_server_error() && attempt < MAX_PAGE_ATTEMPTS {
                            tokio::time::sleep(page_retry_backoff(attempt)).await;
                            continue;
                        }
                        let snippet = truncate_snippet(&body, ERROR_SNIPPET_MAX_CHARS);
                        return Err(anyhow::anyhow!(
                            "Page {} failed with HTTP {status} for {url}{retry_suffix}: {snippet}",
                            page_idx + 1
                        ));
                    }
                    Err(e) => {
                        drop(permit);
                        attempt += 1;
                        if attempt < MAX_PAGE_ATTEMPTS {
                            tokio::time::sleep(page_retry_backoff(attempt)).await;
                            continue;
                        }
                        return Err(anyhow::anyhow!(
                            "Page {} HTTP GET failed for {url}: {e}",
                            page_idx + 1
                        ));
                    }
                }
            }
        });
    }

    while !join_set.is_empty() {
        let mut interrupted_fut = std::pin::pin!(inner.interrupt_notify.notified());
        let _ = interrupted_fut.as_mut().enable();

        if is_task_interrupted(inner, &task.id)? {
            join_set.abort_all();
            if get_task_status(inner, &task.id).is_none() && staging_dir.exists() {
                let _ = std::fs::remove_dir_all(&staging_dir);
            }
            return Ok(());
        }

        tokio::select! {
            biased;
            _ = &mut interrupted_fut => {
                if is_task_interrupted(inner, &task.id)? {
                    join_set.abort_all();
                    if get_task_status(inner, &task.id).is_none() && staging_dir.exists() {
                        let _ = std::fs::remove_dir_all(&staging_dir);
                    }
                    return Ok(());
                }
            }
            maybe_res = join_set.join_next() => {
                let Some(join_result) = maybe_res else {
                    break;
                };

                let (idx, page_bytes) = join_result
                    .map_err(|e| anyhow::anyhow!("Worker join error: {e}"))?
                    .map_err(|e| anyhow::anyhow!("Download failed: {e}"))?;

                let status_now = get_task_status(inner, &task.id);
                if status_now.is_none() {
                    join_set.abort_all();
                    if staging_dir.exists() {
                        let _ = std::fs::remove_dir_all(&staging_dir);
                    }
                    return Ok(());
                }

                if idx < total_pages {
                    write_staged_page(&staging_dir, idx, &page_bytes)?;
                    downloaded_count += 1;
                    task.downloaded_pages = downloaded_count;
                    set_task_progress(inner, &task.id, downloaded_count, total_pages);
                }

                if matches!(status_now, Some(DownloadStatus::Paused)) {
                    join_set.abort_all();
                    return Ok(());
                }
            }
        }
    }

    if is_task_interrupted(inner, &task.id)? {
        if get_task_status(inner, &task.id).is_none() && staging_dir.exists() {
            let _ = std::fs::remove_dir_all(&staging_dir);
        }
        return Ok(());
    }

    // 3. Create target directory & download series cover if missing
    tokio::fs::create_dir_all(&target_dir)
        .await
        .map_err(|e| anyhow::anyhow!("Failed to create directory {target_dir:?}: {e}"))?;

    // Download series cover to <download_dir>/<Sanitized Series Title>/cover.jpg if missing
    let series_cover_file = target_dir.join("cover.jpg");
    if !series_cover_file.is_file() {
        if let Ok(details) = provider.get_manga_details(&task.manga_id).await {
            if !details.item.cover_url.is_empty() {
                let cover_headers = provider.image_headers_for_url(&details.item.cover_url);
                let active_client = if cover_headers.is_empty() {
                    &inner.client
                } else {
                    &inner.auth_client
                };
                if let Ok(resp) =
                    apply_headers(active_client.get(&details.item.cover_url), &cover_headers)
                        .send()
                        .await
                {
                    if resp.status().is_success() {
                        if let Ok(bytes) = crate::sources::read_bounded_bytes(
                            resp,
                            crate::sources::MAX_IMAGE_RESPONSE_BYTES,
                        )
                        .await
                        {
                            if !bytes.is_empty() {
                                let _ = tokio::fs::write(&series_cover_file, &bytes).await;
                            }
                        }
                    }
                }
            }
        }
    }

    let file_name = cbz_filename_for_chapter(&task.chapter_number, &task.chapter_id);
    let cbz_path = target_dir.join(&file_name);

    // Stream staged page files directly from disk into a Stored CBZ archive off the async executor.
    let staging_dir_for_zip = staging_dir.clone();
    let cbz_path_for_zip = cbz_path.clone();
    let series_cover_for_zip = series_cover_file.clone();
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        // Fallback: copy page 1 to <download_dir>/<Sanitized Series Title>/cover.jpg so cover stays isolated per series
        if !series_cover_for_zip.is_file() {
            let first_page_path = staged_page_path(&staging_dir_for_zip, 0);
            if first_page_path.is_file() {
                let _ = std::fs::copy(&first_page_path, &series_cover_for_zip);
            }
        }

        assemble_cbz_from_staged_files(&staging_dir_for_zip, total_pages, &cbz_path_for_zip)
    })
    .await
    .map_err(|e| anyhow::anyhow!("CBZ assembly worker join error: {e}"))??;

    // 4. Automatic SQLite Indexing (Series + Chapter hierarchy + Book compatibility)
    let cover_opt = if series_cover_file.is_file() {
        Some(series_cover_file.as_path())
    } else {
        None
    };

    let series_id = inner.db.get_or_create_series(
        &canonical_title,
        Some(&task.manga_id),
        cover_opt,
    )?;
    let _ = inner.db.set_series_provider_id(series_id, provider.id());

    let ch_num = task.chapter_number.parse::<f64>().unwrap_or_else(|_| {
        task.chapter_number
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect::<String>()
            .parse::<f64>()
            .unwrap_or(0.0)
    });

    let db_ch = crate::db::DbChapter {
        id: None,
        series_id,
        title: format!("Chapter {}", task.chapter_number),
        chapter_number: ch_num,
        file_path: cbz_path.clone(),
        page_count: total_pages,
        current_page: 0,
        is_read: false,
    };
    let _ = inner.db.insert_or_update_chapter(&db_ch);

    let mut meta = BookMetadata::new(cbz_path.clone(), BookFormat::Cbz);
    meta.title = format!("{} - Ch. {}", canonical_title, task.chapter_number);
    meta.total_pages = total_pages;
    meta.cover_path = cover_opt.map(Path::to_path_buf);

    let _book_id = inner
        .db
        .insert_or_update_book(&meta)
        .map_err(|e| anyhow::anyhow!("Failed to index downloaded book into SQLite: {e}"))?;

    if let Some(cover_path) = cover_opt {
        let _ = inner.db.update_series_cover(series_id, cover_path);
    } else {
        let first_page_path = staged_page_path(&staging_dir, 0);
        if let Ok(first_page) = std::fs::read(&first_page_path) {
            if !first_page.is_empty() {
                if let Ok(cover_thumb) = inner.db.save_series_cover(
                    &canonical_title,
                    Some(&task.manga_id),
                    &first_page,
                ) {
                    let _ = inner.db.update_series_cover(series_id, &cover_thumb);
                }
            }
        }
    }

    // Clean up staging directory after CBZ packaging and SQLite indexing succeed
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(&staging_dir);
    }

    // 5. Mark Completed
    set_task_status(inner, &task.id, DownloadStatus::Completed);

    // Free provider reference from memory
    if let Ok(mut providers) = inner.providers.lock() {
        providers.remove(&task.id);
    }

    Ok(())
}

/// Builds a collision-free CBZ filename for a chapter by incorporating a short sanitized chapter ID suffix.
///
/// Different scanlation groups releasing the same chapter number will produce distinct files
/// (`Ch. {chapter} [{short_id}].cbz`) rather than overwriting each other.
pub fn cbz_filename_for_chapter(chapter_number: &str, chapter_id: &str) -> String {
    let sanitized_chapter = sanitize_filename(chapter_number);
    let sanitized_id = sanitize_filename(chapter_id);
    if chapter_number.trim().is_empty()
        || sanitized_chapter == "untitled"
        || sanitized_chapter == "Unknown"
    {
        format!("Ch. Oneshot ({sanitized_id}).cbz")
    } else {
        let short_id: String = sanitized_id.chars().take(8).collect();
        format!("Ch. {sanitized_chapter} [{short_id}].cbz")
    }
}

/// Detects the file extension for an image buffer from magic bytes, defaulting to `"jpg"`.
pub fn detect_image_extension(bytes: &[u8]) -> &'static str {
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Png) => "png",
        Ok(image::ImageFormat::WebP) => "webp",
        Ok(image::ImageFormat::Gif) => "gif",
        Ok(image::ImageFormat::Bmp) => "bmp",
        Ok(image::ImageFormat::Jpeg) => "jpg",
        _ => "jpg",
    }
}

struct TempFileGuard {
    path: PathBuf,
    armed: bool,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Streams staged page files directly from disk into a `Stored` CBZ archive and
/// safely replaces any existing destination `.cbz` on Windows.
/// Always deletes the temporary `.tmp_*` archive on any error path.
fn assemble_cbz_from_staged_files(
    staging_dir: &Path,
    total_pages: usize,
    cbz_path: &Path,
) -> anyhow::Result<()> {
    if let Some(parent) = cbz_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| anyhow::anyhow!("Failed to create directory {parent:?}: {e}"))?;
    }

    let file_name = cbz_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("chapter.cbz");
    let temp_cbz_path = cbz_path.with_file_name(format!(".tmp_{file_name}"));
    let mut temp_guard = TempFileGuard::new(temp_cbz_path.clone());

    {
        let out_file = std::fs::File::create(&temp_cbz_path).map_err(|e| {
            anyhow::anyhow!("Failed to create temp CBZ file at {temp_cbz_path:?}: {e}")
        })?;
        let mut zip = zip::ZipWriter::new(out_file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        for idx in 0..total_pages {
            let page_path = staged_page_path(staging_dir, idx);
            let mut src_file = std::fs::File::open(&page_path).map_err(|e| {
                anyhow::anyhow!("Missing staged page at index {idx} ({page_path:?}): {e}")
            })?;
            let meta = src_file.metadata().map_err(|e| {
                anyhow::anyhow!(
                    "Failed to read metadata for staged page {idx} ({page_path:?}): {e}"
                )
            })?;
            if meta.len() == 0 {
                return Err(anyhow::anyhow!("Staged page at index {idx} is empty"));
            }

            let mut header = [0u8; 64];
            let header_len = src_file.read(&mut header).map_err(|e| {
                anyhow::anyhow!("Failed to read header for staged page {idx} ({page_path:?}): {e}")
            })?;
            if header_len == 0 {
                return Err(anyhow::anyhow!("Staged page at index {idx} is empty"));
            }
            let ext = detect_image_extension(&header[..header_len]);
            src_file.seek(SeekFrom::Start(0)).map_err(|e| {
                anyhow::anyhow!("Failed to seek staged page {idx} ({page_path:?}): {e}")
            })?;

            let entry_name = format!("{:03}.{ext}", idx + 1);
            zip.start_file(&entry_name, options)
                .map_err(|e| anyhow::anyhow!("Failed to start zip entry {entry_name}: {e}"))?;
            std::io::copy(&mut src_file, &mut zip).map_err(|e| {
                anyhow::anyhow!("Failed to stream page {entry_name} into CBZ: {e}")
            })?;
        }

        let finished_file = zip
            .finish()
            .map_err(|e| anyhow::anyhow!("Failed to finish CBZ archive: {e}"))?;
        drop(finished_file);
    }

    // Safely replace existing destination CBZ on Windows before renaming temp -> target.
    if cbz_path.exists() {
        let backup_path = cbz_path.with_file_name(format!(".bak_{file_name}"));
        if backup_path.exists() {
            let _ = std::fs::remove_file(&backup_path);
        }
        if std::fs::rename(cbz_path, &backup_path).is_ok() {
            match std::fs::rename(&temp_cbz_path, cbz_path) {
                Ok(()) => {
                    let _ = std::fs::remove_file(&backup_path);
                }
                Err(err) => {
                    let _ = std::fs::rename(&backup_path, cbz_path);
                    return Err(anyhow::anyhow!(
                        "Failed to rename temp CBZ to {cbz_path:?}: {err}"
                    ));
                }
            }
        } else {
            std::fs::remove_file(cbz_path).map_err(|err| {
                anyhow::anyhow!(
                    "Failed to remove existing CBZ {cbz_path:?} before overwrite: {err}"
                )
            })?;
            std::fs::rename(&temp_cbz_path, cbz_path).map_err(|err| {
                anyhow::anyhow!("Failed to rename temp CBZ to {cbz_path:?}: {err}")
            })?;
        }
    } else {
        std::fs::rename(&temp_cbz_path, cbz_path)
            .map_err(|e| anyhow::anyhow!("Failed to rename temp CBZ to {cbz_path:?}: {e}"))?;
    }

    temp_guard.disarm();
    Ok(())
}

/// Builds a standard CBZ (ZIP) archive from in-memory pages with sequential 3-digit naming
/// and magic-byte image extensions.
pub fn create_cbz_archive(path: &Path, pages: &[Vec<u8>]) -> anyhow::Result<()> {
    let file = std::fs::File::create(path)
        .map_err(|e| anyhow::anyhow!("Failed to create CBZ file at {path:?}: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored);

    for (i, page_bytes) in pages.iter().enumerate() {
        let ext = detect_image_extension(page_bytes);
        let entry_name = format!("{:03}.{ext}", i + 1);
        zip.start_file(&entry_name, options)
            .map_err(|e| anyhow::anyhow!("Failed to start zip entry {entry_name}: {e}"))?;
        zip.write_all(page_bytes)
            .map_err(|e| anyhow::anyhow!("Failed to write page {entry_name} bytes: {e}"))?;
    }

    zip.finish()
        .map_err(|e| anyhow::anyhow!("Failed to finish CBZ archive: {e}"))?;

    Ok(())
}

/// Builds a CBZ archive directly in memory, returning the complete archive bytes.
pub fn create_cbz_in_memory(pages: &[Vec<u8>]) -> anyhow::Result<Vec<u8>> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        for (i, page_bytes) in pages.iter().enumerate() {
            let ext = detect_image_extension(page_bytes);
            let entry_name = format!("{:03}.{ext}", i + 1);
            zip.start_file(&entry_name, options)
                .map_err(|e| anyhow::anyhow!("Failed to start zip entry {entry_name}: {e}"))?;
            zip.write_all(page_bytes)
                .map_err(|e| anyhow::anyhow!("Failed to write page {entry_name} bytes: {e}"))?;
        }

        zip.finish()
            .map_err(|e| anyhow::anyhow!("Failed to finish in-memory CBZ: {e}"))?;
    }
    Ok(cursor.into_inner())
}

const MAX_SANITIZED_FILENAME_CHARS: usize = 120;

fn is_windows_reserved_device_name(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Sanitizes a string for filesystem directory and file names across Windows and Unix.
pub fn sanitize_filename(name: &str) -> String {
    let sanitized: String = name
        .chars()
        .filter(|c| !c.is_ascii_control())
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();

    let trimmed = sanitized.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if trimmed.is_empty() {
        return "untitled".to_string();
    }

    let stem = trimmed.split('.').next().unwrap_or(trimmed).trim();
    let prefixed = if is_windows_reserved_device_name(stem) {
        format!("_{trimmed}")
    } else {
        trimmed.to_string()
    };

    let truncated: String = prefixed.chars().take(MAX_SANITIZED_FILENAME_CHARS).collect();
    let final_name = truncated.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    if final_name.is_empty() {
        "untitled".to_string()
    } else {
        final_name.to_string()
    }
}

// ============================================================================
// STAGING DIRECTORY HELPERS
// ============================================================================

fn canonical_series_title(manga_title: &str) -> String {
    let normalized_title = crate::db::normalize_series_title(manga_title);
    if normalized_title.is_empty() {
        manga_title.to_string()
    } else {
        normalized_title
    }
}

fn target_dir_for_task(download_dir: &Path, manga_title: &str) -> PathBuf {
    let canonical_title = canonical_series_title(manga_title);
    let sanitized_title = sanitize_filename(&canonical_title);
    download_dir.join(sanitized_title)
}

fn staging_dir_for_task(download_dir: &Path, manga_title: &str, chapter_id: &str) -> PathBuf {
    let target_dir = target_dir_for_task(download_dir, manga_title);
    let sanitized_chapter_id = sanitize_filename(chapter_id);
    target_dir.join(format!(".staging_{sanitized_chapter_id}"))
}

fn staged_page_path(staging_dir: &Path, page_idx: usize) -> PathBuf {
    staging_dir.join(format!("page_{page_idx:05}.bin"))
}

fn write_staged_page(staging_dir: &Path, page_idx: usize, bytes: &[u8]) -> anyhow::Result<PathBuf> {
    let final_path = staged_page_path(staging_dir, page_idx);
    let part_path = staging_dir.join(format!("page_{page_idx:05}.bin.part"));
    std::fs::write(&part_path, bytes)
        .map_err(|e| anyhow::anyhow!("Failed to write staged page {part_path:?}: {e}"))?;
    if let Err(err) = std::fs::rename(&part_path, &final_path) {
        if final_path.exists() {
            let _ = std::fs::remove_file(&final_path);
            std::fs::rename(&part_path, &final_path).map_err(|e| {
                let _ = std::fs::remove_file(&part_path);
                anyhow::anyhow!("Failed to finalize staged page {final_path:?}: {e}")
            })?;
        } else {
            let _ = std::fs::remove_file(&part_path);
            return Err(anyhow::anyhow!(
                "Failed to finalize staged page {final_path:?}: {err}"
            ));
        }
    }
    Ok(final_path)
}

// ============================================================================
// INTERNAL STATE HELPERS
// ============================================================================

fn set_task_status(inner: &DownloaderInner, task_id: &str, status: DownloadStatus) {
    let updated = if let Ok(mut tasks) = inner.tasks.lock() {
        if let Some(task) = tasks.iter_mut().find(|t| t.id == task_id) {
            task.status = status;
            Some(task.clone())
        } else {
            None
        }
    } else {
        None
    };

    if let Some(task) = updated {
        let _ = inner.db.upsert_download_task(&task);
    }
}

fn set_task_progress(
    inner: &DownloaderInner,
    task_id: &str,
    downloaded_pages: usize,
    total_pages: usize,
) {
    let updated = if let Ok(mut tasks) = inner.tasks.lock() {
        if let Some(task) = tasks.iter_mut().find(|t| t.id == task_id) {
            task.downloaded_pages = downloaded_pages;
            task.total_pages = total_pages;
            if !matches!(task.status, DownloadStatus::Paused) {
                task.status = DownloadStatus::Downloading {
                    current_page: downloaded_pages,
                    total_pages,
                };
            }
            Some(task.clone())
        } else {
            None
        }
    } else {
        None
    };

    if let Some(task) = updated {
        if downloaded_pages == 0
            || downloaded_pages == total_pages
            || downloaded_pages.is_multiple_of(5)
            || matches!(task.status, DownloadStatus::Paused)
        {
            let _ = inner.db.upsert_download_task(&task);
        }
    }
}

fn persist_task_if_present(inner: &DownloaderInner, task_id: &str) {
    let snapshot = inner
        .tasks
        .lock()
        .ok()
        .and_then(|tasks| tasks.iter().find(|t| t.id == task_id).cloned());

    if let Some(task) = snapshot {
        let _ = inner.db.upsert_download_task(&task);
    }
}

fn get_task_status(inner: &DownloaderInner, task_id: &str) -> Option<DownloadStatus> {
    inner
        .tasks
        .lock()
        .ok()?
        .iter()
        .find(|t| t.id == task_id)
        .map(|t| t.status.clone())
}

fn is_task_interrupted(inner: &DownloaderInner, task_id: &str) -> anyhow::Result<bool> {
    let tasks = inner
        .tasks
        .lock()
        .map_err(|e| anyhow::anyhow!("Tasks lock poisoned: {e}"))?;

    match tasks.iter().find(|t| t.id == task_id) {
        None => Ok(true), // Cancelled / removed
        Some(t) => match t.status {
            DownloadStatus::Paused => Ok(true),
            _ => Ok(false),
        },
    }
}

// ============================================================================
// UNIT TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::PRIMARY_SOURCE_ID;
    use crate::types::{
        CatalogFilter, MangaDetail, MangaItem, PageSource, SourceCapabilities, SourceKind,
    };

    /// Mock MangaSource for offline testing.
    struct MockSourceProvider {
        page_urls: Vec<String>,
        fail: bool,
    }

    #[async_trait::async_trait]
    impl MangaSource for MockSourceProvider {
        fn id(&self) -> &str {
            "mock"
        }

        fn name(&self) -> &str {
            "MockProvider"
        }

        fn kind(&self) -> SourceKind {
            SourceKind::JsonManifest
        }

        fn capabilities(&self) -> SourceCapabilities {
            SourceCapabilities::basic_catalog()
        }

        async fn test_connection(&self) -> anyhow::Result<String> {
            Ok("Connected".to_string())
        }

        async fn fetch_catalog(
            &self,
            _filter: &CatalogFilter,
            _limit: usize,
            _offset: usize,
        ) -> anyhow::Result<(Vec<MangaItem>, usize)> {
            Ok((Vec::new(), 0))
        }

        async fn get_manga_details(&self, manga_id: &str) -> anyhow::Result<MangaDetail> {
            Ok(MangaDetail {
                item: MangaItem {
                    id: manga_id.to_string(),
                    source: "mock".to_string(),
                    title: "Test Manga".to_string(),
                    author: None,
                    cover_url: "".to_string(),
                    description: "".to_string(),
                    status: "ongoing".to_string(),
                    tags: vec![],
                    latest_chapter: None,
                    updated_at: None,
                    in_library: false,
                },
                chapters: vec![],
            })
        }

        async fn fetch_chapters(
            &self,
            _manga_id: &str,
            _lang: &str,
        ) -> anyhow::Result<Vec<ChapterItem>> {
            Ok(Vec::new())
        }

        async fn fetch_page_urls(&self, _chapter_id: &str) -> anyhow::Result<Vec<PageSource>> {
            if self.fail {
                Err(anyhow::anyhow!("Mock failure retrieving pages"))
            } else {
                Ok(self.page_urls.iter().cloned().map(PageSource::simple).collect())
            }
        }
    }

    fn sample_chapter(id: &str, chapter_num: &str) -> ChapterItem {
        ChapterItem {
            id: id.to_string(),
            source_id: PRIMARY_SOURCE_ID.to_string(),
            manga_id: "manga-1".to_string(),
            chapter_number: chapter_num.to_string(),
            title: format!("Chapter {chapter_num}"),
            language: "en".to_string(),
            publish_date: "2026-01-01".to_string(),
            downloaded: false,
            read: false,
            external_url: None,
        }
    }

    #[tokio::test]
    async fn test_queue_insertion_and_get_tasks() {
        let db = Database::open_in_memory().expect("open db failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let downloader = Downloader::new(db, temp_dir.path().to_path_buf());

        let provider = Arc::new(MockSourceProvider {
            page_urls: vec!["http://example.com/p1.jpg".into()],
            fail: false,
        });

        let ch = sample_chapter("ch-1", "1");
        downloader
            .enqueue("manga-1", "Frieren", &ch, provider)
            .expect("enqueue failed");

        let tasks = downloader.get_tasks();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].id, "ch-1");
        assert_eq!(tasks[0].manga_title, "Frieren");
        assert_eq!(tasks[0].chapter_number, "1");
    }

    #[tokio::test]
    async fn test_pause_resume_cancel() {
        let db = Database::open_in_memory().expect("open db failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let downloader = Downloader::new(db, temp_dir.path().to_path_buf());

        let provider = Arc::new(MockSourceProvider {
            page_urls: vec!["http://example.com/1.jpg".into()],
            fail: false,
        });

        let ch = sample_chapter("ch-pause-test", "2");
        downloader
            .enqueue("manga-1", "Dungeon Meshi", &ch, provider)
            .expect("enqueue failed");

        // Pause
        downloader.pause("ch-pause-test");
        let tasks_paused = downloader.get_tasks();
        assert_eq!(tasks_paused[0].status, DownloadStatus::Paused);

        // Resume
        downloader.resume("ch-pause-test");
        let tasks_resumed = downloader.get_tasks();
        assert_eq!(tasks_resumed[0].status, DownloadStatus::Pending);

        // Cancel
        downloader.cancel("ch-pause-test");
        let tasks_cancelled = downloader.get_tasks();
        assert!(tasks_cancelled.is_empty());
    }

    #[test]
    fn test_cbz_creation_in_memory() {
        let page1 = b"\xFF\xD8\xFF\xE0MockJpegDataPage1".to_vec();
        let page2 = b"\xFF\xD8\xFF\xE0MockJpegDataPage2".to_vec();
        let page3 = b"\xFF\xD8\xFF\xE0MockJpegDataPage3".to_vec();

        let cbz_bytes = create_cbz_in_memory(&[page1.clone(), page2.clone(), page3.clone()])
            .expect("create_cbz_in_memory failed");

        assert!(!cbz_bytes.is_empty());

        // Validate ZIP structure
        let cursor = std::io::Cursor::new(cbz_bytes);
        let mut archive = zip::ZipArchive::new(cursor).expect("zip archive parse failed");
        assert_eq!(archive.len(), 3);

        // Verify sequential 001.jpg, 002.jpg, 003.jpg names
        {
            let mut file1 = archive.by_name("001.jpg").expect("001.jpg not found");
            let mut data1 = Vec::new();
            file1.read_to_end(&mut data1).unwrap();
            assert_eq!(data1, page1);
        }

        {
            let mut file2 = archive.by_name("002.jpg").expect("002.jpg not found");
            let mut data2 = Vec::new();
            file2.read_to_end(&mut data2).unwrap();
            assert_eq!(data2, page2);
        }

        {
            let mut file3 = archive.by_name("003.jpg").expect("003.jpg not found");
            let mut data3 = Vec::new();
            file3.read_to_end(&mut data3).unwrap();
            assert_eq!(data3, page3);
        }
    }

    #[test]
    fn test_cbz_creation_on_disk() {
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let target_file = temp_dir.path().join("test_chapter.cbz");

        let p1 = b"FakeImageData1".to_vec();
        let p2 = b"FakeImageData2".to_vec();

        create_cbz_archive(&target_file, &[p1.clone(), p2.clone()])
            .expect("create_cbz_archive failed");

        assert!(target_file.exists());

        let file = std::fs::File::open(&target_file).expect("open cbz failed");
        let mut archive = zip::ZipArchive::new(file).expect("zip parse failed");
        assert_eq!(archive.len(), 2);

        let entry = archive.by_index(0).unwrap();
        assert_eq!(entry.name(), "001.jpg");
    }

    #[test]
    fn test_filename_sanitization() {
        assert_eq!(sanitize_filename("One Piece: Film Red"), "One Piece_ Film Red");
        assert_eq!(sanitize_filename("Fate/stay night"), "Fate_stay night");
        assert_eq!(sanitize_filename("Chapter 12.5?*"), "Chapter 12.5__");
        assert_eq!(sanitize_filename("..."), "untitled");
        assert_eq!(sanitize_filename("  "), "untitled");
        assert_eq!(sanitize_filename("\x00\x1f\x7f"), "untitled");

        // Windows reserved device names (case-insensitive, with or without extension)
        assert_eq!(sanitize_filename("CON"), "_CON");
        assert_eq!(sanitize_filename("NUL.txt"), "_NUL.txt");
        assert_eq!(sanitize_filename("com1"), "_com1");
        assert_eq!(sanitize_filename("LPT9.cbz"), "_LPT9.cbz");
        assert_eq!(sanitize_filename("prn"), "_prn");
        assert_eq!(sanitize_filename("AUX.tar.gz"), "_AUX.tar.gz");

        // Control characters + trailing dots and spaces
        assert_eq!(sanitize_filename("bad\x00\x1fname   ... "), "badname");

        // Long 300-char UTF-8 string with multibyte characters safely truncated <= 120 chars
        let long_utf8: String = "日本語漫画テスト🌸".repeat(40); // 360 chars
        assert!(long_utf8.chars().count() >= 300);
        let sanitized_long = sanitize_filename(&long_utf8);
        assert!(sanitized_long.chars().count() <= 120);
        assert_eq!(sanitized_long.chars().count(), 120);

        // Trailing dots/spaces exposed by truncation are also trimmed
        let tricky_trunc = format!("{} . . ", "a".repeat(118));
        assert_eq!(sanitize_filename(&tricky_trunc), "a".repeat(118));
        let tricky_trunc2 = format!("{} . {}", "a".repeat(118), "b".repeat(50));
        assert_eq!(sanitize_filename(&tricky_trunc2), "a".repeat(118));
    }

    #[tokio::test]
    async fn test_full_download_flow_end_to_end() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        // Spin up local mock HTTP server
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind listener failed");
        let local_addr = listener.local_addr().expect("local addr failed");

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf).await;
                    let body = b"\x89PNG\r\n\x1a\nMockPngBytes";
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.write_all(body).await;
                });
            }
        });

        let db = Database::open_in_memory().expect("db open failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let downloader = Downloader::new(db.clone(), temp_dir.path().to_path_buf());

        let page1 = format!("http://{}/page1.png", local_addr);
        let page2 = format!("http://{}/page2.png", local_addr);

        let provider = Arc::new(MockSourceProvider {
            page_urls: vec![page1, page2],
            fail: false,
        });

        let ch = sample_chapter("ch-end-to-end", "42");
        downloader
            .enqueue("manga-e2e", "Chainsaw Man", &ch, provider)
            .expect("enqueue failed");

        // Wait up to 5 seconds for background worker to complete
        let mut completed = false;
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            let tasks = downloader.get_tasks();
            if let Some(t) = tasks.iter().find(|t| t.id == "ch-end-to-end") {
                if t.status == DownloadStatus::Completed {
                    completed = true;
                    assert_eq!(t.total_pages, 2);
                    assert_eq!(t.downloaded_pages, 2);
                    break;
                }
            }
        }
        assert!(completed, "Task did not reach Completed status in time");

        // Verify CBZ file exists on disk with collision-free Ch. <num> [<short_id>].cbz naming
        let expected_file = temp_dir
            .path()
            .join("Chainsaw Man")
            .join(cbz_filename_for_chapter("42", "ch-end-to-end"));
        assert!(expected_file.exists(), "CBZ file was not created on disk");

        // Verify Series hierarchy in SQLite
        let series_list = db.list_series(None).expect("list_series failed");
        assert_eq!(series_list.len(), 1);
        assert_eq!(series_list[0].series.title, "Chainsaw Man");
        assert_eq!(series_list[0].chapters.len(), 1);
        assert_eq!(series_list[0].chapters[0].chapter_number, 42.0);

        // Verify SQLite database indexed the new CBZ book
        let books = db.list_books(None).expect("list_books failed");
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].title, "Chainsaw Man - Ch. 42");
        assert_eq!(books[0].total_pages, 2);
        assert_eq!(books[0].format, BookFormat::Cbz);

        // Verify cover thumbnail was saved
        assert!(books[0].cover_path.is_some());
    }

    #[tokio::test]
    async fn test_queue_persistence_and_clear_completed() {
        let db = Database::open_in_memory().expect("db open failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");

        // Pre-seed an interrupted Downloading task and a Completed task in DB
        let interrupted = DownloadTask {
            id: "ch-interrupted".to_string(),
            manga_id: "m-1".to_string(),
            manga_title: "Test Series".to_string(),
            chapter_id: "ch-interrupted".to_string(),
            chapter_number: "1".to_string(),
            total_pages: 10,
            downloaded_pages: 4,
            status: DownloadStatus::Downloading {
                current_page: 4,
                total_pages: 10,
            },
            source_id: PRIMARY_SOURCE_ID.to_string(),
        };
        let done = DownloadTask {
            id: "ch-done".to_string(),
            manga_id: "m-1".to_string(),
            manga_title: "Test Series".to_string(),
            chapter_id: "ch-done".to_string(),
            chapter_number: "2".to_string(),
            total_pages: 5,
            downloaded_pages: 5,
            status: DownloadStatus::Completed,
            source_id: PRIMARY_SOURCE_ID.to_string(),
        };
        db.upsert_download_task(&interrupted).unwrap();
        db.upsert_download_task(&done).unwrap();

        let downloader = Downloader::new(db.clone(), temp_dir.path().to_path_buf());
        let loaded = downloader.get_tasks();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].id, "ch-interrupted");
        assert_eq!(loaded[0].status, DownloadStatus::Paused);
        assert_eq!(loaded[1].id, "ch-done");
        assert_eq!(loaded[1].status, DownloadStatus::Completed);

        downloader.clear_completed();
        let remaining = downloader.get_tasks();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "ch-interrupted");

        let persisted = db.load_download_tasks().unwrap();
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0].id, "ch-interrupted");
    }

    #[tokio::test]
    async fn test_set_concurrent_downloads_clamped() {
        let db = Database::open_in_memory().expect("db open failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let downloader = Downloader::new(db, temp_dir.path().to_path_buf());

        assert_eq!(
            downloader.inner.max_concurrent_pages.load(Ordering::Relaxed),
            4
        );
        downloader.set_concurrent_downloads(0);
        assert_eq!(
            downloader.inner.max_concurrent_pages.load(Ordering::Relaxed),
            1
        );
        downloader.set_concurrent_downloads(6);
        assert_eq!(
            downloader.inner.max_concurrent_pages.load(Ordering::Relaxed),
            6
        );
        downloader.set_concurrent_downloads(99);
        assert_eq!(
            downloader.inner.max_concurrent_pages.load(Ordering::Relaxed),
            8
        );
    }

    #[tokio::test]
    async fn test_oneshot_filename_and_cover_404_ignored() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        struct Cover404Provider {
            page_url: String,
            cover_url: String,
        }

        #[async_trait::async_trait]
        impl MangaSource for Cover404Provider {
            fn id(&self) -> &str {
                "cover404"
            }
            fn name(&self) -> &str {
                "Cover404Provider"
            }
            fn kind(&self) -> SourceKind {
                SourceKind::JsonManifest
            }
            fn capabilities(&self) -> SourceCapabilities {
                SourceCapabilities::basic_catalog()
            }
            async fn test_connection(&self) -> anyhow::Result<String> {
                Ok("ok".to_string())
            }
            async fn fetch_catalog(
                &self,
                _filter: &CatalogFilter,
                _limit: usize,
                _offset: usize,
            ) -> anyhow::Result<(Vec<MangaItem>, usize)> {
                Ok((Vec::new(), 0))
            }
            async fn get_manga_details(&self, manga_id: &str) -> anyhow::Result<MangaDetail> {
                Ok(MangaDetail {
                    item: MangaItem {
                        id: manga_id.to_string(),
                        source: "mock".to_string(),
                        title: "Oneshot Manga".to_string(),
                        author: None,
                        cover_url: self.cover_url.clone(),
                        description: "".to_string(),
                        status: "completed".to_string(),
                        tags: vec![],
                        latest_chapter: None,
                        updated_at: None,
                        in_library: false,
                    },
                    chapters: vec![],
                })
            }
            async fn fetch_chapters(
                &self,
                _manga_id: &str,
                _lang: &str,
            ) -> anyhow::Result<Vec<ChapterItem>> {
                Ok(Vec::new())
            }
            async fn fetch_page_urls(&self, _chapter_id: &str) -> anyhow::Result<Vec<PageSource>> {
                Ok(vec![PageSource::simple(self.page_url.clone())])
            }
        }

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind listener failed");
        let local_addr = listener.local_addr().expect("local addr failed");

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.starts_with("GET /cover.jpg") {
                        let body = b"<html>404 Not Found</html>";
                        let resp = format!(
                            "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nContent-Type: text/html\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                        let _ = stream.write_all(body).await;
                    } else {
                        let body = b"\x89PNG\r\n\x1a\nValidPage";
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                        let _ = stream.write_all(body).await;
                    }
                });
            }
        });

        let db = Database::open_in_memory().expect("db open failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let downloader = Downloader::new(db, temp_dir.path().to_path_buf());

        let provider = Arc::new(Cover404Provider {
            page_url: format!("http://{}/page1.png", local_addr),
            cover_url: format!("http://{}/cover.jpg", local_addr),
        });

        let ch = sample_chapter("ch-oneshot-1", "");
        downloader
            .enqueue("manga-oneshot", "Oneshot Manga", &ch, provider)
            .expect("enqueue failed");

        let mut completed = false;
        for _ in 0..50 {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if let Some(t) = downloader.get_tasks().iter().find(|t| t.id == "ch-oneshot-1") {
                if t.status == DownloadStatus::Completed {
                    completed = true;
                    break;
                }
            }
        }
        assert!(completed, "Oneshot task did not complete in time");

        let series_dir = temp_dir.path().join("Oneshot Manga");
        let expected_cbz = series_dir.join("Ch. Oneshot (ch-oneshot-1).cbz");
        assert!(expected_cbz.exists(), "Oneshot CBZ filename mismatch");

        let cover_bytes = std::fs::read(series_dir.join("cover.jpg")).expect("cover fallback missing");
        assert_eq!(cover_bytes, b"\x89PNG\r\n\x1a\nValidPage");
    }

    #[test]
    fn test_detect_image_extension_magic_bytes() {
        assert_eq!(detect_image_extension(b"\xFF\xD8\xFF\xE0jpeg"), "jpg");
        assert_eq!(detect_image_extension(b"\x89PNG\r\n\x1a\npng"), "png");
        assert_eq!(detect_image_extension(b"RIFF\x00\x00\x00\x00WEBPvp8"), "webp");
        assert_eq!(detect_image_extension(b"GIF89agif"), "gif");
        assert_eq!(detect_image_extension(b"BM\x00\x00\x00\x00bmp"), "bmp");
        assert_eq!(detect_image_extension(b"unknown-bytes"), "jpg");
    }

    #[test]
    fn test_collision_free_cbz_filenames_for_same_chapter_number() {
        let name_a = cbz_filename_for_chapter("1", "11111111-aaaa-bbbb-cccc-000000000001");
        let name_b = cbz_filename_for_chapter("1", "22222222-dddd-eeee-ffff-000000000002");
        assert_eq!(name_a, "Ch. 1 [11111111].cbz");
        assert_eq!(name_b, "Ch. 1 [22222222].cbz");
        assert_ne!(name_a, name_b);
    }

    #[tokio::test]
    async fn test_page_404_triggers_url_refresh_and_succeeds() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        struct RefreshingProvider {
            expired_url: String,
            fresh_url: String,
            calls: AtomicUsize,
        }

        #[async_trait::async_trait]
        impl MangaSource for RefreshingProvider {
            fn id(&self) -> &str {
                "refreshing"
            }
            fn name(&self) -> &str {
                "RefreshingProvider"
            }
            fn kind(&self) -> SourceKind {
                SourceKind::JsonManifest
            }
            fn capabilities(&self) -> SourceCapabilities {
                SourceCapabilities::basic_catalog()
            }
            async fn test_connection(&self) -> anyhow::Result<String> {
                Ok("ok".to_string())
            }
            async fn fetch_catalog(
                &self,
                _filter: &CatalogFilter,
                _limit: usize,
                _offset: usize,
            ) -> anyhow::Result<(Vec<MangaItem>, usize)> {
                Ok((Vec::new(), 0))
            }
            async fn get_manga_details(&self, manga_id: &str) -> anyhow::Result<MangaDetail> {
                Ok(MangaDetail {
                    item: MangaItem {
                        id: manga_id.to_string(),
                        source: "mock".to_string(),
                        title: "Refresh Test Manga".to_string(),
                        author: None,
                        cover_url: String::new(),
                        description: String::new(),
                        status: "ongoing".to_string(),
                        tags: vec![],
                        latest_chapter: None,
                        updated_at: None,
                        in_library: false,
                    },
                    chapters: vec![],
                })
            }
            async fn fetch_chapters(
                &self,
                _manga_id: &str,
                _lang: &str,
            ) -> anyhow::Result<Vec<ChapterItem>> {
                Ok(Vec::new())
            }
            async fn fetch_page_urls(&self, _chapter_id: &str) -> anyhow::Result<Vec<PageSource>> {
                let n = self.calls.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    Ok(vec![PageSource::simple(self.expired_url.clone())])
                } else {
                    Ok(vec![PageSource::simple(self.fresh_url.clone())])
                }
            }
        }

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind listener failed");
        let local_addr = listener.local_addr().expect("local addr failed");

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    if req.starts_with("GET /expired") {
                        let body = b"Expired token";
                        let resp = format!(
                            "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                        let _ = stream.write_all(body).await;
                    } else {
                        let body = b"\x89PNG\r\n\x1a\nRefreshedPage";
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                        let _ = stream.write_all(body).await;
                    }
                });
            }
        });

        let db = Database::open_in_memory().expect("db open failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let downloader = Downloader::new(db, temp_dir.path().to_path_buf());

        let provider = Arc::new(RefreshingProvider {
            expired_url: format!("http://{}/expired.png", local_addr),
            fresh_url: format!("http://{}/fresh.png", local_addr),
            calls: AtomicUsize::new(0),
        });

        let ch = sample_chapter("aaaa1111-refresh-test", "7");
        downloader
            .enqueue("manga-refresh", "Refresh Test Manga", &ch, provider.clone())
            .expect("enqueue failed");

        let mut completed = false;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if let Some(t) = downloader
                .get_tasks()
                .iter()
                .find(|t| t.id == "aaaa1111-refresh-test")
            {
                if t.status == DownloadStatus::Completed {
                    completed = true;
                    break;
                }
            }
        }
        assert!(completed, "Download should succeed after 404 URL refresh");
        assert!(
            provider.calls.load(Ordering::SeqCst) >= 2,
            "Provider get_page_urls should have been called again on 404"
        );
    }

    #[tokio::test]
    async fn test_pause_preserves_staged_pages_and_resume_skips_them() {
        use std::sync::atomic::AtomicBool;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let page_hits = Arc::new([
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            AtomicUsize::new(0),
        ]);
        let gate_open = Arc::new(AtomicBool::new(false));
        let gate_notify = Arc::new(Notify::new());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind listener failed");
        let local_addr = listener.local_addr().expect("local addr failed");

        let server_hits = page_hits.clone();
        let server_gate_open = gate_open.clone();
        let server_gate_notify = gate_notify.clone();

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let hits = server_hits.clone();
                let gate_open = server_gate_open.clone();
                let gate_notify = server_gate_notify.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);

                    let (page_idx, body): (usize, &[u8]) = if req.starts_with("GET /page0.png") {
                        (0, b"\x89PNG\r\n\x1a\nStagedPage0")
                    } else if req.starts_with("GET /page1.png") {
                        (1, b"\x89PNG\r\n\x1a\nStagedPage1")
                    } else if req.starts_with("GET /page2.png") {
                        (2, b"\x89PNG\r\n\x1a\nStagedPage2")
                    } else {
                        (3, b"\x89PNG\r\n\x1a\nStagedPage3")
                    };

                    if page_idx >= 2 {
                        while !gate_open.load(Ordering::SeqCst) {
                            let mut notified = std::pin::pin!(gate_notify.notified());
                            let _ = notified.as_mut().enable();
                            if gate_open.load(Ordering::SeqCst) {
                                break;
                            }
                            notified.await;
                        }
                    }

                    hits[page_idx].fetch_add(1, Ordering::SeqCst);

                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: image/png\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                    let _ = stream.write_all(body).await;
                });
            }
        });

        let db = Database::open_in_memory().expect("db open failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let downloader = Downloader::new(db.clone(), temp_dir.path().to_path_buf());

        let urls = vec![
            format!("http://{}/page0.png", local_addr),
            format!("http://{}/page1.png", local_addr),
            format!("http://{}/page2.png", local_addr),
            format!("http://{}/page3.png", local_addr),
        ];
        let provider = Arc::new(MockSourceProvider {
            page_urls: urls,
            fail: false,
        });

        let ch = sample_chapter("ch-pause-resume", "5");
        downloader
            .enqueue("manga-pause", "Pause Test Manga", &ch, provider)
            .expect("enqueue failed");

        // Wait until the first 2 pages have been downloaded and staged on disk
        let mut reached_two = false;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if let Some(t) = downloader
                .get_tasks()
                .iter()
                .find(|t| t.id == "ch-pause-resume")
            {
                if t.downloaded_pages == 2 && t.total_pages == 4 {
                    reached_two = true;
                    break;
                }
            }
        }
        assert!(reached_two, "Task did not stage the first 2 pages in time");

        // Pause mid-chapter while pages 2 & 3 are still gated
        downloader.pause("ch-pause-resume");
        tokio::time::sleep(Duration::from_millis(100)).await;

        let paused_task = downloader
            .get_tasks()
            .into_iter()
            .find(|t| t.id == "ch-pause-resume")
            .expect("paused task missing");
        assert_eq!(paused_task.status, DownloadStatus::Paused);
        assert_eq!(paused_task.downloaded_pages, 2);
        assert_eq!(paused_task.total_pages, 4);

        // Verify staged page files are preserved on disk
        let staging_dir =
            staging_dir_for_task(temp_dir.path(), "Pause Test Manga", "ch-pause-resume");
        assert!(
            staging_dir.exists(),
            "Staging directory should be preserved on pause"
        );
        assert!(staged_page_path(&staging_dir, 0).is_file());
        assert!(staged_page_path(&staging_dir, 1).is_file());
        assert!(!staged_page_path(&staging_dir, 2).exists());
        assert!(!staged_page_path(&staging_dir, 3).exists());

        // Verify persisted progress in SQLite
        let db_tasks = db.load_download_tasks().expect("load_download_tasks failed");
        let db_paused = db_tasks
            .iter()
            .find(|t| t.id == "ch-pause-resume")
            .expect("paused task missing from SQLite");
        assert_eq!(db_paused.status, DownloadStatus::Paused);
        assert_eq!(db_paused.downloaded_pages, 2);
        assert_eq!(db_paused.total_pages, 4);

        // Record server hit counts for already-downloaded pages before resuming
        assert_eq!(page_hits[0].load(Ordering::SeqCst), 1);
        assert_eq!(page_hits[1].load(Ordering::SeqCst), 1);

        // Unblock remaining pages and resume
        gate_open.store(true, Ordering::SeqCst);
        gate_notify.notify_waiters();
        downloader.resume("ch-pause-resume");

        let mut completed = false;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if let Some(t) = downloader
                .get_tasks()
                .iter()
                .find(|t| t.id == "ch-pause-resume")
            {
                if t.status == DownloadStatus::Completed {
                    assert_eq!(t.downloaded_pages, 4);
                    assert_eq!(t.total_pages, 4);
                    completed = true;
                    break;
                }
            }
        }
        assert!(
            completed,
            "Resumed task did not reach Completed status in time"
        );

        // Already-downloaded pages must have 0 additional network hits on resume
        assert_eq!(
            page_hits[0].load(Ordering::SeqCst),
            1,
            "Page 0 should not be re-downloaded on resume"
        );
        assert_eq!(
            page_hits[1].load(Ordering::SeqCst),
            1,
            "Page 1 should not be re-downloaded on resume"
        );
        assert!(
            page_hits[2].load(Ordering::SeqCst) >= 1,
            "Page 2 should be downloaded on resume"
        );
        assert!(
            page_hits[3].load(Ordering::SeqCst) >= 1,
            "Page 3 should be downloaded on resume"
        );

        // Verify staging directory is cleaned up after CBZ creation
        assert!(
            !staging_dir.exists(),
            "Staging directory should be removed after completion"
        );

        // Verify final CBZ contains all 4 pages with expected contents
        let expected_cbz = temp_dir
            .path()
            .join("Pause Test Manga")
            .join(cbz_filename_for_chapter("5", "ch-pause-resume"));
        assert!(expected_cbz.exists(), "Final CBZ archive missing");

        let file = std::fs::File::open(&expected_cbz).expect("open CBZ failed");
        let mut archive = zip::ZipArchive::new(file).expect("parse CBZ failed");
        assert_eq!(archive.len(), 4);

        let expected_pages: [(&str, &[u8]); 4] = [
            ("001.png", b"\x89PNG\r\n\x1a\nStagedPage0"),
            ("002.png", b"\x89PNG\r\n\x1a\nStagedPage1"),
            ("003.png", b"\x89PNG\r\n\x1a\nStagedPage2"),
            ("004.png", b"\x89PNG\r\n\x1a\nStagedPage3"),
        ];
        for (name, expected_bytes) in expected_pages {
            let mut entry = archive.by_name(name).expect("CBZ page entry missing");
            let mut actual = Vec::new();
            entry
                .read_to_end(&mut actual)
                .expect("read CBZ entry failed");
            assert_eq!(actual.as_slice(), expected_bytes);
        }
    }

    #[tokio::test]
    async fn test_cancel_cleans_up_staging_dir() {
        let db = Database::open_in_memory().expect("db open failed");
        let temp_dir = tempfile::tempdir().expect("tempdir failed");

        let paused_task = DownloadTask {
            id: "ch-cancel-stage".to_string(),
            manga_id: "m-cancel".to_string(),
            manga_title: "Cancel Test Manga".to_string(),
            chapter_id: "ch-cancel-stage".to_string(),
            chapter_number: "3".to_string(),
            total_pages: 4,
            downloaded_pages: 1,
            status: DownloadStatus::Paused,
            source_id: PRIMARY_SOURCE_ID.to_string(),
        };
        db.upsert_download_task(&paused_task)
            .expect("upsert failed");

        let staging_dir =
            staging_dir_for_task(temp_dir.path(), "Cancel Test Manga", "ch-cancel-stage");
        std::fs::create_dir_all(&staging_dir).expect("create staging dir failed");
        write_staged_page(&staging_dir, 0, b"\x89PNG\r\n\x1a\nPartialPage")
            .expect("write staged page failed");
        assert!(staging_dir.exists());

        let downloader = Downloader::new(db, temp_dir.path().to_path_buf());
        downloader.cancel("ch-cancel-stage");

        assert!(downloader.get_tasks().is_empty());
        assert!(
            !staging_dir.exists(),
            "Staging directory should be removed when task is cancelled"
        );
    }

    #[test]
    fn test_assemble_cbz_overwrites_existing_with_stored_zip_and_no_tmp_leak() {
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let target_dir = temp_dir.path().join("Series");
        let staging_dir = target_dir.join(".staging_ch1");
        std::fs::create_dir_all(&staging_dir).expect("create staging dir failed");

        let cbz_path = target_dir.join("Ch. 1 [abcd1234].cbz");

        // Pre-seed an existing CBZ file to verify safe overwrite on Windows
        let old_page = b"\xFF\xD8\xFF\xE0OldJpegData".to_vec();
        create_cbz_archive(&cbz_path, &[old_page]).expect("create initial CBZ failed");
        assert!(cbz_path.is_file());

        // Stage new pages and overwrite existing CBZ
        let new_page1 = b"\x89PNG\r\n\x1a\nNewPageOneBytes";
        let new_page2 = b"\xFF\xD8\xFF\xE0NewPageTwoBytes";
        write_staged_page(&staging_dir, 0, new_page1).expect("stage page 0 failed");
        write_staged_page(&staging_dir, 1, new_page2).expect("stage page 1 failed");

        assemble_cbz_from_staged_files(&staging_dir, 2, &cbz_path)
            .expect("assemble_cbz_from_staged_files should cleanly overwrite existing CBZ");

        // Verify valid Stored ZIP with the new pages
        let file = std::fs::File::open(&cbz_path).expect("open overwritten CBZ failed");
        let mut archive = zip::ZipArchive::new(file).expect("parse overwritten CBZ failed");
        assert_eq!(archive.len(), 2);

        {
            let mut e1 = archive.by_name("001.png").expect("001.png missing");
            assert_eq!(e1.compression(), zip::CompressionMethod::Stored);
            let mut buf = Vec::new();
            e1.read_to_end(&mut buf).expect("read 001.png failed");
            assert_eq!(buf.as_slice(), new_page1);
        }
        {
            let mut e2 = archive.by_name("002.jpg").expect("002.jpg missing");
            assert_eq!(e2.compression(), zip::CompressionMethod::Stored);
            let mut buf = Vec::new();
            e2.read_to_end(&mut buf).expect("read 002.jpg failed");
            assert_eq!(buf.as_slice(), new_page2);
        }

        // Verify no leftover .tmp_* or .bak_* files in target_dir
        let leftover: Vec<String> = std::fs::read_dir(&target_dir)
            .expect("read target_dir failed")
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.starts_with(".tmp_") || name.starts_with(".bak_"))
            .collect();
        assert!(
            leftover.is_empty(),
            "Found unexpected leftover temp/backup files: {leftover:?}"
        );

        // Verify error path removes .tmp_* and preserves existing CBZ
        let broken_staging = target_dir.join(".staging_broken");
        std::fs::create_dir_all(&broken_staging).expect("create broken staging failed");
        write_staged_page(&broken_staging, 0, new_page1).expect("stage page 0 failed");
        // Page 1 intentionally missing -> assembly must fail and clean up .tmp_*
        let err = assemble_cbz_from_staged_files(&broken_staging, 2, &cbz_path);
        assert!(err.is_err(), "Missing staged page should return an error");

        let leftover_after_err: Vec<String> = std::fs::read_dir(&target_dir)
            .expect("read target_dir failed")
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.starts_with(".tmp_") || name.starts_with(".bak_"))
            .collect();
        assert!(
            leftover_after_err.is_empty(),
            "Error path leaked temp files: {leftover_after_err:?}"
        );
        assert!(
            cbz_path.is_file(),
            "Existing CBZ should remain intact when assembly fails"
        );
    }

    #[tokio::test]
    async fn test_active_downloads_count_includes_pending_and_downloading() {
        let dir = tempfile::tempdir().expect("tempdir failed");
        let db = Database::open_in_memory().expect("db open failed");
        let downloader = Downloader::new(db, dir.path().to_path_buf());

        {
            let mut tasks = downloader.inner.tasks.lock().expect("tasks lock");
            let make_task = |id: &str, status: DownloadStatus| DownloadTask {
                id: id.to_string(),
                source_id: "mangadex".to_string(),
                manga_id: "m1".to_string(),
                manga_title: "Series".to_string(),
                chapter_id: id.to_string(),
                chapter_number: "1".to_string(),
                total_pages: 10,
                downloaded_pages: 0,
                status,
            };
            tasks.push(make_task("t-pending", DownloadStatus::Pending));
            tasks.push(make_task(
                "t-downloading",
                DownloadStatus::Downloading {
                    current_page: 5,
                    total_pages: 10,
                },
            ));
            tasks.push(make_task("t-paused", DownloadStatus::Paused));
            tasks.push(make_task(
                "t-failed",
                DownloadStatus::Failed("timeout".to_string()),
            ));
            tasks.push(make_task("t-completed", DownloadStatus::Completed));
        }

        assert_eq!(downloader.active_downloads_count(), 2);
    }
}
