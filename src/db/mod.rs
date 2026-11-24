use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use directories::ProjectDirs;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::types::{BookFormat, BookMetadata};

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
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database")
            .field("covers_dir", &self.covers_dir)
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

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            covers_dir,
        })
    }

    /// Opens an in-memory SQLite database for unit tests or ephemeral sessions.
    pub fn open_in_memory() -> anyhow::Result<Self> {
        let conn = Connection::open_in_memory()?;
        init_schema(&conn)?;
        let covers_dir = std::env::temp_dir().join("solstice_test_covers");

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            covers_dir,
        })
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

        // Insert or update on conflict by unique path
        let id: i64 = conn.query_row(
            "INSERT INTO books (
                 path, title, format, total_pages, last_page,
                 progress_percent, cover_path, created_at, updated_at,
                 is_favorite, unread_count
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(path) DO UPDATE SET
                 title = excluded.title,
                 format = excluded.format,
                 total_pages = excluded.total_pages,
                 last_page = excluded.last_page,
                 progress_percent = excluded.progress_percent,
                 cover_path = COALESCE(excluded.cover_path, books.cover_path),
                 updated_at = excluded.updated_at,
                 is_favorite = excluded.is_favorite,
                 unread_count = excluded.unread_count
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
                let pattern = format!("%{q}%");
                let mut stmt = conn.prepare(
                    "SELECT id, path, title, format, total_pages, last_page,
                            progress_percent, cover_path, created_at, updated_at,
                            is_favorite, unread_count
                     FROM books
                     WHERE title LIKE ?1 OR path LIKE ?1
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
        let progress_percent = if total_pages > 0 {
            ((last_page as f32 / total_pages as f32) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };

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

    /// Saves thumbnail cover bytes to `<cache_dir>/solstice/covers/{book_id}.png` (or `.jpg`),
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

        std::fs::create_dir_all(&self.covers_dir)?;
        let cover_path = self.covers_dir.join(format!("{book_id}.{ext}"));
        std::fs::write(&cover_path, image_bytes)?;

        let now = now_secs();
        let path_str = cover_path.to_string_lossy().to_string();

        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let updated = conn.execute(
            "UPDATE books
             SET cover_path = ?1,
                 updated_at = ?2
             WHERE id = ?3",
            params![path_str, now, book_id],
        )?;

        if updated == 0 {
            anyhow::bail!("Book with id {book_id} not found");
        }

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

    /// Gets an existing series by title or creates a new one, returning the series `id`.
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

        let existing: rusqlite::Result<i64> = conn.query_row(
            "SELECT id FROM series WHERE title = ?1",
            params![title],
            |row| row.get(0),
        );

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        match existing {
            Ok(id) => {
                if let Some(path) = cover_path {
                    let cover_str = path.to_str().unwrap_or_default();
                    let _ = conn.execute(
                        "UPDATE series SET cover_path = COALESCE(cover_path, ?1), updated_at = ?2 WHERE id = ?3",
                        params![cover_str, now, id],
                    );
                }
                Ok(id)
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                let cover_str = cover_path.and_then(|p| p.to_str());
                conn.execute(
                    "INSERT INTO series (title, source_id, cover_path, is_favorite, updated_at)
                     VALUES (?1, ?2, ?3, 0, ?4)",
                    params![title, source_id, cover_str, now],
                )?;
                Ok(conn.last_insert_rowid())
            }
            Err(e) => Err(anyhow::anyhow!("Query series error: {e}")),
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
    pub fn insert_or_update_chapter(&self, ch: &DbChapter) -> anyhow::Result<i64> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let path_str = ch.file_path.to_str().unwrap_or_default();
        let is_read_int = if ch.is_read { 1 } else { 0 };

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        conn.execute(
            "INSERT INTO chapters (series_id, title, chapter_number, file_path, page_count, current_page, is_read)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(file_path) DO UPDATE SET
                 title = excluded.title,
                 chapter_number = excluded.chapter_number,
                 page_count = excluded.page_count,
                 current_page = excluded.current_page,
                 is_read = excluded.is_read",
            params![
                ch.series_id,
                ch.title,
                ch.chapter_number,
                path_str,
                ch.page_count as i64,
                ch.current_page as i64,
                is_read_int,
            ],
        )?;

        let ch_id = conn.last_insert_rowid();

        // Bump series updated_at
        let _ = conn.execute(
            "UPDATE series SET updated_at = ?1 WHERE id = ?2",
            params![now, ch.series_id],
        );

        Ok(ch_id)
    }

    /// Lists all series with their attached chapters.
    pub fn list_series(&self, query: Option<&str>) -> anyhow::Result<Vec<SeriesWithChapters>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut series_sql = "SELECT id, title, source_id, cover_path, is_favorite, updated_at FROM series".to_string();
        if let Some(q) = query {
            if !q.trim().is_empty() {
                series_sql.push_str(" WHERE title LIKE '%");
                series_sql.push_str(&q.replace('\'', "''"));
                series_sql.push_str("%'");
            }
        }
        series_sql.push_str(" ORDER BY updated_at DESC, id DESC");

        let mut stmt = conn.prepare(&series_sql)?;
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
                 WHERE series_id = ?1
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

    /// Returns all chapters for a specific series, sorted by chapter number ascending.
    pub fn get_series_chapters(&self, series_id: i64) -> anyhow::Result<Vec<DbChapter>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let mut stmt = conn.prepare(
            "SELECT id, series_id, title, chapter_number, file_path, page_count, current_page, is_read
             FROM chapters
             WHERE series_id = ?1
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

    /// Sets read status for a chapter by ID or file path.
    pub fn mark_chapter_read(&self, chapter_id: i64, is_read: bool) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        let is_read_int = if is_read { 1 } else { 0 };
        conn.execute(
            "UPDATE chapters SET is_read = ?1 WHERE id = ?2",
            params![is_read_int, chapter_id],
        )?;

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

        conn.execute(
            "UPDATE chapters SET current_page = ?1, page_count = ?2, is_read = MAX(is_read, ?3) WHERE id = ?4",
            params![current_page as i64, page_count as i64, is_read, chapter_id],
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

    /// Removes a series and its associated chapters from the database (cascade removes chapters).
    pub fn remove_series(&self, series_id: i64) -> anyhow::Result<()> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        conn.execute("DELETE FROM series WHERE id = ?1", params![series_id])?;
        Ok(())
    }

    /// Deletes a chapter by its ID. If this was the last chapter in the series, deletes the empty series as well.
    /// Returns Some(series_id) if the series was also deleted, or None if the series still has remaining chapters.
    pub fn delete_chapter(&self, chapter_id: i64) -> anyhow::Result<Option<i64>> {
        let conn = self
            .conn
            .lock()
            .map_err(|e| anyhow::anyhow!("Database lock poisoned: {e}"))?;

        // Find the series_id for this chapter
        let series_id: rusqlite::Result<i64> = conn.query_row(
            "SELECT series_id FROM chapters WHERE id = ?1",
            params![chapter_id],
            |row| row.get(0),
        );

        let s_id = match series_id {
            Ok(id) => id,
            Err(rusqlite::Error::QueryReturnedNoRows) => return Ok(None),
            Err(e) => return Err(e.into()),
        };

        conn.execute("DELETE FROM chapters WHERE id = ?1", params![chapter_id])?;

        // Check if any chapters remain in this series
        let remaining_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM chapters WHERE series_id = ?1",
            params![s_id],
            |row| row.get(0),
        )?;

        if remaining_count == 0 {
            conn.execute("DELETE FROM series WHERE id = ?1", params![s_id])?;
            Ok(Some(s_id))
        } else {
            Ok(None)
        }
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
             unread_count INTEGER NOT NULL DEFAULT 0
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
             FOREIGN KEY(series_id) REFERENCES series(id) ON DELETE CASCADE
         );
         CREATE TABLE IF NOT EXISTS app_settings (
             key TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_books_path ON books(path);
         CREATE INDEX IF NOT EXISTS idx_reading_history_book ON reading_history(book_id);
         CREATE INDEX IF NOT EXISTS idx_bookmarks_book ON bookmarks(book_id);
         CREATE INDEX IF NOT EXISTS idx_series_title ON series(title);
         CREATE INDEX IF NOT EXISTS idx_chapters_series ON chapters(series_id);
         CREATE INDEX IF NOT EXISTS idx_chapters_file_path ON chapters(file_path);",
    )?;

    // Safe migration for existing schemas
    let _ = conn.execute("ALTER TABLE books ADD COLUMN is_favorite INTEGER NOT NULL DEFAULT 0", []);
    let _ = conn.execute("ALTER TABLE books ADD COLUMN unread_count INTEGER NOT NULL DEFAULT 0", []);

    Ok(())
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
        assert_eq!(updated.progress_percent, 25.0);

        let history = db.get_reading_history(id, 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].page_index, 25);

        // Update progress again
        db.update_progress(id, 50, 100).unwrap();
        let history2 = db.get_reading_history(id, 10).unwrap();
        assert_eq!(history2.len(), 2);
        assert_eq!(history2[0].page_index, 50);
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
}
