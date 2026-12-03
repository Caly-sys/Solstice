use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use directories::ProjectDirs;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::types::{
    format_chapter_number_label, resolve_resume_target, BookFormat, BookMetadata,
    CustomSourceConfig, DownloadStatus, DownloadTask, LastReadRecord, ResolvableChapter,
    ResumeTarget, SourceAuth, SourceKind,
};

/// Bookmark entry attached to a book and page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bookmark {
    pub id: i64,
    pub book_id: i64,
    pub page_index: usize,
    pub note: Option<String>,
    pub created_at: i64,
}

/// Reading history record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadingHistoryEntry {
    pub id: i64,
    pub book_id: i64,
    pub page_index: usize,
    pub timestamp: i64,
}

/// Reading history record for an online manga chapter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OnlineHistoryEntry {
    pub id: i64,
    #[serde(default = "crate::types::default_source_id")]
    pub source_id: String,
    pub manga_id: String,
    pub manga_title: String,
    pub cover_url: String,
    pub chapter_id: String,
    pub chapter_number: String,
    pub chapter_title: String,
    pub page_index: usize,
    pub total_pages: usize,
    pub updated_at: i64,
}

/// Series entity representing a grouped manga, comic, or novel title.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Series {
    pub id: Option<i64>,
    pub title: String,
    pub source_id: Option<String>,
    pub cover_path: Option<PathBuf>,
    pub is_favorite: bool,
    pub updated_at: i64,
}

/// Chapter entity attached to a Series.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DbChapter {
    pub id: Option<i64>,
    pub series_id: i64,
    pub title: String,
    pub chapter_number: f64,
    pub file_path: PathBuf,
    pub page_count: usize,
    pub current_page: usize,
    pub is_read: bool,
}

/// Series combined with its sorted chapters.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SeriesWithChapters {
    pub series: Series,
    pub chapters: Vec<DbChapter>,
}

/// Thread-safe SQLite database manager for Solstice.
#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
    covers_dir: PathBuf,
    is_in_memory: bool,
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database")
            .field("covers_dir", &self.covers_dir)
            .field("is_in_memory", &self.is_in_memory)
            .finish()
    }
}

impl Database {
    /// Opens the SQLite database.
    /// If `db_path` is `None`, defaults to `<user_data_dir>/solstice/solstice.db`
    /// (via `ProjectDirs`), falling back to `./solstice.db`.
    pub fn open(db_path: Option<PathBuf>) -> anyhow::Result<Self> {
        let (path, covers_dir) = match db_path {
            Some(p) => {
                let covers = p
                    .parent()
                    .map(|dir| dir.join("covers"))
                    .unwrap_or_else(|| PathBuf::from("./cache/covers"));
                (p, covers)
            }
            None => {
                if let Some(proj_dirs) = ProjectDirs::from("com", "solstice", "solstice") {
                    let db_file = proj_dirs.data_dir().join("solstice.db");
                    let covers = proj_dirs.cache_dir().join("covers");
                    (db_file, covers)
                } else {
                    (PathBuf::from("./solstice.db"), PathBuf::from("./cache/covers"))
                }
            }
        };

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(&path)?;
        let _ = conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;");
        init_schema(&conn)?;

        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
            covers_dir,
            is_in_memory: false,
        };
        let _ = db.migrate_series_grouping_and_covers();
        Ok(db)
    }

    /// Opens an in-memory SQLite database for unit tests or ephemeral sessions.
    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        init_schema(&conn)?;
        let covers_dir = std::env::temp_dir().join("solstice_test_covers");

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            covers_dir,
            is_in_memory: true,
        })
    }

    /// Returns true if backed by an in-memory SQLite database.
    pub fn is_in_memory(&self) -> bool {
        self.is_in_memory
    }

    /// Configures a custom covers directory (useful for testing or relocated caches).
    pub fn with_covers_dir(mut self, covers_dir: PathBuf) -> Self {
        self.covers_dir = covers_dir;
        self
    }

    /// Returns reference to covers directory path.
    pub fn covers_dir(&self) -> &Path {
        &self.covers_dir
    }

    /// Toggles favorite status for a book, returning the new state.
    pub fn toggle_favorite(&self, id: i64) -> anyhow::Result<bool> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let current: i64 = conn.query_row(
            "SELECT is_favorite FROM books WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )?;

        let new_val = if current == 0 { 1 } else { 0 };
        conn.execute(
            "UPDATE books SET is_favorite = ?1 WHERE id = ?2",
            params![new_val, id],
        )?;

        Ok(new_val == 1)
    }

    /// Inserts a new book or updates an existing book.
    /// Returns the book `id`.
    pub fn insert_or_update_book(&self, meta: &BookMetadata) -> anyhow::Result<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let now = now_secs();
        let created_at = if meta.created_at == 0 { now } else { meta.created_at };
        let updated_at = if meta.updated_at == 0 { now } else { meta.updated_at };
        let path_str = meta.path.to_string_lossy().to_string();
        let cover_str = meta.cover_path.as_ref().map(|p| p.to_string_lossy().to_string());

        // If an explicit ID is supplied, attempt updating that row first
        if let Some(id) = meta.id {
            let updated = conn.execute(
                "UPDATE books
                 SET path = ?1,
                     title = ?2,
                     format = ?3,
                     total_pages = ?4,
                     last_page = ?5,
                     progress_percent = ?6,
                     cover_path = COALESCE(?7, cover_path),
                     updated_at = ?8,
                     is_favorite = ?9,
                     unread_count = ?10
                 WHERE id = ?11",
                params![
                    path_str,
                    meta.title,
                    meta.format.as_str(),
                    meta.total_pages as i64,
                    meta.last_page as i64,
                    meta.progress_percent as f64,
                    cover_str,
                    updated_at,
                    if meta.is_favorite { 1 } else { 0 },
                    meta.unread_count as i64,
                    id,
                ],
            )?;

            if updated > 0 {
                return Ok(id);
            }
        }

        // Insert or update on conflict by unique path (preserve reading progress & favorite state)
        let id: i64 = conn.query_row(
            "INSERT INTO books (
                 path, title, format, total_pages, last_page,
                 progress_percent, cover_path, created_at, updated_at,
                 is_favorite, unread_count, is_missing
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0)
             ON CONFLICT(path) DO UPDATE SET
                 title = excluded.title,
                 format = excluded.format,
                 total_pages = CASE WHEN excluded.total_pages > 0 THEN excluded.total_pages ELSE books.total_pages END,
                 cover_path = COALESCE(excluded.cover_path, books.cover_path),
                 updated_at = excluded.updated_at,
                 is_missing = 0
             RETURNING id",
            params![
                path_str,
                meta.title,
                meta.format.as_str(),
                meta.total_pages as i64,
                meta.last_page as i64,
                meta.progress_percent as f64,
                cover_str,
                created_at,
                updated_at,
                if meta.is_favorite { 1 } else { 0 },
                meta.unread_count as i64,
            ],
            |row| row.get(0),
        )?;

        Ok(id)
    }

    /// Fetches a book by its primary key `id`.
    pub fn get_book(&self, id: i64) -> anyhow::Result<Option<BookMetadata>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, path, title, format, total_pages, last_page,
                    progress_percent, cover_path, created_at, updated_at,
                    is_favorite, unread_count
             FROM books
             WHERE id = ?1",
        )?;

        let mut rows = stmt.query(params![id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_book(row)?))
        } else {
            Ok(None)
        }
    }

    /// Fetches a book by its file path.
    pub fn get_book_by_path(&self, path: &Path) -> anyhow::Result<Option<BookMetadata>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let path_str = path.to_string_lossy().to_string();
        let mut stmt = conn.prepare(
            "SELECT id, path, title, format, total_pages, last_page,
                    progress_percent, cover_path, created_at, updated_at,
                    is_favorite, unread_count
             FROM books
             WHERE path = ?1",
        )?;

        let mut rows = stmt.query(params![path_str])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row_to_book(row)?))
        } else {
            Ok(None)
        }
    }

    /// Lists books, optionally filtering by search query matching title or path.
    /// Results are sorted by most recently updated first.
    pub fn list_books(&self, query: Option<&str>) -> anyhow::Result<Vec<BookMetadata>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let books = match query.map(str::trim).filter(|q| !q.is_empty()) {
            Some(q) => {
                let pattern = escape_like_pattern(q);
                let mut stmt = conn.prepare(
                    "SELECT id, path, title, format, total_pages, last_page,
                            progress_percent, cover_path, created_at, updated_at,
                            is_favorite, unread_count
                     FROM books
                     WHERE (title LIKE ?1 ESCAPE '\\' OR path LIKE ?1 ESCAPE '\\') AND is_missing = 0
                     ORDER BY updated_at DESC",
                )?;
                let rows = stmt.query_map(params![pattern], row_to_book)?;
                let mut result = Vec::new();
                for book in rows {
                    result.push(book?);
                }
                result
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT id, path, title, format, total_pages, last_page,
                            progress_percent, cover_path, created_at, updated_at,
                            is_favorite, unread_count
                     FROM books
                     WHERE is_missing = 0
                     ORDER BY updated_at DESC",
                )?;
                let rows = stmt.query_map([], row_to_book)?;
                let mut result = Vec::new();
                for book in rows {
                    result.push(book?);
                }
                result
            }
        };

        Ok(books)
    }

    /// Updates reading progress (`last_page` and `total_pages`), recalculates
    /// `progress_percent`, and records an entry in `reading_history`.
    pub fn update_progress(
        &self,
        book_id: i64,
        last_page: usize,
        total_pages: usize,
    ) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let now = now_secs();
        let progress_percent = crate::types::compute_progress_percent(last_page, total_pages);

        let updated = conn.execute(
            "UPDATE books
             SET last_page = ?1,
                 total_pages = ?2,
                 progress_percent = ?3,
                 updated_at = ?4
             WHERE id = ?5",
            params![
                last_page as i64,
                total_pages as i64,
                progress_percent as f64,
                now,
                book_id,
            ],
        )?;

        if updated == 0 {
            anyhow::bail!("Book with id {book_id} not found");
        }

        conn.execute(
            "INSERT INTO reading_history (book_id, page_index, timestamp)
             VALUES (?1, ?2, ?3)",
            params![book_id, last_page as i64, now],
        )?;

        Ok(())
    }

    /// Deletes a book by its `id`.
    /// Reading history and bookmarks are automatically removed via CASCADE.
    pub fn delete_book(&self, id: i64) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let deleted = conn.execute("DELETE FROM books WHERE id = ?1", params![id])?;
        if deleted == 0 {
            anyhow::bail!("Book with id {id} not found");
        }

        Ok(())
    }

    /// Saves thumbnail cover bytes using a deterministic hash filename in `<covers_dir>`,
    /// creates parent directories, updates `cover_path` in `books`, and returns the `PathBuf`.
    pub fn save_cover(&self, book_id: i64, image_bytes: &[u8]) -> anyhow::Result<PathBuf> {
        if image_bytes.is_empty() {
            anyhow::bail!("Cover image bytes cannot be empty for book_id {book_id}");
        }

        let ext = if image_bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
            "png"
        } else {
            "jpg"
        };

        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let (book_path, book_title): (String, String) = conn
            .query_row(
                "SELECT path, title FROM books WHERE id = ?1",
                params![book_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| anyhow::anyhow!("Book with id {book_id} not found"))?;

        let hash_key = if !book_path.is_empty() {
            format!("book:{book_path}")
        } else {
            format!("book_title:{book_title}")
        };
        std::fs::create_dir_all(&self.covers_dir)?;
        let cover_path = self.covers_dir.join(deterministic_cover_filename(&hash_key, ext));
        std::fs::write(&cover_path, image_bytes)?;

        let now = now_secs();
        let path_str = cover_path.to_string_lossy().to_string();

        conn.execute(
            "UPDATE books
             SET cover_path = ?1,
                 updated_at = ?2
             WHERE id = ?3",
            params![path_str, now, book_id],
        )?;

        Ok(cover_path)
    }

    /// Saves a series cover thumbnail into `<covers_dir>` using a deterministic hash
    /// derived from `source_id` (e.g. MangaDex UUID) or normalized series title.
    pub fn save_series_cover(
        &self,
        series_title: &str,
        source_id: Option<&str>,
        image_bytes: &[u8],
    ) -> anyhow::Result<PathBuf> {
        if image_bytes.is_empty() {
            anyhow::bail!("Cover image bytes cannot be empty for series '{series_title}'");
        }

        let ext = if image_bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
            "png"
        } else {
            "jpg"
        };

        let key = match source_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(sid) => format!("series_src:{sid}"),
            None => format!("series_title:{}", normalize_series_title(series_title).to_lowercase()),
        };

        std::fs::create_dir_all(&self.covers_dir)?;
        let cover_path = self.covers_dir.join(deterministic_cover_filename(&key, ext));
        std::fs::write(&cover_path, image_bytes)?;
        Ok(cover_path)
    }

    /// Adds a bookmark for a specific book and page index.
    pub fn add_bookmark(
        &self,
        book_id: i64,
        page_index: usize,
        note: Option<&str>,
    ) -> anyhow::Result<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let now = now_secs();
        let id: i64 = conn.query_row(
            "INSERT INTO bookmarks (book_id, page_index, note, created_at)
             VALUES (?1, ?2, ?3, ?4)
             RETURNING id",
            params![book_id, page_index as i64, note, now],
            |row| row.get(0),
        )?;

        Ok(id)
    }

    /// Fetches all bookmarks for a specific book.
    pub fn get_bookmarks(&self, book_id: i64) -> anyhow::Result<Vec<Bookmark>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, book_id, page_index, note, created_at
             FROM bookmarks
             WHERE book_id = ?1
             ORDER BY page_index ASC",
        )?;

        let rows = stmt.query_map(params![book_id], |row| {
            let id: i64 = row.get(0)?;
            let b_id: i64 = row.get(1)?;
            let page_index: i64 = row.get(2)?;
            let note: Option<String> = row.get(3)?;
            let created_at: i64 = row.get(4)?;

            Ok(Bookmark {
                id,
                book_id: b_id,
                page_index: page_index.max(0) as usize,
                note,
                created_at,
            })
        })?;

        let mut bookmarks = Vec::new();
        for b in rows {
            bookmarks.push(b?);
        }

        Ok(bookmarks)
    }

    /// Deletes a bookmark by its primary key `id`.
    pub fn delete_bookmark(&self, bookmark_id: i64) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let deleted = conn.execute("DELETE FROM bookmarks WHERE id = ?1", params![bookmark_id])?;
        if deleted == 0 {
            anyhow::bail!("Bookmark with id {bookmark_id} not found");
        }

        Ok(())
    }

    /// Fetches the recent reading history for a book.
    pub fn get_reading_history(
        &self,
        book_id: i64,
        limit: usize,
    ) -> anyhow::Result<Vec<ReadingHistoryEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, book_id, page_index, timestamp
             FROM reading_history
             WHERE book_id = ?1
             ORDER BY timestamp DESC, id DESC
             LIMIT ?2",
        )?;

        let rows = stmt.query_map(params![book_id, limit as i64], |row| {
            let id: i64 = row.get(0)?;
            let b_id: i64 = row.get(1)?;
            let page_index: i64 = row.get(2)?;
            let timestamp: i64 = row.get(3)?;

            Ok(ReadingHistoryEntry {
                id,
                book_id: b_id,
                page_index: page_index.max(0) as usize,
                timestamp,
            })
        })?;

        let mut history = Vec::new();
        for item in rows {
            history.push(item?);
        }

        Ok(history)
    }

    /// Gets an existing series by normalized title (or source_id) or creates a new one,
    /// returning the series `id`.
    pub fn get_or_create_series(
        &self,
        title: &str,
        source_id: Option<&str>,
        cover_path: Option<&Path>,
    ) -> anyhow::Result<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let normalized = normalize_series_title(title);
        let effective_title = if normalized.is_empty() {
            title.trim().to_string()
        } else {
            normalized
        };

        let existing_by_source: Option<(i64, Option<String>)> = match source_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(sid) => conn
                .query_row(
                    "SELECT id, cover_path FROM series WHERE source_id = ?1",
                    params![sid],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .ok(),
            None => None,
        };

        let existing: rusqlite::Result<(i64, Option<String>)> = match existing_by_source {
            Some(found) => Ok(found),
            None => conn.query_row(
                "SELECT id, cover_path FROM series WHERE LOWER(title) = LOWER(?1)",
                params![effective_title],
                |row| Ok((row.get(0)?, row.get(1)?)),
            ),
        };

        let now = now_secs();

        match existing {
            Ok((id, current_cover)) => {
                if let Some(sid) = source_id.map(str::trim).filter(|s| !s.is_empty()) {
                    let _ = conn.execute(
                        "UPDATE series SET source_id = COALESCE(source_id, ?1) WHERE id = ?2",
                        params![sid, id],
                    );
                }
                if let Some(path) = cover_path {
                    let should_replace = match current_cover {
                        None => true,
                        Some(ref cur) => {
                            let cur_path = Path::new(cur);
                            !cur_path.exists() || is_numeric_cover_filename(cur_path)
                        }
                    };
                    if should_replace {
                        if let Some(cover_str) = path.to_str() {
                            let _ = conn.execute(
                                "UPDATE series SET cover_path = ?1, updated_at = ?2 WHERE id = ?3",
                                params![cover_str, now, id],
                            );
                        }
                    }
                }
                Ok(id)
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                let cover_str = cover_path.and_then(|p| p.to_str());
                conn.execute(
                    "INSERT INTO series (title, source_id, cover_path, is_favorite, updated_at)
                     VALUES (?1, ?2, ?3, 0, ?4)",
                    params![effective_title, source_id, cover_str, now],
                )?;
                Ok(conn.last_insert_rowid())
            }
            Err(e) => Err(anyhow::anyhow!("Query series error: {e}")),
        }
    }

    /// Associates a series row with its remote provider ID (e.g. `"mangadex"` or custom source ID).
    pub fn set_series_provider_id(&self, series_id: i64, provider_id: &str) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;
        let effective = if provider_id.trim().is_empty() {
            "mangadex"
        } else {
            provider_id.trim()
        };
        conn.execute(
            "UPDATE series SET provider_id = ?1 WHERE id = ?2",
            params![effective, series_id],
        )?;
        Ok(())
    }

    /// Reads the provider ID for a series row, defaulting to `"mangadex"`.
    pub fn get_series_provider_id(&self, series_id: i64) -> anyhow::Result<String> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;
        let res: rusqlite::Result<String> = conn.query_row(
            "SELECT provider_id FROM series WHERE id = ?1",
            params![series_id],
            |row| row.get(0),
        );
        match res {
            Ok(p) if !p.trim().is_empty() => Ok(p),
            Ok(_) | Err(rusqlite::Error::QueryReturnedNoRows) => Ok("mangadex".to_string()),
            Err(e) => Err(e.into()),
        }
    }

    /// Updates the cover image path for a series.
    pub fn update_series_cover(&self, series_id: i64, cover_path: &Path) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;
        let cover_str = cover_path.to_str().unwrap_or_default();
        conn.execute(
            "UPDATE series SET cover_path = ?1 WHERE id = ?2",
            params![cover_str, series_id],
        )?;
        Ok(())
    }

    /// Toggles favorite status for a series, returning the new state.
    pub fn toggle_series_favorite(&self, series_id: i64) -> anyhow::Result<bool> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let current: i64 = conn.query_row(
            "SELECT is_favorite FROM series WHERE id = ?1",
            params![series_id],
            |row| row.get(0),
        )?;

        let new_val = if current == 0 { 1 } else { 0 };
        conn.execute(
            "UPDATE series SET is_favorite = ?1 WHERE id = ?2",
            params![new_val, series_id],
        )?;

        Ok(new_val == 1)
    }

    /// Inserts or updates a chapter record attached to a series.
    /// Preserves `current_page` and `is_read` on conflict, and returns the real chapter `id`.
    pub fn insert_or_update_chapter(&self, ch: &DbChapter) -> anyhow::Result<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let path_str = ch.file_path.to_str().unwrap_or_default();
        let is_read_int = if ch.is_read { 1 } else { 0 };

        let now = now_secs();

        let ch_id: i64 = conn.query_row(
            "INSERT INTO chapters (series_id, title, chapter_number, file_path, page_count, current_page, is_read, is_missing)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
             ON CONFLICT(file_path) DO UPDATE SET
                 series_id = excluded.series_id,
                 title = excluded.title,
                 chapter_number = excluded.chapter_number,
                 page_count = CASE WHEN excluded.page_count > 0 THEN excluded.page_count ELSE chapters.page_count END,
                 is_missing = 0
             RETURNING id",
            params![
                ch.series_id,
                ch.title,
                ch.chapter_number,
                path_str,
                ch.page_count as i64,
                ch.current_page as i64,
                is_read_int,
            ],
            |row| row.get(0),
        )?;

        // Bump series updated_at
        let _ = conn.execute(
            "UPDATE series SET updated_at = ?1 WHERE id = ?2",
            params![now, ch.series_id],
        );

        Ok(ch_id)
    }

    /// Lists all series with their attached non-missing chapters.
    pub fn list_series(&self, query: Option<&str>) -> anyhow::Result<Vec<SeriesWithChapters>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let trimmed_query = query.map(str::trim).filter(|q| !q.is_empty());

        let map_series_row = |row: &rusqlite::Row| -> rusqlite::Result<Series> {
            let id: i64 = row.get(0)?;
            let title: String = row.get(1)?;
            let source_id: Option<String> = row.get(2)?;
            let cover_path_str: Option<String> = row.get(3)?;
            let is_favorite: i64 = row.get(4)?;
            let updated_at: i64 = row.get(5)?;

            Ok(Series {
                id: Some(id),
                title,
                source_id,
                cover_path: cover_path_str.map(PathBuf::from),
                is_favorite: is_favorite == 1,
                updated_at,
            })
        };

        let all_series: Vec<Series> = match trimmed_query {
            Some(q) => {
                let pattern = escape_like_pattern(q);
                let mut stmt = conn.prepare(
                    "SELECT id, title, source_id, cover_path, is_favorite, updated_at
                     FROM series
                     WHERE title LIKE ?1 ESCAPE '\\'
                       AND EXISTS (SELECT 1 FROM chapters c WHERE c.series_id = series.id AND c.is_missing = 0)
                     ORDER BY updated_at DESC, id DESC",
                )?;
                let rows = stmt.query_map(params![pattern], map_series_row)?;
                let mut list = Vec::new();
                for item in rows {
                    list.push(item?);
                }
                list
            }
            None => {
                let mut stmt = conn.prepare(
                    "SELECT id, title, source_id, cover_path, is_favorite, updated_at
                     FROM series
                     WHERE EXISTS (SELECT 1 FROM chapters c WHERE c.series_id = series.id AND c.is_missing = 0)
                     ORDER BY updated_at DESC, id DESC",
                )?;
                let rows = stmt.query_map([], map_series_row)?;
                let mut list = Vec::new();
                for item in rows {
                    list.push(item?);
                }
                list
            }
        };

        let mut result = Vec::with_capacity(all_series.len());
        for s in all_series {
            let s_id = s.id.unwrap_or(0);
            let mut ch_stmt = conn.prepare(
                "SELECT id, series_id, title, chapter_number, file_path, page_count, current_page, is_read
                 FROM chapters
                 WHERE series_id = ?1 AND is_missing = 0
                 ORDER BY chapter_number ASC, id ASC",
            )?;

            let ch_rows = ch_stmt.query_map(params![s_id], |row| {
                let id: i64 = row.get(0)?;
                let series_id: i64 = row.get(1)?;
                let title: String = row.get(2)?;
                let chapter_number: f64 = row.get(3)?;
                let file_path_str: String = row.get(4)?;
                let page_count: i64 = row.get(5)?;
                let current_page: i64 = row.get(6)?;
                let is_read: i64 = row.get(7)?;

                Ok(DbChapter {
                    id: Some(id),
                    series_id,
                    title,
                    chapter_number,
                    file_path: PathBuf::from(file_path_str),
                    page_count: page_count.max(0) as usize,
                    current_page: current_page.max(0) as usize,
                    is_read: is_read == 1,
                })
            })?;

            let mut chapters = Vec::new();
            for ch in ch_rows {
                chapters.push(ch?);
            }

            result.push(SeriesWithChapters {
                series: s,
                chapters,
            });
        }

        Ok(result)
    }

    /// Returns all non-missing chapters for a specific series, sorted by chapter number ascending.
    pub fn get_series_chapters(&self, series_id: i64) -> anyhow::Result<Vec<DbChapter>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, series_id, title, chapter_number, file_path, page_count, current_page, is_read
             FROM chapters
             WHERE series_id = ?1 AND is_missing = 0
             ORDER BY chapter_number ASC, id ASC",
        )?;

        let rows = stmt.query_map(params![series_id], |row| {
            let id: i64 = row.get(0)?;
            let s_id: i64 = row.get(1)?;
            let title: String = row.get(2)?;
            let chapter_number: f64 = row.get(3)?;
            let file_path_str: String = row.get(4)?;
            let page_count: i64 = row.get(5)?;
            let current_page: i64 = row.get(6)?;
            let is_read: i64 = row.get(7)?;

            Ok(DbChapter {
                id: Some(id),
                series_id: s_id,
                title,
                chapter_number,
                file_path: PathBuf::from(file_path_str),
                page_count: page_count.max(0) as usize,
                current_page: current_page.max(0) as usize,
                is_read: is_read == 1,
            })
        })?;

        let mut chapters = Vec::new();
        for item in rows {
            chapters.push(item?);
        }

        Ok(chapters)
    }

    /// Sets read status for a chapter by ID and records recency timestamp.
    pub fn mark_chapter_read(&self, chapter_id: i64, is_read: bool) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        if is_read {
            let updated_at = now_secs();
            conn.execute(
                "UPDATE chapters SET is_read = 1, current_page = 0, updated_at = ?1 WHERE id = ?2",
                params![updated_at, chapter_id],
            )?;
        } else {
            conn.execute(
                "UPDATE chapters SET is_read = 0, updated_at = 0 WHERE id = ?1",
                params![chapter_id],
            )?;
        }

        Ok(())
    }

    /// Updates reading progress for a chapter. If current_page + 1 >= page_count, automatically marks as read.
    pub fn update_chapter_progress(
        &self,
        chapter_id: i64,
        current_page: usize,
        page_count: usize,
    ) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let is_read = if page_count > 0 && current_page + 1 >= page_count {
            1
        } else {
            0
        };
        let now = now_secs();

        conn.execute(
            "UPDATE chapters SET current_page = ?1, page_count = ?2, is_read = MAX(is_read, ?3), updated_at = ?4 WHERE id = ?5",
            params![current_page as i64, page_count as i64, is_read, now, chapter_id],
        )?;

        conn.execute(
            "UPDATE series SET updated_at = ?1 WHERE id = (SELECT series_id FROM chapters WHERE id = ?2)",
            params![now, chapter_id],
        )?;

        Ok(())
    }

    /// Retrieves an application setting string by its key.
    pub fn get_setting(&self, key: &str) -> anyhow::Result<Option<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare("SELECT value FROM app_settings WHERE key = ?1")?;
        let mut rows = stmt.query(params![key])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }

    /// Stores or updates an application setting by key.
    pub fn set_setting(&self, key: &str, value: &str) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Fetches a single series with its chapters by series ID.
    pub fn get_series_by_id(&self, series_id: i64) -> anyhow::Result<Option<SeriesWithChapters>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let series_res: rusqlite::Result<Series> = conn.query_row(
            "SELECT id, title, source_id, cover_path, is_favorite, updated_at FROM series WHERE id = ?1",
            params![series_id],
            |row| {
                let id: i64 = row.get(0)?;
                let title: String = row.get(1)?;
                let source_id: Option<String> = row.get(2)?;
                let cover_path_str: Option<String> = row.get(3)?;
                let is_favorite: i64 = row.get(4)?;
                let updated_at: i64 = row.get(5)?;

                Ok(Series {
                    id: Some(id),
                    title,
                    source_id,
                    cover_path: cover_path_str.map(PathBuf::from),
                    is_favorite: is_favorite == 1,
                    updated_at,
                })
            },
        );

        let series = match series_res {
            Ok(s) => s,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e.into()),
        };

        drop(conn);
        let chapters = self.get_series_chapters(series_id)?;
        Ok(Some(SeriesWithChapters { series, chapters }))
    }

    /// Removes a series, its chapters, and any matching legacy `books` rows from the database.
    pub fn remove_series(&self, series_id: i64) -> anyhow::Result<()> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let tx = conn.transaction()?;

        let file_paths: Vec<String> = {
            let mut stmt = tx.prepare("SELECT file_path FROM chapters WHERE series_id = ?1")?;
            let rows = stmt.query_map(params![series_id], |row| row.get::<_, String>(0))?;
            rows.filter_map(Result::ok).collect()
        };

        for fp in &file_paths {
            tx.execute("DELETE FROM books WHERE path = ?1", params![fp])?;
        }

        tx.execute("DELETE FROM chapters WHERE series_id = ?1", params![series_id])?;
        tx.execute("DELETE FROM series WHERE id = ?1", params![series_id])?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes a chapter by its ID (along with matching legacy `books` row).
    /// If this was the last chapter in the series, deletes the empty series as well.
    /// Returns Some(series_id) if the series was also deleted, or None if the series still has remaining chapters.
    pub fn delete_chapter(&self, chapter_id: i64) -> anyhow::Result<Option<i64>> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let tx = conn.transaction()?;

        // Find the series_id and file_path for this chapter
        let ch_info: rusqlite::Result<(i64, String)> = tx.query_row(
            "SELECT series_id, file_path FROM chapters WHERE id = ?1",
            params![chapter_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        );

        let (s_id, file_path) = match ch_info {
            Ok(info) => info,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e.into()),
        };

        tx.execute("DELETE FROM books WHERE path = ?1", params![file_path])?;
        tx.execute("DELETE FROM chapters WHERE id = ?1", params![chapter_id])?;

        // Check if any chapters remain in this series
        let remaining_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM chapters WHERE series_id = ?1",
            params![s_id],
            |row| row.get(0),
        )?;

        let deleted_series = if remaining_count == 0 {
            tx.execute("DELETE FROM series WHERE id = ?1", params![s_id])?;
            Some(s_id)
        } else {
            None
        };

        tx.commit()?;
        Ok(deleted_series)
    }

    /// Marks any `chapters` and `books` rows whose files no longer exist on disk as `is_missing = 1`
    /// without destroying reading history, bookmarks, or chapter progress, and restores `is_missing = 0`
    /// if missing files reappear on disk.
    pub fn prune_missing_files(&self) -> anyhow::Result<usize> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let tx = conn.transaction()?;
        let mut marked_missing = 0usize;

        let chapters_rows: Vec<(i64, String, i64)> = {
            let mut stmt = tx.prepare("SELECT id, file_path, is_missing FROM chapters")?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            rows.filter_map(Result::ok).collect()
        };

        for (ch_id, fp, is_missing) in chapters_rows {
            if !Path::new(&fp).exists() {
                if is_missing == 0 {
                    tx.execute("UPDATE chapters SET is_missing = 1 WHERE id = ?1", params![ch_id])?;
                    marked_missing += 1;
                }
            } else if is_missing != 0 {
                tx.execute("UPDATE chapters SET is_missing = 0 WHERE id = ?1", params![ch_id])?;
            }
        }

        let book_rows: Vec<(i64, String, i64)> = {
            let mut stmt = tx.prepare("SELECT id, path, is_missing FROM books")?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            rows.filter_map(Result::ok).collect()
        };

        for (b_id, path_str, is_missing) in book_rows {
            if !Path::new(&path_str).exists() {
                if is_missing == 0 {
                    tx.execute("UPDATE books SET is_missing = 1 WHERE id = ?1", params![b_id])?;
                    marked_missing += 1;
                }
            } else if is_missing != 0 {
                tx.execute("UPDATE books SET is_missing = 0 WHERE id = ?1", params![b_id])?;
            }
        }

        tx.commit()?;
        Ok(marked_missing)
    }

    /// Sets or clears library membership (`in_library`) for a series identified by `source_id`
    /// or normalized `title`, atomically persisting `provider_id`.
    /// Returns the resulting `in_library` boolean.
    pub fn set_series_in_library(
        &self,
        source_id: &str,
        provider_id: &str,
        title: &str,
        cover_path: Option<&Path>,
        in_library: bool,
    ) -> anyhow::Result<bool> {
        let trimmed_source = source_id.trim();
        let trimmed_provider = provider_id.trim();
        let effective_provider = if trimmed_provider.is_empty() {
            "mangadex"
        } else {
            trimmed_provider
        };
        let normalized = normalize_series_title(title);
        let effective_title = if normalized.is_empty() {
            title.trim().to_string()
        } else {
            normalized
        };

        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;
        let now = now_secs();

        if in_library {
            let src_opt = if trimmed_source.is_empty() {
                None
            } else {
                Some(trimmed_source)
            };

            let existing_by_source: Option<(i64, Option<String>)> = match src_opt {
                Some(sid) => conn
                    .query_row(
                        "SELECT id, cover_path FROM series WHERE source_id = ?1",
                        params![sid],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .ok(),
                None => None,
            };

            let existing: rusqlite::Result<(i64, Option<String>)> = match existing_by_source {
                Some(found) => Ok(found),
                None => conn.query_row(
                    "SELECT id, cover_path FROM series WHERE LOWER(title) = LOWER(?1)",
                    params![effective_title],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                ),
            };

            match existing {
                Ok((id, current_cover)) => {
                    let updated_cover: Option<&str> = cover_path.and_then(|path| {
                        let should_replace = match current_cover {
                            None => true,
                            Some(ref cur) => {
                                let cur_path = Path::new(cur);
                                !cur_path.exists() || is_numeric_cover_filename(cur_path)
                            }
                        };
                        if should_replace {
                            path.to_str()
                        } else {
                            None
                        }
                    });
                    conn.execute(
                        "UPDATE series
                         SET source_id = COALESCE(source_id, ?1),
                             provider_id = ?2,
                             cover_path = COALESCE(?3, cover_path),
                             in_library = 1,
                             updated_at = ?4
                         WHERE id = ?5",
                        params![src_opt, effective_provider, updated_cover, now, id],
                    )?;
                }
                Err(rusqlite::Error::QueryReturnedNoRows) => {
                    let cover_str = cover_path.and_then(|p| p.to_str());
                    conn.execute(
                        "INSERT INTO series (title, source_id, provider_id, cover_path, is_favorite, in_library, updated_at)
                         VALUES (?1, ?2, ?3, ?4, 0, 1, ?5)",
                        params![effective_title, src_opt, effective_provider, cover_str, now],
                    )?;
                }
                Err(e) => return Err(anyhow::anyhow!("Query series error: {e}")),
            }
            return Ok(true);
        }

        if !trimmed_source.is_empty() {
            if !trimmed_provider.is_empty() {
                conn.execute(
                    "UPDATE series SET in_library = 0, provider_id = ?1, updated_at = ?2
                     WHERE source_id = ?3 OR LOWER(title) = LOWER(?4)",
                    params![effective_provider, now, trimmed_source, effective_title],
                )?;
            } else {
                conn.execute(
                    "UPDATE series SET in_library = 0, updated_at = ?1
                     WHERE source_id = ?2 OR LOWER(title) = LOWER(?3)",
                    params![now, trimmed_source, effective_title],
                )?;
            }
        } else if !trimmed_provider.is_empty() {
            conn.execute(
                "UPDATE series SET in_library = 0, provider_id = ?1, updated_at = ?2
                 WHERE LOWER(title) = LOWER(?3)",
                params![effective_provider, now, effective_title],
            )?;
        } else {
            conn.execute(
                "UPDATE series SET in_library = 0, updated_at = ?1
                 WHERE LOWER(title) = LOWER(?2)",
                params![now, effective_title],
            )?;
        }
        Ok(false)
    }

    /// Updates `in_library` by series ID.
    pub fn set_series_in_library_by_id(&self, series_id: i64, in_library: bool) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;
        let val = if in_library { 1 } else { 0 };
        conn.execute(
            "UPDATE series SET in_library = ?1 WHERE id = ?2",
            params![val, series_id],
        )?;
        Ok(())
    }

    /// Checks whether a series is currently marked `in_library` (or favorited).
    pub fn is_series_in_library(&self, source_id: &str, title: &str) -> anyhow::Result<bool> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let trimmed_source = source_id.trim();
        let normalized = normalize_series_title(title);
        let effective_title = if normalized.is_empty() {
            title.trim().to_string()
        } else {
            normalized
        };

        let found: Option<i64> = if !trimmed_source.is_empty() {
            conn.query_row(
                "SELECT CASE WHEN in_library = 1 THEN 1 ELSE 0 END
                 FROM series
                 WHERE source_id = ?1 OR LOWER(title) = LOWER(?2)
                 LIMIT 1",
                params![trimmed_source, effective_title],
                |row| row.get(0),
            )
            .ok()
        } else {
            conn.query_row(
                "SELECT CASE WHEN in_library = 1 THEN 1 ELSE 0 END
                 FROM series
                 WHERE LOWER(title) = LOWER(?1)
                 LIMIT 1",
                params![effective_title],
                |row| row.get(0),
            )
            .ok()
        };

        Ok(found == Some(1))
    }

    /// Lists all series marked `is_favorite = 1` or `in_library = 1`, along with their
    /// non-missing chapters.
    pub fn list_favorite_series(&self) -> anyhow::Result<Vec<SeriesWithChapters>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, title, source_id, cover_path, is_favorite, updated_at
             FROM series
             WHERE is_favorite = 1 OR in_library = 1
             ORDER BY updated_at DESC, id DESC",
        )?;

        let series_rows = stmt.query_map([], |row| {
            let id: i64 = row.get(0)?;
            let title: String = row.get(1)?;
            let source_id: Option<String> = row.get(2)?;
            let cover_path_str: Option<String> = row.get(3)?;
            let is_favorite: i64 = row.get(4)?;
            let updated_at: i64 = row.get(5)?;

            Ok(Series {
                id: Some(id),
                title,
                source_id,
                cover_path: cover_path_str.map(PathBuf::from),
                is_favorite: is_favorite == 1,
                updated_at,
            })
        })?;

        let mut all_series = Vec::new();
        for item in series_rows {
            all_series.push(item?);
        }

        let mut result = Vec::with_capacity(all_series.len());
        for s in all_series {
            let s_id = s.id.unwrap_or(0);
            let mut ch_stmt = conn.prepare(
                "SELECT id, series_id, title, chapter_number, file_path, page_count, current_page, is_read
                 FROM chapters
                 WHERE series_id = ?1 AND is_missing = 0
                 ORDER BY chapter_number ASC, id ASC",
            )?;

            let ch_rows = ch_stmt.query_map(params![s_id], |row| {
                let id: i64 = row.get(0)?;
                let series_id: i64 = row.get(1)?;
                let title: String = row.get(2)?;
                let chapter_number: f64 = row.get(3)?;
                let file_path_str: String = row.get(4)?;
                let page_count: i64 = row.get(5)?;
                let current_page: i64 = row.get(6)?;
                let is_read: i64 = row.get(7)?;

                Ok(DbChapter {
                    id: Some(id),
                    series_id,
                    title,
                    chapter_number,
                    file_path: PathBuf::from(file_path_str),
                    page_count: page_count.max(0) as usize,
                    current_page: current_page.max(0) as usize,
                    is_read: is_read == 1,
                })
            })?;

            let mut chapters = Vec::new();
            for ch in ch_rows {
                chapters.push(ch?);
            }

            result.push(SeriesWithChapters {
                series: s,
                chapters,
            });
        }

        Ok(result)
    }

    /// Returns the number of series marked `is_favorite = 1` or `in_library = 1`.
    pub fn count_favorite_series(&self) -> anyhow::Result<usize> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM series WHERE is_favorite = 1 OR in_library = 1",
            [],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    /// Returns recent reading history items (merged local series + online MangaDex history),
    /// ordered by most recently read, capped at `limit` (typically 12-15) for the Continue Reading shelf.
    pub fn list_continue_reading(
        &self,
        limit: usize,
    ) -> anyhow::Result<Vec<crate::types::ContinueReadingItem>> {
        let cap = limit.max(1);
        let mut by_source: std::collections::HashMap<String, crate::types::ContinueReadingItem> =
            std::collections::HashMap::new();
        let mut standalone_local: Vec<crate::types::ContinueReadingItem> = Vec::new();

        // 1. Online reading history (most recent per manga_id)
        let online_entries = self.list_online_history(cap.saturating_mul(4))?;
        for entry in online_entries {
            if by_source.contains_key(&entry.manga_id) {
                continue;
            }
            let cover_candidate =
                crate::sources::cover_cache_path(self.covers_dir(), &entry.source_id, &entry.manga_id);
            let cover_path = if cover_candidate.is_file() {
                Some(cover_candidate)
            } else {
                None
            };
            let progress_ratio = if entry.total_pages > 0 {
                ((entry.page_index + 1) as f32 / entry.total_pages as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let last_chapter_label = if entry.chapter_number.trim().is_empty() {
                if entry.chapter_title.trim().is_empty() {
                    "Ch. ?".to_string()
                } else {
                    entry.chapter_title.clone()
                }
            } else {
                format!("Ch. {}", entry.chapter_number.trim())
            };

            by_source.insert(
                entry.manga_id.clone(),
                crate::types::ContinueReadingItem {
                    title: entry.manga_title,
                    cover_path,
                    cover_url: if entry.cover_url.trim().is_empty() {
                        None
                    } else {
                        Some(entry.cover_url)
                    },
                    last_chapter_label,
                    progress_ratio,
                    updated_at: entry.updated_at,
                    local_series_id: None,
                    remote_manga_id: Some(entry.manga_id),
                    source_id: if entry.source_id.trim().is_empty() {
                        "mangadex".to_string()
                    } else {
                        entry.source_id
                    },
                },
            );
        }

        // 2. Local series with reading progress
        let all_series = self.list_series(None)?;
        for swc in all_series {
            let active_ch = swc
                .chapters
                .iter()
                .rev()
                .find(|c| c.current_page > 0 || c.is_read);
            let Some(ch) = active_ch else {
                continue;
            };
            let progress_ratio = if ch.is_read {
                1.0
            } else if ch.page_count > 0 {
                ((ch.current_page + 1) as f32 / ch.page_count as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let last_chapter_label = if ch.chapter_number > 0.0 {
                if (ch.chapter_number.fract()).abs() < f64::EPSILON {
                    format!("Ch. {}", ch.chapter_number as i64)
                } else {
                    format!("Ch. {}", ch.chapter_number)
                }
            } else if !ch.title.trim().is_empty() {
                ch.title.clone()
            } else {
                "Ch. 1".to_string()
            };

            let provider_id = swc
                .series
                .id
                .and_then(|sid| self.get_series_provider_id(sid).ok())
                .unwrap_or_else(|| "mangadex".to_string());

            let local_item = crate::types::ContinueReadingItem {
                title: swc.series.title.clone(),
                cover_path: swc.series.cover_path.clone(),
                cover_url: None,
                last_chapter_label,
                progress_ratio,
                updated_at: swc.series.updated_at,
                local_series_id: swc.series.id,
                remote_manga_id: swc.series.source_id.clone(),
                source_id: provider_id,
            };

            if let Some(ref sid) = swc.series.source_id {
                match by_source.get(sid) {
                    Some(existing) if existing.updated_at >= local_item.updated_at => {}
                    _ => {
                        by_source.insert(sid.clone(), local_item);
                    }
                }
            } else {
                standalone_local.push(local_item);
            }
        }

        let mut merged: Vec<crate::types::ContinueReadingItem> =
            by_source.into_values().chain(standalone_local).collect();
        merged.sort_by_key(|item| std::cmp::Reverse(item.updated_at));
        merged.truncate(cap);
        Ok(merged)
    }

    /// Inserts or updates online reading progress for a chapter.
    pub fn upsert_online_history(&self, entry: &OnlineHistoryEntry) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let updated_at = if entry.updated_at == 0 {
            now_secs()
        } else {
            entry.updated_at
        };

        let source_id = if entry.source_id.trim().is_empty() {
            "mangadex"
        } else {
            entry.source_id.trim()
        };

        conn.execute(
            "INSERT INTO online_reading_history (
                 source_id, manga_id, manga_title, cover_url, chapter_id,
                 chapter_number, chapter_title, page_index, total_pages, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(chapter_id) DO UPDATE SET
                 source_id = excluded.source_id,
                 manga_id = excluded.manga_id,
                 manga_title = excluded.manga_title,
                 cover_url = excluded.cover_url,
                 chapter_number = excluded.chapter_number,
                 chapter_title = excluded.chapter_title,
                 page_index = excluded.page_index,
                 total_pages = excluded.total_pages,
                 updated_at = excluded.updated_at",
            params![
                source_id,
                entry.manga_id,
                entry.manga_title,
                entry.cover_url,
                entry.chapter_id,
                entry.chapter_number,
                entry.chapter_title,
                entry.page_index as i64,
                entry.total_pages as i64,
                updated_at,
            ],
        )?;

        Ok(())
    }

    /// Lists recent online reading history entries, most recent first.
    pub fn list_online_history(&self, limit: usize) -> anyhow::Result<Vec<OnlineHistoryEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, source_id, manga_id, manga_title, cover_url, chapter_id,
                    chapter_number, chapter_title, page_index, total_pages, updated_at
             FROM online_reading_history
             ORDER BY updated_at DESC, id DESC
             LIMIT ?1",
        )?;

        let rows = stmt.query_map(params![limit as i64], |row| {
            let page_index: i64 = row.get(8)?;
            let total_pages: i64 = row.get(9)?;
            Ok(OnlineHistoryEntry {
                id: row.get(0)?,
                source_id: row.get(1)?,
                manga_id: row.get(2)?,
                manga_title: row.get(3)?,
                cover_url: row.get(4)?,
                chapter_id: row.get(5)?,
                chapter_number: row.get(6)?,
                chapter_title: row.get(7)?,
                page_index: page_index.max(0) as usize,
                total_pages: total_pages.max(0) as usize,
                updated_at: row.get(10)?,
            })
        })?;

        let mut entries = Vec::new();
        for item in rows {
            entries.push(item?);
        }
        Ok(entries)
    }

    /// Fetches saved reading progress for a specific online chapter ID.
    pub fn get_online_chapter_progress(
        &self,
        chapter_id: &str,
    ) -> anyhow::Result<Option<OnlineHistoryEntry>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, source_id, manga_id, manga_title, cover_url, chapter_id,
                    chapter_number, chapter_title, page_index, total_pages, updated_at
             FROM online_reading_history
             WHERE chapter_id = ?1",
        )?;

        let mut rows = stmt.query(params![chapter_id])?;
        if let Some(row) = rows.next()? {
            let page_index: i64 = row.get(8)?;
            let total_pages: i64 = row.get(9)?;
            Ok(Some(OnlineHistoryEntry {
                id: row.get(0)?,
                source_id: row.get(1)?,
                manga_id: row.get(2)?,
                manga_title: row.get(3)?,
                cover_url: row.get(4)?,
                chapter_id: row.get(5)?,
                chapter_number: row.get(6)?,
                chapter_title: row.get(7)?,
                page_index: page_index.max(0) as usize,
                total_pages: total_pages.max(0) as usize,
                updated_at: row.get(10)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// Returns the set of online chapter IDs marked completed (`page_index + 1 >= total_pages`) for `manga_id`.
    pub fn get_read_online_chapter_ids(
        &self,
        manga_id: &str,
    ) -> anyhow::Result<std::collections::HashSet<String>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT chapter_id
             FROM online_reading_history
             WHERE manga_id = ?1 AND total_pages > 0 AND (page_index + 1) >= total_pages",
        )?;

        let rows = stmt.query_map(params![manga_id], |row| row.get::<_, String>(0))?;
        let mut ids = std::collections::HashSet::new();
        for ch_id in rows {
            ids.insert(ch_id?);
        }
        Ok(ids)
    }

    /// Returns the most recently read online chapter record for `(source_id, manga_id)`.
    pub fn get_last_read_online_chapter(
        &self,
        source_id: &str,
        manga_id: &str,
    ) -> anyhow::Result<Option<LastReadRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let norm_source = if source_id.trim().is_empty() {
            "mangadex"
        } else {
            source_id.trim()
        };

        let mut stmt = conn.prepare(
            "SELECT chapter_id, chapter_number, page_index, total_pages
             FROM online_reading_history
             WHERE manga_id = ?1
               AND (source_id = ?2 OR (?2 = 'mangadex' AND (source_id IS NULL OR source_id = '')))
             ORDER BY updated_at DESC, id DESC
             LIMIT 1",
        )?;

        let mut rows = stmt.query(params![manga_id, norm_source])?;
        if let Some(row) = rows.next()? {
            let chapter_id: String = row.get(0)?;
            let chapter_number: String = row.get(1)?;
            let current_page = row.get::<_, i64>(2)?.max(0) as usize;
            let total_pages = row.get::<_, i64>(3)?.max(0) as usize;
            let is_completed = total_pages > 0 && (current_page + 1) >= total_pages;
            Ok(Some(LastReadRecord {
                chapter_id,
                chapter_number,
                current_page,
                total_pages,
                is_completed,
            }))
        } else {
            Ok(None)
        }
    }

    /// Returns the most recently read local chapter record for `series_id`.
    pub fn get_last_read_local_chapter(
        &self,
        series_id: i64,
    ) -> anyhow::Result<Option<LastReadRecord>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, chapter_number, current_page, page_count, is_read
             FROM chapters
             WHERE series_id = ?1
               AND is_missing = 0
               AND (updated_at > 0 OR current_page > 0 OR is_read = 1)
             ORDER BY updated_at DESC, chapter_number DESC, id DESC
             LIMIT 1",
        )?;

        let mut rows = stmt.query(params![series_id])?;
        if let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let ch_num: f64 = row.get(1)?;
            let current_page = row.get::<_, i64>(2)?.max(0) as usize;
            let total_pages = row.get::<_, i64>(3)?.max(0) as usize;
            let is_read: i64 = row.get(4)?;
            let chapter_number = if ch_num > 0.0 {
                format_chapter_number_label(&ch_num.to_string())
            } else {
                String::new()
            };
            let is_completed = (total_pages > 0 && (current_page + 1) >= total_pages)
                || (is_read == 1 && current_page == 0);

            Ok(Some(LastReadRecord {
                chapter_id: id.to_string(),
                chapter_number,
                current_page,
                total_pages,
                is_completed,
            }))
        } else {
            Ok(None)
        }
    }

    /// Persists or updates a download task in the `download_queue` table.
    pub fn upsert_download_task(&self, task: &DownloadTask) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let now = now_secs();
        let (status_kind, status_error): (&str, Option<&str>) = match &task.status {
            DownloadStatus::Pending => ("Pending", None),
            DownloadStatus::Downloading { .. } => ("Downloading", None),
            DownloadStatus::Completed => ("Completed", None),
            DownloadStatus::Failed(err) => ("Failed", Some(err.as_str())),
            DownloadStatus::Paused => ("Paused", None),
        };
        let source_id = if task.source_id.trim().is_empty() {
            "mangadex"
        } else {
            task.source_id.trim()
        };

        conn.execute(
            "INSERT INTO download_queue (
                 id, manga_id, manga_title, chapter_id, chapter_number,
                 total_pages, downloaded_pages, status_kind, status_error,
                 source_id, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT(id) DO UPDATE SET
                 manga_id = excluded.manga_id,
                 manga_title = excluded.manga_title,
                 chapter_id = excluded.chapter_id,
                 chapter_number = excluded.chapter_number,
                 total_pages = excluded.total_pages,
                 downloaded_pages = excluded.downloaded_pages,
                 status_kind = excluded.status_kind,
                 status_error = excluded.status_error,
                 source_id = excluded.source_id,
                 updated_at = excluded.updated_at",
            params![
                task.id,
                task.manga_id,
                task.manga_title,
                task.chapter_id,
                task.chapter_number,
                task.total_pages as i64,
                task.downloaded_pages as i64,
                status_kind,
                status_error,
                source_id,
                now,
                now,
            ],
        )?;

        Ok(())
    }

    /// Removes a download task from the `download_queue` table.
    pub fn remove_download_task(&self, task_id: &str) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        conn.execute("DELETE FROM download_queue WHERE id = ?1", params![task_id])?;
        Ok(())
    }

    /// Loads persisted download tasks in queue order. Any task that was interrupted while
    /// `Downloading` is restored as `Paused`.
    pub fn load_download_tasks(&self) -> anyhow::Result<Vec<DownloadTask>> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE download_queue SET status_kind = 'Paused' WHERE status_kind = 'Downloading'",
            [],
        )?;

        let tasks: Vec<DownloadTask> = {
            let mut stmt = tx.prepare(
                "SELECT id, manga_id, manga_title, chapter_id, chapter_number,
                        total_pages, downloaded_pages, status_kind, status_error, source_id
                 FROM download_queue
                 ORDER BY created_at ASC, rowid ASC",
            )?;

            let rows = stmt.query_map([], |row| {
                let total_pages: i64 = row.get(5)?;
                let downloaded_pages: i64 = row.get(6)?;
                let status_kind: String = row.get(7)?;
                let status_error: Option<String> = row.get(8)?;
                let source_id: String = row
                    .get::<_, Option<String>>(9)?
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "mangadex".to_string());

                let status = match status_kind.as_str() {
                    "Pending" => DownloadStatus::Pending,
                    "Completed" => DownloadStatus::Completed,
                    "Failed" => DownloadStatus::Failed(
                        status_error.unwrap_or_else(|| "Download failed".to_string()),
                    ),
                    _ => DownloadStatus::Paused,
                };

                Ok(DownloadTask {
                    id: row.get(0)?,
                    manga_id: row.get(1)?,
                    manga_title: row.get(2)?,
                    chapter_id: row.get(3)?,
                    chapter_number: row.get(4)?,
                    total_pages: total_pages.max(0) as usize,
                    downloaded_pages: downloaded_pages.max(0) as usize,
                    status,
                    source_id,
                })
            })?;

            let mut list = Vec::new();
            for item in rows {
                list.push(item?);
            }
            list
        };

        tx.commit()?;
        Ok(tasks)
    }

    /// One-time startup migration:
    /// 1. Clears stale sequential integer-ID cover files (`1.jpg`, `2.png`, ...) and invalid DB cover paths.
    /// 2. Merges existing ungrouped series rows sharing the same normalized series title into a single series entry.
    pub fn migrate_series_grouping_and_covers(&self) -> anyhow::Result<()> {
        // Check if migration already ran
        if self.get_setting("migration_v2_series_grouping")?.as_deref() == Some("1") {
            return Ok(());
        }

        // 1. Remove stale sequential numeric cover cache files (e.g. 1.jpg, 2.png)
        if self.covers_dir.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&self.covers_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() && is_numeric_cover_filename(&path) {
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }

        let mut conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let tx = conn.transaction()?;

        // 2. Clear stale/numeric cover_path values in series and books
        let book_covers: Vec<(i64, String)> = {
            let mut stmt = tx.prepare("SELECT id, cover_path FROM books WHERE cover_path IS NOT NULL")?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.filter_map(Result::ok).collect()
        };
        for (b_id, c_str) in book_covers {
            let cp = Path::new(&c_str);
            if is_numeric_cover_filename(cp) || !cp.exists() {
                tx.execute("UPDATE books SET cover_path = NULL WHERE id = ?1", params![b_id])?;
            }
        }

        // 3. Load all series rows and group by normalized title (case-insensitive)
        #[derive(Clone)]
        struct RawSeriesRow {
            id: i64,
            title: String,
            source_id: Option<String>,
            cover_path: Option<String>,
            is_favorite: i64,
            updated_at: i64,
        }

        let all_series: Vec<RawSeriesRow> = {
            let mut stmt = tx.prepare(
                "SELECT id, title, source_id, cover_path, is_favorite, updated_at FROM series ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(RawSeriesRow {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    source_id: row.get(2)?,
                    cover_path: row.get(3)?,
                    is_favorite: row.get(4)?,
                    updated_at: row.get(5)?,
                })
            })?;
            rows.filter_map(Result::ok).collect()
        };

        let mut groups: std::collections::HashMap<String, Vec<RawSeriesRow>> = std::collections::HashMap::new();
        for row in all_series {
            let norm = normalize_series_title(&row.title);
            let canonical_title = if norm.is_empty() {
                row.title.trim().to_string()
            } else {
                norm
            };
            groups.entry(canonical_title.to_lowercase()).or_default().push(row);
        }

        for (_key, mut group) in groups {
            if group.is_empty() {
                continue;
            }
            let first_norm = normalize_series_title(&group[0].title);
            let canonical_title = if first_norm.is_empty() {
                group[0].title.trim().to_string()
            } else {
                first_norm
            };

            // Pick primary series (prefer exact normalized title or one with source_id, otherwise lowest id)
            let primary_idx = group
                .iter()
                .position(|r| r.title == canonical_title)
                .or_else(|| group.iter().position(|r| r.source_id.as_deref().is_some_and(|s| !s.is_empty())))
                .unwrap_or(0);
            let primary = group.remove(primary_idx);

            let mut merged_source = primary.source_id.clone().filter(|s| !s.is_empty());
            let mut merged_fav = primary.is_favorite;
            let mut merged_updated = primary.updated_at;
            let mut merged_cover = primary
                .cover_path
                .clone()
                .filter(|c| !is_numeric_cover_filename(Path::new(c)) && Path::new(c).exists());

            for dup in &group {
                if merged_source.is_none() {
                    merged_source = dup.source_id.clone().filter(|s| !s.is_empty());
                }
                if dup.is_favorite > merged_fav {
                    merged_fav = dup.is_favorite;
                }
                if dup.updated_at > merged_updated {
                    merged_updated = dup.updated_at;
                }
                if merged_cover.is_none() {
                    merged_cover = dup
                        .cover_path
                        .clone()
                        .filter(|c| !is_numeric_cover_filename(Path::new(c)) && Path::new(c).exists());
                }

                // Reassign chapters from duplicate series to primary series
                tx.execute(
                    "UPDATE chapters SET series_id = ?1 WHERE series_id = ?2",
                    params![primary.id, dup.id],
                )?;
                tx.execute("DELETE FROM series WHERE id = ?1", params![dup.id])?;
            }

            // If cover is still None, check if any chapter's parent folder has cover.jpg/png
            if merged_cover.is_none() {
                let first_fp: Option<String> = tx
                    .query_row(
                        "SELECT file_path FROM chapters WHERE series_id = ?1 ORDER BY chapter_number ASC, id ASC LIMIT 1",
                        params![primary.id],
                        |row| row.get(0),
                    )
                    .ok();
                if let Some(fp) = first_fp {
                    if let Some(parent) = Path::new(&fp).parent() {
                        let jpg = parent.join("cover.jpg");
                        let png = parent.join("cover.png");
                        if jpg.is_file() {
                            merged_cover = jpg.to_str().map(str::to_string);
                        } else if png.is_file() {
                            merged_cover = png.to_str().map(str::to_string);
                        }
                    }
                }
            }

            tx.execute(
                "UPDATE series SET title = ?1, source_id = ?2, cover_path = ?3, is_favorite = ?4, updated_at = ?5 WHERE id = ?6",
                params![
                    canonical_title,
                    merged_source,
                    merged_cover,
                    merged_fav,
                    merged_updated,
                    primary.id
                ],
            )?;
        }

        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES ('migration_v2_series_grouping', '1')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )?;

        tx.commit()?;
        Ok(())
    }

    /// Lists all configured custom sources ordered by creation time and name.
    pub fn list_custom_sources(&self) -> anyhow::Result<Vec<CustomSourceConfig>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, name, kind, base_url, auth_json, manifest_json, enabled
             FROM custom_sources
             ORDER BY created_at ASC, name ASC",
        )?;

        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let name: String = row.get(1)?;
            let kind_str: String = row.get(2)?;
            let base_url: String = row.get(3)?;
            let auth_json: String = row.get(4)?;
            let manifest_json: Option<String> = row.get(5)?;
            let enabled: i64 = row.get(6)?;

            let auth: SourceAuth =
                serde_json::from_str(&auth_json).unwrap_or(SourceAuth::None);

            Ok(CustomSourceConfig {
                id,
                name,
                kind: SourceKind::from_str_lossy(&kind_str),
                base_url,
                auth,
                manifest_json,
                enabled: enabled != 0,
            })
        })?;

        let mut list = Vec::new();
        for row in rows {
            list.push(row?);
        }
        Ok(list)
    }

    /// Inserts or updates a custom source configuration.
    pub fn upsert_custom_source(&self, config: &CustomSourceConfig) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;
        let now = now_secs();
        let auth_json = serde_json::to_string(&config.auth)?;

        conn.execute(
            "INSERT INTO custom_sources (
                 id, name, kind, base_url, auth_json, manifest_json, enabled, created_at, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 name = excluded.name,
                 kind = excluded.kind,
                 base_url = excluded.base_url,
                 auth_json = excluded.auth_json,
                 manifest_json = excluded.manifest_json,
                 enabled = excluded.enabled,
                 updated_at = excluded.updated_at",
            params![
                config.id,
                config.name,
                config.kind.as_str(),
                config.base_url,
                auth_json,
                config.manifest_json,
                if config.enabled { 1 } else { 0 },
                now,
                now,
            ],
        )?;

        Ok(())
    }

    /// Updates whether a custom source is enabled.
    pub fn set_custom_source_enabled(&self, id: &str, enabled: bool) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;
        let now = now_secs();
        conn.execute(
            "UPDATE custom_sources SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
            params![if enabled { 1 } else { 0 }, now, id],
        )?;
        Ok(())
    }

    /// Permanently removes a custom source configuration by ID.
    pub fn delete_custom_source(&self, id: &str) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;
        conn.execute("DELETE FROM custom_sources WHERE id = ?1", params![id])?;
        Ok(())
    }
}

/// Executes DDL schema creation and enables foreign key constraints.
fn init_schema(conn: &Connection) -> anyhow::Result<()> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS books (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             path TEXT NOT NULL UNIQUE,
             title TEXT NOT NULL,
             format TEXT NOT NULL,
             total_pages INTEGER NOT NULL DEFAULT 0,
             last_page INTEGER NOT NULL DEFAULT 0,
             progress_percent REAL NOT NULL DEFAULT 0.0,
             cover_path TEXT,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             is_favorite INTEGER NOT NULL DEFAULT 0,
             unread_count INTEGER NOT NULL DEFAULT 0,
             is_missing INTEGER NOT NULL DEFAULT 0
         );
         CREATE TABLE IF NOT EXISTS reading_history (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             book_id INTEGER NOT NULL,
             page_index INTEGER NOT NULL,
             timestamp INTEGER NOT NULL,
             FOREIGN KEY(book_id) REFERENCES books(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS bookmarks (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             book_id INTEGER NOT NULL,
             page_index INTEGER NOT NULL,
             note TEXT,
             created_at INTEGER NOT NULL,
             FOREIGN KEY(book_id) REFERENCES books(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS series (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             title TEXT NOT NULL UNIQUE,
             source_id TEXT,
             cover_path TEXT,
             is_favorite INTEGER NOT NULL DEFAULT 0,
             in_library INTEGER NOT NULL DEFAULT 0,
             updated_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS chapters (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             series_id INTEGER NOT NULL,
             title TEXT NOT NULL,
             chapter_number REAL NOT NULL,
             file_path TEXT NOT NULL UNIQUE,
             page_count INTEGER NOT NULL DEFAULT 0,
             current_page INTEGER NOT NULL DEFAULT 0,
             is_read INTEGER NOT NULL DEFAULT 0,
             is_missing INTEGER NOT NULL DEFAULT 0,
             FOREIGN KEY(series_id) REFERENCES series(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS app_settings (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS online_reading_history (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             manga_id TEXT NOT NULL,
             manga_title TEXT NOT NULL,
             cover_url TEXT NOT NULL DEFAULT '',
             chapter_id TEXT NOT NULL UNIQUE,
             chapter_number TEXT NOT NULL DEFAULT '',
             chapter_title TEXT NOT NULL DEFAULT '',
             page_index INTEGER NOT NULL DEFAULT 0,
             total_pages INTEGER NOT NULL DEFAULT 0,
             updated_at INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS download_queue (
             id TEXT PRIMARY KEY,
             manga_id TEXT NOT NULL,
             manga_title TEXT NOT NULL,
             chapter_id TEXT NOT NULL UNIQUE,
             chapter_number TEXT NOT NULL,
             total_pages INTEGER NOT NULL DEFAULT 0,
             downloaded_pages INTEGER NOT NULL DEFAULT 0,
             status_kind TEXT NOT NULL,
             status_error TEXT,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_books_path ON books(path);
         CREATE INDEX IF NOT EXISTS idx_reading_history_book ON reading_history(book_id);
         CREATE INDEX IF NOT EXISTS idx_bookmarks_book ON bookmarks(book_id);
         CREATE INDEX IF NOT EXISTS idx_series_title ON series(title);
         CREATE INDEX IF NOT EXISTS idx_chapters_series ON chapters(series_id);
         CREATE INDEX IF NOT EXISTS idx_chapters_file_path ON chapters(file_path);
         CREATE INDEX IF NOT EXISTS idx_online_history_updated ON online_reading_history(updated_at DESC);",
    )?;

    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS custom_sources (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            kind TEXT NOT NULL,
            base_url TEXT NOT NULL,
            auth_json TEXT NOT NULL DEFAULT '\"None\"',
            manifest_json TEXT,
            enabled INTEGER NOT NULL DEFAULT 1,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );"
    )?;

    // Safe migration for existing schemas
    ensure_column(conn, "books", "is_favorite", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "books", "unread_count", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "books", "is_missing", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "series", "in_library", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "chapters", "is_missing", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "chapters", "updated_at", "INTEGER NOT NULL DEFAULT 0")?;
    ensure_column(conn, "series", "provider_id", "TEXT NOT NULL DEFAULT 'mangadex'")?;
    ensure_column(conn, "online_reading_history", "source_id", "TEXT NOT NULL DEFAULT 'mangadex'")?;
    ensure_column(conn, "download_queue", "source_id", "TEXT NOT NULL DEFAULT 'mangadex'")?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_online_history_source_manga ON online_reading_history(source_id, manga_id, updated_at DESC)",
        [],
    )?;

    Ok(())
}

/// Checks `PRAGMA table_info(<table>)` and executes `ALTER TABLE <table> ADD COLUMN` only if
/// the column does not already exist, propagating any real SQLite errors.
fn ensure_column(
    conn: &Connection,
    table: &str,
    column: &str,
    column_def: &str,
) -> anyhow::Result<()> {
    let exists = {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        let mut found = false;
        for col in rows {
            if col?.eq_ignore_ascii_case(column) {
                found = true;
                break;
            }
        }
        found
    };

    if !exists {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {column_def}"),
            [],
        )?;
    }

    Ok(())
}

/// Escapes SQL `LIKE` wildcard characters (`\`, `%`, `_`) using `\` and wraps in `%...%`.
fn escape_like_pattern(q: &str) -> String {
    let mut escaped = String::with_capacity(q.len() + 2);
    escaped.push('%');
    for ch in q.chars() {
        match ch {
            '\\' | '%' | '_' => {
                escaped.push('\\');
                escaped.push(ch);
            }
            _ => escaped.push(ch),
        }
    }
    escaped.push('%');
    escaped
}

/// Maps a database row from the `books` table to a `BookMetadata` struct.
fn row_to_book(row: &rusqlite::Row) -> rusqlite::Result<BookMetadata> {
    let id: i64 = row.get(0)?;
    let path_str: String = row.get(1)?;
    let title: String = row.get(2)?;
    let format_str: String = row.get(3)?;
    let total_pages: i64 = row.get(4)?;
    let last_page: i64 = row.get(5)?;
    let progress_percent: f64 = row.get(6)?;
    let cover_str: Option<String> = row.get(7)?;
    let created_at: i64 = row.get(8)?;
    let updated_at: i64 = row.get(9)?;
    let is_favorite: i64 = row.get(10).unwrap_or(0);
    let unread_count: i64 = row.get(11).unwrap_or(0);

    Ok(BookMetadata {
        id: Some(id),
        path: PathBuf::from(path_str),
        title,
        format: parse_format(&format_str),
        total_pages: total_pages.max(0) as usize,
        last_page: last_page.max(0) as usize,
        progress_percent: progress_percent as f32,
        cover_path: cover_str.map(PathBuf::from),
        created_at,
        updated_at,
        is_favorite: is_favorite != 0,
        unread_count: unread_count.max(0) as usize,
    })
}

/// Parses format string back into `BookFormat`.
fn parse_format(s: &str) -> BookFormat {
    match s.trim().to_ascii_uppercase().as_str() {
        "CBZ" => BookFormat::Cbz,
        "CBR" => BookFormat::Cbr,
        "EPUB" => BookFormat::Epub,
        "PDF" => BookFormat::Pdf,
        _ => BookFormat::Cbz,
    }
}

/// Resolves the primary Read / Resume action for a local series' chapter list.
pub fn resolve_local_resume_target(
    chapters: &[DbChapter],
    last_read: Option<&LastReadRecord>,
) -> ResumeTarget {
    let projected: Vec<ResolvableChapter> = chapters
        .iter()
        .map(|ch| ResolvableChapter {
            id: ch.id.unwrap_or(0).to_string(),
            chapter_number: if ch.chapter_number > 0.0 {
                format_chapter_number_label(&ch.chapter_number.to_string())
            } else {
                String::new()
            },
            readable: true,
        })
        .collect();
    resolve_resume_target(&projected, last_read)
}

/// 64-bit FNV-1a hash for deterministic cover naming.
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Returns a deterministic, collision-resistant filename for cover thumbnails.
pub fn deterministic_cover_filename(key: &str, ext: &str) -> String {
    let hash = fnv1a_64(key.as_bytes());
    format!("cover_{hash:016x}.{ext}")
}

/// Checks if a file's stem is purely ASCII digits (legacy sequential integer ID covers like `1.jpg`).
pub fn is_numeric_cover_filename(path: &Path) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|stem| !stem.is_empty() && stem.chars().all(|c| c.is_ascii_digit()))
}

/// Normalizes a series title by stripping trailing chapter/volume patterns
/// (e.g., ` - Ch. 120`, ` - Chapter 120`, ` Ch. 75`, ` Vol. 15`, ` - 1050`)
/// so chapters of the same work always map to a single canonical series group.
pub fn normalize_series_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.is_empty() {
        return s;
    }

    loop {
        let stripped = strip_one_trailing_marker(&s);
        if stripped.len() < s.len() && !stripped.trim().is_empty() {
            s = stripped;
        } else {
            break;
        }
    }

    s.trim().to_string()
}

fn strip_one_trailing_marker(input: &str) -> String {
    let trimmed = input.trim();
    // Byte-for-byte ASCII lowercasing preserves 1:1 byte indices with `trimmed` even with UTF-8 multi-byte chars.
    let lower_bytes: Vec<u8> = trimmed.bytes().map(|b| b.to_ascii_lowercase()).collect();

    const KEYWORDS: &[&[u8]] = &[
        b"chapters",
        b"chapter",
        b"volumes",
        b"volume",
        b"episodes",
        b"episode",
        b"ch.",
        b"ch",
        b"vol.",
        b"vol",
        b"ep.",
        b"ep",
    ];

    let mut best_cut: Option<usize> = None;

    for &kw in KEYWORDS {
        if lower_bytes.len() <= kw.len() {
            continue;
        }
        let mut idx = 1; // Must leave at least 1 byte before keyword
        while idx + kw.len() <= lower_bytes.len() {
            if &lower_bytes[idx..idx + kw.len()] == kw && trimmed.is_char_boundary(idx) {
                let prev_char = trimmed[..idx].chars().next_back().unwrap_or(' ');
                if !prev_char.is_alphanumeric() {
                    let after = &trimmed[idx + kw.len()..];
                    let valid_after_kw = if kw.ends_with(b".") {
                        true
                    } else {
                        after.chars().next().is_none_or(|c| !c.is_alphabetic())
                    };
                    if valid_after_kw {
                        let after_digits = after.trim_start_matches(|c: char| {
                            c.is_whitespace() || c == '.' || c == '#' || c == ':'
                        });
                        if after_digits.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                            let prefix = trimmed[..idx].trim_end_matches(|c: char| {
                                c.is_whitespace()
                                    || c == '-'
                                    || c == '–'
                                    || c == '—'
                                    || c == ':'
                                    || c == '_'
                                    || c == ','
                            });
                            if !prefix.is_empty() {
                                best_cut = Some(match best_cut {
                                    Some(existing) => existing.min(idx),
                                    None => idx,
                                });
                                break;
                            }
                        }
                    }
                }
            }
            idx += 1;
        }
    }

    if let Some(cut_idx) = best_cut {
        let prefix = trimmed[..cut_idx].trim_end_matches(|c: char| {
            c.is_whitespace() || c == '-' || c == '–' || c == '—' || c == ':' || c == '_' || c == ','
        });
        if !prefix.is_empty() {
            return prefix.to_string();
        }
    }

    // Handle trailing " - <number>" (e.g., "One Piece - 1050")
    if let Some(dash_pos) = trimmed.rfind(" - ") {
        let after_dash = trimmed[dash_pos + 3..].trim();
        let after_num = after_dash.trim_start_matches('#');
        if !after_num.is_empty()
            && after_num.chars().all(|c| c.is_ascii_digit() || c == '.')
            && after_num.chars().any(|c| c.is_ascii_digit())
        {
            let prefix = trimmed[..dash_pos].trim();
            if !prefix.is_empty() {
                return prefix.to_string();
            }
        }
    }

    trimmed.to_string()
}

/// Helper to get current Unix epoch timestamp in seconds.
fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_open_in_memory_and_schema() {
        let db = Database::open_in_memory().expect("in-memory db open failed");
        let books = db.list_books(None).expect("list_books failed");
        assert!(books.is_empty());
    }

    #[test]
    fn test_insert_and_get_book() {
        let db = Database::open_in_memory().expect("db open failed");
        let meta = BookMetadata::new(
            PathBuf::from("/library/manga/one_piece_vol1.cbz"),
            BookFormat::Cbz,
        );

        let id = db.insert_or_update_book(&meta).expect("insert failed");
        assert!(id > 0);

        let fetched = db.get_book(id).expect("get_book failed").expect("book not found");
        assert_eq!(fetched.id, Some(id));
        assert_eq!(fetched.title, "one_piece_vol1");
        assert_eq!(fetched.format, BookFormat::Cbz);
        assert_eq!(fetched.total_pages, 0);
        assert_eq!(fetched.last_page, 0);
        assert_eq!(fetched.progress_percent, 0.0);

        let fetched_by_path = db
            .get_book_by_path(Path::new("/library/manga/one_piece_vol1.cbz"))
            .expect("get_book_by_path failed")
            .expect("book not found by path");
        assert_eq!(fetched_by_path.id, Some(id));
    }

    #[test]
    fn test_upsert_existing_path() {
        let db = Database::open_in_memory().expect("db open failed");
        let mut meta = BookMetadata::new(
            PathBuf::from("/library/comics/spider_man_001.cbz"),
            BookFormat::Cbz,
        );
        meta.title = "Spider-Man #1".to_string();
        meta.total_pages = 24;

        let id1 = db.insert_or_update_book(&meta).expect("insert failed");

        // Re-insert same path with updated title and pages
        meta.title = "Spider-Man #1 (Remastered)".to_string();
        meta.total_pages = 28;
        let id2 = db.insert_or_update_book(&meta).expect("upsert failed");

        assert_eq!(id1, id2);

        let fetched = db.get_book(id1).expect("get failed").expect("not found");
        assert_eq!(fetched.title, "Spider-Man #1 (Remastered)");
        assert_eq!(fetched.total_pages, 28);
    }

    #[test]
    fn test_list_books_and_query_search() {
        let db = Database::open_in_memory().expect("db open failed");

        let b1 = BookMetadata::new(PathBuf::from("/books/naruto_v01.cbz"), BookFormat::Cbz);
        let b2 = BookMetadata::new(PathBuf::from("/books/bleach_v01.cbz"), BookFormat::Cbz);
        let b3 = BookMetadata::new(PathBuf::from("/books/naruto_v02.cbz"), BookFormat::Cbz);

        db.insert_or_update_book(&b1).unwrap();
        db.insert_or_update_book(&b2).unwrap();
        db.insert_or_update_book(&b3).unwrap();

        let all = db.list_books(None).unwrap();
        assert_eq!(all.len(), 3);

        let naruto_search = db.list_books(Some("naruto")).unwrap();
        assert_eq!(naruto_search.len(), 2);

        let bleach_search = db.list_books(Some("bleach")).unwrap();
        assert_eq!(bleach_search.len(), 1);
        assert_eq!(bleach_search[0].title, "bleach_v01");

        let none_search = db.list_books(Some("one_piece")).unwrap();
        assert!(none_search.is_empty());
    }

    #[test]
    fn test_update_progress_and_history() {
        let db = Database::open_in_memory().expect("db open failed");
        let meta = BookMetadata::new(PathBuf::from("/books/test_progress.epub"), BookFormat::Epub);
        let id = db.insert_or_update_book(&meta).unwrap();

        db.update_progress(id, 25, 100).expect("update progress failed");

        let updated = db.get_book(id).unwrap().unwrap();
        assert_eq!(updated.last_page, 25);
        assert_eq!(updated.total_pages, 100);
        assert_eq!(updated.progress_percent, 26.0);

        let history = db.get_reading_history(id, 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].page_index, 25);

        // Update progress again
        db.update_progress(id, 50, 100).unwrap();
        let history2 = db.get_reading_history(id, 10).unwrap();
        assert_eq!(history2.len(), 2);
        assert_eq!(history2[0].page_index, 50);

        // Last 0-indexed page (99 of 100) reaches 100.0%
        db.update_progress(id, 99, 100).unwrap();
        let completed = db.get_book(id).unwrap().unwrap();
        assert_eq!(completed.last_page, 99);
        assert_eq!(completed.progress_percent, 100.0);
    }

    #[test]
    fn test_save_cover() {
        let temp_dir = tempfile::tempdir().expect("tempdir failed");
        let db = Database::open_in_memory()
            .expect("db failed")
            .with_covers_dir(temp_dir.path().join("covers"));

        let meta = BookMetadata::new(PathBuf::from("/books/cover_test.pdf"), BookFormat::Pdf);
        let id = db.insert_or_update_book(&meta).unwrap();

        // PNG magic bytes
        let png_bytes = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x01];
        let cover_path = db.save_cover(id, &png_bytes).expect("save_cover failed");

        assert!(cover_path.exists());
        assert_eq!(cover_path.extension().and_then(|s| s.to_str()), Some("png"));

        let book = db.get_book(id).unwrap().unwrap();
        assert_eq!(book.cover_path, Some(cover_path));
    }

    #[test]
    fn test_delete_book_cascades() {
        let db = Database::open_in_memory().expect("db failed");
        let meta = BookMetadata::new(PathBuf::from("/books/to_delete.cbz"), BookFormat::Cbz);
        let id = db.insert_or_update_book(&meta).unwrap();

        db.update_progress(id, 10, 50).unwrap();
        let bookmark_id = db.add_bookmark(id, 10, Some("Great chapter")).unwrap();
        assert!(bookmark_id > 0);

        // Verify bookmark exists
        let bookmarks = db.get_bookmarks(id).unwrap();
        assert_eq!(bookmarks.len(), 1);

        // Delete book
        db.delete_book(id).expect("delete failed");

        // Verify book is gone
        assert!(db.get_book(id).unwrap().is_none());

        // Verify bookmarks and history were cascade deleted
        let bookmarks_after = db.get_bookmarks(id).unwrap();
        assert!(bookmarks_after.is_empty());
        let history_after = db.get_reading_history(id, 10).unwrap();
        assert!(history_after.is_empty());
    }

    #[test]
    fn test_bookmarks_crud() {
        let db = Database::open_in_memory().expect("db failed");
        let meta = BookMetadata::new(PathBuf::from("/books/bookmarks_test.cbz"), BookFormat::Cbz);
        let id = db.insert_or_update_book(&meta).unwrap();

        let bm1 = db.add_bookmark(id, 5, Some("Note 1")).unwrap();
        let bm2 = db.add_bookmark(id, 12, None).unwrap();

        let list = db.get_bookmarks(id).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].page_index, 5);
        assert_eq!(list[0].note.as_deref(), Some("Note 1"));
        assert_eq!(list[1].page_index, 12);
        assert_eq!(list[1].note, None);

        db.delete_bookmark(bm1).unwrap();
        let list_after = db.get_bookmarks(id).unwrap();
        assert_eq!(list_after.len(), 1);
        assert_eq!(list_after[0].id, bm2);
    }

    #[test]
    fn test_series_and_chapters_crud() {
        let db = Database::open_in_memory().expect("db failed");

        // Create Series
        let s_id = db
            .get_or_create_series("Frieren: Beyond Journey's End", Some("manga-123"), None)
            .expect("create series failed");
        assert!(s_id > 0);

        // Idempotent get_or_create
        let s_id2 = db
            .get_or_create_series("Frieren: Beyond Journey's End", None, None)
            .expect("get series failed");
        assert_eq!(s_id, s_id2);

        // Insert Chapters out of order
        let ch2 = DbChapter {
            id: None,
            series_id: s_id,
            title: "Chapter 2".to_string(),
            chapter_number: 2.0,
            file_path: PathBuf::from("/downloads/frieren/Ch. 2.cbz"),
            page_count: 32,
            current_page: 0,
            is_read: false,
        };
        let ch1 = DbChapter {
            id: None,
            series_id: s_id,
            title: "Chapter 1".to_string(),
            chapter_number: 1.0,
            file_path: PathBuf::from("/downloads/frieren/Ch. 1.cbz"),
            page_count: 45,
            current_page: 10,
            is_read: false,
        };

        let ch2_id = db.insert_or_update_chapter(&ch2).expect("insert ch2");
        let ch1_id = db.insert_or_update_chapter(&ch1).expect("insert ch1");
        assert!(ch2_id > 0);
        assert!(ch1_id > 0);

        // Verify sorted chapters query (ascending order)
        let chapters = db.get_series_chapters(s_id).expect("get chapters");
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].chapter_number, 1.0);
        assert_eq!(chapters[1].chapter_number, 2.0);

        // List series with chapters rollup
        let series_all = db.list_series(None).expect("list series");
        assert_eq!(series_all.len(), 1);
        assert_eq!(series_all[0].series.title, "Frieren: Beyond Journey's End");
        assert_eq!(series_all[0].chapters.len(), 2);

        // Toggle series favorite
        let fav1 = db.toggle_series_favorite(s_id).expect("toggle fav");
        assert!(fav1);
        let fav2 = db.toggle_series_favorite(s_id).expect("toggle fav 2");
        assert!(!fav2);

        // Mark chapter read
        db.mark_chapter_read(ch1_id, true).expect("mark read");
        let chapters_updated = db.get_series_chapters(s_id).expect("get chapters updated");
        assert!(chapters_updated[0].is_read);
        assert!(!chapters_updated[1].is_read);

        // Update progress
        db.update_chapter_progress(ch2_id, 15, 32).expect("update progress");
        let chapters_prog = db.get_series_chapters(s_id).expect("get chapters prog");
        assert_eq!(chapters_prog[1].current_page, 15);
    }

    #[test]
    fn test_migration_merges_ungrouped_series_and_prune_missing_files() {
        let temp = tempfile::tempdir().unwrap();
        let covers_dir = temp.path().join("covers");
        std::fs::create_dir_all(&covers_dir).unwrap();

        let db = Database::open_in_memory()
            .unwrap()
            .with_covers_dir(covers_dir);

        // Simulate legacy ungrouped series rows inserted before normalization existed
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO series (id, title, source_id, cover_path, is_favorite, updated_at)
                 VALUES (1, 'Tsukimichi: Moonlit Fantasy - Ch. 120', NULL, NULL, 0, 100)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO series (id, title, source_id, cover_path, is_favorite, updated_at)
                 VALUES (2, 'Tsukimichi: Moonlit Fantasy - Ch. 121', 'uuid-123', NULL, 1, 200)",
                [],
            )
            .unwrap();

            let f1 = temp.path().join("ch120.cbz");
            let f2 = temp.path().join("ch121.cbz");
            std::fs::write(&f1, b"cbz1").unwrap();
            std::fs::write(&f2, b"cbz2").unwrap();

            conn.execute(
                "INSERT INTO chapters (series_id, title, chapter_number, file_path, page_count, current_page, is_read)
                 VALUES (1, 'Ch 120', 120.0, ?1, 10, 0, 0)",
                params![f1.to_string_lossy().to_string()],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO chapters (series_id, title, chapter_number, file_path, page_count, current_page, is_read)
                 VALUES (2, 'Ch 121', 121.0, ?1, 12, 0, 0)",
                params![f2.to_string_lossy().to_string()],
            )
            .unwrap();
        }

        // Run migration
        db.migrate_series_grouping_and_covers().unwrap();

        let series = db.list_series(None).unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].series.title, "Tsukimichi: Moonlit Fantasy");
        assert_eq!(series[0].series.source_id.as_deref(), Some("uuid-123"));
        assert!(series[0].series.is_favorite);
        assert_eq!(series[0].chapters.len(), 2);

        // Delete ch120 on disk -> prune removes only ch120; delete ch121 -> prune removes ch121 and empty series
        std::fs::remove_file(temp.path().join("ch120.cbz")).unwrap();
        db.prune_missing_files().unwrap();
        let after_one = db.list_series(None).unwrap();
        assert_eq!(after_one.len(), 1);
        assert_eq!(after_one[0].chapters.len(), 1);

        std::fs::remove_file(temp.path().join("ch121.cbz")).unwrap();
        db.prune_missing_files().unwrap();
        assert!(db.list_series(None).unwrap().is_empty());
    }

    #[test]
    fn test_list_continue_reading_orders_by_most_recent() {
        let db = Database::open_in_memory().unwrap();

        // Insert older online entry (t = 1000) and newer online entry (t = 3000)
        db.upsert_online_history(&OnlineHistoryEntry {
            id: 0,
            source_id: "mangadex".to_string(),
            manga_id: "md-old".to_string(),
            manga_title: "Older Online".to_string(),
            cover_url: String::new(),
            chapter_id: "ch-old".to_string(),
            chapter_number: "12".to_string(),
            chapter_title: "Chapter 12".to_string(),
            page_index: 4,
            total_pages: 20,
            updated_at: 1000,
        })
        .unwrap();

        db.upsert_online_history(&OnlineHistoryEntry {
            id: 0,
            source_id: "mangadex".to_string(),
            manga_id: "md-new".to_string(),
            manga_title: "Newest Online".to_string(),
            cover_url: String::new(),
            chapter_id: "ch-new".to_string(),
            chapter_number: "45".to_string(),
            chapter_title: "Chapter 45".to_string(),
            page_index: 9,
            total_pages: 10,
            updated_at: 3000,
        })
        .unwrap();

        // Insert local series with progress at t = 2000 (middle)
        let s_id = db.get_or_create_series("Middle Local", None, None).unwrap();
        let ch_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id: s_id,
                title: "Chapter 3".to_string(),
                chapter_number: 3.0,
                file_path: PathBuf::from("middle_ch3.cbz"),
                page_count: 25,
                current_page: 10,
                is_read: false,
            })
            .unwrap();
        db.update_chapter_progress(ch_id, 10, 25).unwrap();
        {
            let conn = db.conn.lock().unwrap();
            conn.execute("UPDATE series SET updated_at = 2000 WHERE id = ?1", params![s_id])
                .unwrap();
        }

        let items = db.list_continue_reading(12).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "Newest Online");
        assert_eq!(items[0].last_chapter_label, "Ch. 45");
        assert_eq!(items[1].title, "Middle Local");
        assert_eq!(items[1].last_chapter_label, "Ch. 3");
        assert_eq!(items[1].local_series_id, Some(s_id));
        assert_eq!(items[2].title, "Older Online");
    }

    #[test]
    fn test_custom_sources_crud_and_migration_defaults() {
        let db = Database::open_in_memory().unwrap();

        let cfg = CustomSourceConfig {
            id: "suwayomi-home".to_string(),
            name: "Home Suwayomi".to_string(),
            kind: SourceKind::Suwayomi,
            base_url: "http://127.0.0.1:4567".to_string(),
            auth: SourceAuth::Basic {
                username: "reader".to_string(),
                password: "secret".to_string(),
            },
            manifest_json: None,
            enabled: true,
        };
        db.upsert_custom_source(&cfg).unwrap();

        let listed = db.list_custom_sources().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0], cfg);

        db.set_custom_source_enabled("suwayomi-home", false).unwrap();
        let updated = db.list_custom_sources().unwrap();
        assert!(!updated[0].enabled);

        // Migration default checks: existing/new series, download queue, and online history default to 'mangadex'
        let s_id = db.get_or_create_series("Default Source Series", Some("uuid-abc"), None).unwrap();
        assert_eq!(db.get_series_provider_id(s_id).unwrap(), "mangadex");

        db.set_series_provider_id(s_id, "suwayomi-home").unwrap();
        assert_eq!(db.get_series_provider_id(s_id).unwrap(), "suwayomi-home");

        db.upsert_download_task(&DownloadTask {
            id: "dl-1".to_string(),
            manga_id: "m1".to_string(),
            manga_title: "Manga One".to_string(),
            chapter_id: "c1".to_string(),
            chapter_number: "1".to_string(),
            total_pages: 10,
            downloaded_pages: 0,
            status: DownloadStatus::Pending,
            source_id: "suwayomi-home".to_string(),
        })
        .unwrap();
        let tasks = db.load_download_tasks().unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].source_id, "suwayomi-home");

        db.delete_custom_source("suwayomi-home").unwrap();
        assert!(db.list_custom_sources().unwrap().is_empty());
    }

    #[test]
    fn test_get_read_online_chapter_ids_batches_completed_chapters() {
        let db = Database::open_in_memory().unwrap();

        db.upsert_online_history(&OnlineHistoryEntry {
            id: 0,
            source_id: "mangadex".into(),
            manga_id: "manga-read".into(),
            manga_title: "Test Series".into(),
            cover_url: String::new(),
            chapter_id: "ch-done-1".into(),
            chapter_number: "1".into(),
            chapter_title: "Ch 1".into(),
            page_index: 19,
            total_pages: 20,
            updated_at: 100,
        })
        .unwrap();

        db.upsert_online_history(&OnlineHistoryEntry {
            id: 0,
            source_id: "mangadex".into(),
            manga_id: "manga-read".into(),
            manga_title: "Test Series".into(),
            cover_url: String::new(),
            chapter_id: "ch-in-progress".into(),
            chapter_number: "2".into(),
            chapter_title: "Ch 2".into(),
            page_index: 5,
            total_pages: 20,
            updated_at: 200,
        })
        .unwrap();

        db.upsert_online_history(&OnlineHistoryEntry {
            id: 0,
            source_id: "mangadex".into(),
            manga_id: "other-manga".into(),
            manga_title: "Other".into(),
            cover_url: String::new(),
            chapter_id: "ch-other-done".into(),
            chapter_number: "1".into(),
            chapter_title: "Ch 1".into(),
            page_index: 9,
            total_pages: 10,
            updated_at: 300,
        })
        .unwrap();

        let read = db.get_read_online_chapter_ids("manga-read").unwrap();
        assert_eq!(read.len(), 1);
        assert!(read.contains("ch-done-1"));
        assert!(!read.contains("ch-in-progress"));
        assert!(!read.contains("ch-other-done"));
    }

    #[test]
    fn test_get_last_read_online_and_local_chapter_prioritizes_most_recent() {
        let db = Database::open_in_memory().unwrap();

        // Online: Ch 3 finished at t=100, then user re-read Ch 1 up to page 4 at t=200
        db.upsert_online_history(&OnlineHistoryEntry {
            id: 0,
            source_id: "mangadex".into(),
            manga_id: "m-online".into(),
            manga_title: "Series".into(),
            cover_url: String::new(),
            chapter_id: "ch-3".into(),
            chapter_number: "3".into(),
            chapter_title: "Three".into(),
            page_index: 19,
            total_pages: 20,
            updated_at: 100,
        })
        .unwrap();

        db.upsert_online_history(&OnlineHistoryEntry {
            id: 0,
            source_id: "mangadex".into(),
            manga_id: "m-online".into(),
            manga_title: "Series".into(),
            cover_url: String::new(),
            chapter_id: "ch-1".into(),
            chapter_number: "1".into(),
            chapter_title: "One".into(),
            page_index: 4,
            total_pages: 20,
            updated_at: 200,
        })
        .unwrap();

        // Different source_id with same manga_id must not leak across sources
        db.upsert_online_history(&OnlineHistoryEntry {
            id: 0,
            source_id: "suwayomi-1".into(),
            manga_id: "m-online".into(),
            manga_title: "Series".into(),
            cover_url: String::new(),
            chapter_id: "suw-ch-9".into(),
            chapter_number: "9".into(),
            chapter_title: "Nine".into(),
            page_index: 2,
            total_pages: 15,
            updated_at: 500,
        })
        .unwrap();

        let online_last = db
            .get_last_read_online_chapter("mangadex", "m-online")
            .unwrap()
            .expect("should resolve most recent mangadex entry");
        assert_eq!(online_last.chapter_id, "ch-1");
        assert_eq!(online_last.current_page, 4);
        assert!(!online_last.is_completed);

        // Local: Ch 2 completed earlier (updated_at=100), then Ch 1 re-opened mid-way (updated_at=300)
        let sid = db.get_or_create_series("Local Series", None, None).unwrap();
        let ch1_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id: sid,
                title: "Chapter 1".into(),
                chapter_number: 1.0,
                file_path: PathBuf::from("local_ch1.cbz"),
                page_count: 20,
                current_page: 5,
                is_read: true, // previously finished, now stopped mid-way on re-read
            })
            .unwrap();
        let ch2_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id: sid,
                title: "Chapter 2".into(),
                chapter_number: 2.0,
                file_path: PathBuf::from("local_ch2.cbz"),
                page_count: 20,
                current_page: 19,
                is_read: true,
            })
            .unwrap();

        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "UPDATE chapters SET updated_at = 100 WHERE id = ?1",
                params![ch2_id],
            )
            .unwrap();
            conn.execute(
                "UPDATE chapters SET updated_at = 300 WHERE id = ?1",
                params![ch1_id],
            )
            .unwrap();
        }

        let local_last = db
            .get_last_read_local_chapter(sid)
            .unwrap()
            .expect("should resolve most recent local chapter");
        assert_eq!(local_last.chapter_id, ch1_id.to_string());
        assert_eq!(local_last.current_page, 5);
        assert!(!local_last.is_completed);
    }

    #[test]
    fn test_sql_like_escaping_in_books_and_series() {
        let db = Database::open_in_memory().unwrap();

        let mut b1 = BookMetadata::new(PathBuf::from("/books/mob_pct.cbz"), BookFormat::Cbz);
        b1.title = "100% Mob".to_string();
        let mut b2 = BookMetadata::new(PathBuf::from("/books/mob_1000.cbz"), BookFormat::Cbz);
        b2.title = "1000 Mob".to_string();
        let mut b3 = BookMetadata::new(PathBuf::from("/books/foo_bar_book.cbz"), BookFormat::Cbz);
        b3.title = "foo_bar".to_string();
        let mut b4 = BookMetadata::new(PathBuf::from("/books/fooxbar_book.cbz"), BookFormat::Cbz);
        b4.title = "fooxbar".to_string();

        db.insert_or_update_book(&b1).unwrap();
        db.insert_or_update_book(&b2).unwrap();
        db.insert_or_update_book(&b3).unwrap();
        db.insert_or_update_book(&b4).unwrap();

        let pct_books = db.list_books(Some("100%")).unwrap();
        assert_eq!(pct_books.len(), 1);
        assert_eq!(pct_books[0].title, "100% Mob");

        let underscore_books = db.list_books(Some("foo_bar")).unwrap();
        assert_eq!(underscore_books.len(), 1);
        assert_eq!(underscore_books[0].title, "foo_bar");

        for (idx, title) in ["100% Mob", "1000 Mob", "foo_bar", "fooxbar"]
            .iter()
            .enumerate()
        {
            let sid = db.get_or_create_series(title, None, None).unwrap();
            db.insert_or_update_chapter(&DbChapter {
                id: None,
                series_id: sid,
                title: "Ch 1".to_string(),
                chapter_number: 1.0,
                file_path: PathBuf::from(format!("/series/s{idx}_ch1.cbz")),
                page_count: 10,
                current_page: 0,
                is_read: false,
            })
            .unwrap();
        }

        let pct_series = db.list_series(Some("100%")).unwrap();
        assert_eq!(pct_series.len(), 1);
        assert_eq!(pct_series[0].series.title, "100% Mob");

        let underscore_series = db.list_series(Some("foo_bar")).unwrap();
        assert_eq!(underscore_series.len(), 1);
        assert_eq!(underscore_series[0].series.title, "foo_bar");
    }

    #[test]
    fn test_set_series_in_library_persists_custom_provider_id() {
        let db = Database::open_in_memory().unwrap();

        let added = db
            .set_series_in_library(
                "suw-manga-99",
                "suwayomi-home",
                "Online Only Custom Series",
                None,
                true,
            )
            .unwrap();
        assert!(added);
        assert!(db
            .is_series_in_library("suw-manga-99", "Online Only Custom Series")
            .unwrap());

        let favs = db.list_favorite_series().unwrap();
        assert_eq!(favs.len(), 1);
        assert!(favs[0].chapters.is_empty());
        let sid = favs[0].series.id.expect("series id should exist");
        assert_eq!(db.get_series_provider_id(sid).unwrap(), "suwayomi-home");

        // Updating an existing series in library also updates provider_id atomically
        db.set_series_in_library(
            "suw-manga-99",
            "opds-nas",
            "Online Only Custom Series",
            None,
            true,
        )
        .unwrap();
        assert_eq!(db.get_series_provider_id(sid).unwrap(), "opds-nas");
    }

    #[test]
    fn test_mark_chapter_read_on_partial_chapter_marks_completed() {
        let db = Database::open_in_memory().unwrap();

        let sid = db.get_or_create_series("Partial Read Series", None, None).unwrap();
        let ch_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id: sid,
                title: "Chapter 1".into(),
                chapter_number: 1.0,
                file_path: PathBuf::from("/partial/ch1.cbz"),
                page_count: 20,
                current_page: 5,
                is_read: false,
            })
            .unwrap();
        db.update_chapter_progress(ch_id, 5, 20).unwrap();

        let before = db
            .get_last_read_local_chapter(sid)
            .unwrap()
            .expect("should find partially read chapter");
        assert_eq!(before.current_page, 5);
        assert!(!before.is_completed);

        db.mark_chapter_read(ch_id, true).unwrap();

        let after = db
            .get_last_read_local_chapter(sid)
            .unwrap()
            .expect("should find completed chapter");
        assert_eq!(after.current_page, 0);
        assert!(after.is_completed);
    }

    #[test]
    fn test_count_favorite_series_matches_list_favorite_series() {
        let db = Database::open_in_memory().unwrap();

        // 1. Neither favorite nor in_library
        let _neither_id = db.get_or_create_series("Neither Series", None, None).unwrap();

        // 2. Favorite only
        let fav_only_id = db.get_or_create_series("Favorite Only", None, None).unwrap();
        db.toggle_series_favorite(fav_only_id).unwrap();

        // 3. In-library only
        db.set_series_in_library("src-lib", "mangadex", "In Library Only", None, true)
            .unwrap();

        // 4. Both favorite and in_library
        let both_id = db.get_or_create_series("Both Flags", Some("src-both"), None).unwrap();
        db.toggle_series_favorite(both_id).unwrap();
        db.set_series_in_library("src-both", "mangadex", "Both Flags", None, true)
            .unwrap();

        let list = db.list_favorite_series().unwrap();
        let count = db.count_favorite_series().unwrap();
        assert_eq!(count, 3);
        assert_eq!(count, list.len());

        // Removing in_library on "Both Flags" leaves it favorited -> count stays 3
        db.set_series_in_library("src-both", "mangadex", "Both Flags", None, false)
            .unwrap();
        assert_eq!(db.count_favorite_series().unwrap(), 3);
        assert_eq!(
            db.count_favorite_series().unwrap(),
            db.list_favorite_series().unwrap().len()
        );

        // Removing in_library on "In Library Only" drops count to 2
        db.set_series_in_library("src-lib", "mangadex", "In Library Only", None, false)
            .unwrap();
        assert_eq!(db.count_favorite_series().unwrap(), 2);
        assert_eq!(
            db.count_favorite_series().unwrap(),
            db.list_favorite_series().unwrap().len()
        );
    }

    #[test]
    fn test_custom_sources_default_auth_json_deserializes_as_none() {
        let db = Database::open_in_memory().unwrap();
        let raw_auth_json: String = {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO custom_sources (id, name, kind, base_url, created_at, updated_at)
                 VALUES ('default-auth-src', 'Default Auth', 'opds', 'https://example.org/opds', 100, 100)",
                [],
            )
            .unwrap();
            conn.query_row(
                "SELECT auth_json FROM custom_sources WHERE id = 'default-auth-src'",
                [],
                |row| row.get(0),
            )
            .unwrap()
        };

        let parsed: SourceAuth = serde_json::from_str(&raw_auth_json)
            .expect("default auth_json should deserialize cleanly");
        assert_eq!(parsed, SourceAuth::None);

        let listed = db.list_custom_sources().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].auth, SourceAuth::None);
    }
}
