//! Solstice Dense Cover-First Desktop Manga Library View
//!
//! Inspired by MangaYouKnow, styled in Solstice dark celestial purple theme.
//! Features:
//! - Floating Centered Top Stats/Filter Bar (Total count, Favorites, Chapters, To Read switch, Refresh)
//! - Responsive Poster Grid with 2:3 aspect ratio cover cards & 10px-12px uniform spacing
//! - Floating Bottom Pagination Bar
//! - Series grouping with cover art & chapter list detail view

use std::path::{Path, PathBuf};
use iced::widget::{
    button, column, container, mouse_area, row, scrollable, stack, text, text_input, Space,
};
use iced::{Alignment, Background, Border, ContentFit, Element, Length, Point, Task};

use crate::db::{self, Database, DbChapter, SeriesWithChapters};
use crate::formats;
use crate::types::{BookFormat, BookMetadata, ResumeTarget};
use crate::ui::components::clipped_image::ClippedImage;
use crate::ui::components::context_menu::{
    view_context_menu_overlay, view_delete_confirmation_modal, ContextMenuAction,
    ContextMenuState, ContextMenuTarget, PendingDelete,
};
use crate::ui::components::manga_card::{self, CardMessage};
use crate::ui::icons;
use crate::ui::theme;

// ============================================================================
// 1. SORT CRITERIA
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LibrarySort {
    #[default]
    Recent,
    Title,
    Progress,
    Format,
}

impl LibrarySort {
    pub const ALL: [LibrarySort; 4] = [
        LibrarySort::Recent,
        LibrarySort::Title,
        LibrarySort::Progress,
        LibrarySort::Format,
    ];
}

impl std::fmt::Display for LibrarySort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LibrarySort::Recent => write!(f, "Recent"),
            LibrarySort::Title => write!(f, "Title"),
            LibrarySort::Progress => write!(f, "Progress"),
            LibrarySort::Format => write!(f, "Format"),
        }
    }
}

// ============================================================================
// 2. LIBRARY MESSAGES
// ============================================================================

#[derive(Debug, Clone)]
pub enum LibraryMessage {
    SearchChanged(String),
    SortChanged(LibrarySort),
    BookClicked(i64),
    SeriesSelected(i64),
    BackToSeriesGrid,
    ReadDbChapter(DbChapter),
    ResumeOrReadSeries {
        series_id: i64,
        chapter_index: usize,
        start_page: usize,
    },
    ToggleSeriesFavorite(i64),
    ToggleToReadOnly,
    PrevPage,
    NextPage,
    GoToPage(usize),
    CardAction(CardMessage),
    AddFolderClicked,
    OpenFileClicked,
    DirectoryScanned(Vec<BookMetadata>),
    RefreshLibrary,
    FolderSelected(Option<PathBuf>),
    FileSelected(Option<PathBuf>),
    CursorMoved(Point),
    ShowSeriesContextMenu(i64),
    ShowChapterContextMenu(DbChapter),
    OpenContextMenu(ContextMenuTarget),
    ContextMenuAction(ContextMenuAction),
    DismissContextMenu,
    RequestDeleteSeries(i64),
    RequestDeleteChapter(DbChapter),
    ConfirmDelete,
    CancelDelete,
    DismissError,
}

// ============================================================================
// 3. LIBRARY STATE
// ============================================================================

pub struct Library {
    pub books: Vec<BookMetadata>,
    pub series_list: Vec<SeriesWithChapters>,
    pub active_series_detail: Option<i64>,
    pub active_resume_target: ResumeTarget,
    pub detail_back_label: String,
    pub search_query: String,
    pub sort_by: LibrarySort,
    pub is_scanning: bool,
    pub selected_book: Option<i64>,
    pub hovered_book: Option<i64>,
    pub to_read_only: bool,
    pub current_page: usize,
    pub page_size: usize,
    pub db: Option<Database>,
    pub cursor_position: Point,
    pub active_context_menu: Option<ContextMenuState>,
    pub pending_delete: Option<PendingDelete>,
    pub error_message: Option<String>,
    pub window_size: iced::Size,
}

impl Default for Library {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Library {
    pub fn new(db: Option<Database>) -> Self {
        let series_list = if let Some(ref database) = db {
            if !database.is_in_memory() {
                let _ = database.prune_missing_files();
            }
            database.list_series(None).unwrap_or_default()
        } else {
            Vec::new()
        };

        Self {
            books: Vec::new(),
            series_list,
            active_series_detail: None,
            active_resume_target: ResumeTarget::Unavailable,
            detail_back_label: "Back to Library".to_string(),
            search_query: String::new(),
            sort_by: LibrarySort::Recent,
            is_scanning: false,
            selected_book: None,
            hovered_book: None,
            to_read_only: false,
            current_page: 0,
            page_size: 24,
            db,
            cursor_position: Point::ORIGIN,
            active_context_menu: None,
            pending_delete: None,
            error_message: None,
            window_size: iced::Size::new(1320.0, 860.0),
        }
    }

    pub fn with_db(mut self, db: Database) -> Self {
        if !db.is_in_memory() {
            let _ = db.prune_missing_files();
        }
        self.books.clear();
        if let Ok(series) = db.list_series(None) {
            self.series_list = series;
        }
        self.db = Some(db);
        self
    }

    pub fn refresh(&mut self) {
        self.books.clear();
        if let Some(ref db) = self.db {
            if !db.is_in_memory() {
                let _ = db.prune_missing_files();
            }
            if let Ok(series) = db.list_series(None) {
                self.series_list = series;
            }
        }
        if let Some(active_id) = self.active_series_detail {
            if !self.series_list.iter().any(|s| s.series.id == Some(active_id)) {
                self.active_series_detail = None;
            }
        }
        self.refresh_active_resume_target();
    }

    /// Recomputes `active_resume_target` from SQLite progress for the currently opened series detail.
    pub fn refresh_active_resume_target(&mut self) {
        let Some(series_id) = self.active_series_detail else {
            self.active_resume_target = ResumeTarget::Unavailable;
            return;
        };
        let Some(series) = self
            .series_list
            .iter()
            .find(|s| s.series.id == Some(series_id))
        else {
            self.active_resume_target = ResumeTarget::Unavailable;
            return;
        };
        let last_read = self
            .db
            .as_ref()
            .and_then(|db| db.get_last_read_local_chapter(series_id).ok().flatten());
        self.active_resume_target =
            db::resolve_local_resume_target(&series.chapters, last_read.as_ref());
    }

    /// Returns filtered and sorted books based on search query, filter switch, and sort order.
    pub fn filtered_books(&self) -> Vec<&BookMetadata> {
        let mut list: Vec<&BookMetadata> = self
            .books
            .iter()
            .filter(|b| {
                if self.to_read_only && crate::types::is_progress_completed(b.progress_percent) {
                    return false;
                }
                if self.search_query.trim().is_empty() {
                    true
                } else {
                    let q = self.search_query.trim().to_lowercase();
                    b.title.to_lowercase().contains(&q)
                        || b.path.to_string_lossy().to_lowercase().contains(&q)
                }
            })
            .collect();

        match self.sort_by {
            LibrarySort::Recent => list.sort_by_key(|b| std::cmp::Reverse(b.updated_at)),
            LibrarySort::Title => list.sort_by_key(|a| a.title.to_lowercase()),
            LibrarySort::Progress => list.sort_by(|a, b| {
                b.progress_percent
                    .partial_cmp(&a.progress_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            LibrarySort::Format => list.sort_by_key(|b| b.format.as_str()),
        }

        list
    }

    /// Returns filtered and sorted series based on search query, filter switch, and sort order.
    pub fn filtered_series(&self) -> Vec<&SeriesWithChapters> {
        let mut list: Vec<&SeriesWithChapters> = self
            .series_list
            .iter()
            .filter(|s| {
                if self.to_read_only && !s.chapters.is_empty() && s.chapters.iter().all(|c| c.is_read) {
                    return false;
                }
                if self.search_query.trim().is_empty() {
                    true
                } else {
                    let q = self.search_query.trim().to_lowercase();
                    s.series.title.to_lowercase().contains(&q)
                }
            })
            .collect();

        match self.sort_by {
            LibrarySort::Recent => list.sort_by_key(|s| std::cmp::Reverse(s.series.updated_at)),
            LibrarySort::Title => list.sort_by_key(|s| s.series.title.to_lowercase()),
            LibrarySort::Progress => list.sort_by(|a, b| {
                let a_read = a.chapters.iter().filter(|c| c.is_read).count();
                let b_read = b.chapters.iter().filter(|c| c.is_read).count();
                b_read.cmp(&a_read)
            }),
            LibrarySort::Format => {}
        }

        list
    }

    // ========================================================================
    // UPDATE LOGIC
    // ========================================================================

    pub fn update(&mut self, message: LibraryMessage) -> Task<LibraryMessage> {
        match message {
            LibraryMessage::SearchChanged(q) => {
                self.search_query = q;
                self.current_page = 0;
                Task::none()
            }
            LibraryMessage::SortChanged(s) => {
                self.sort_by = s;
                self.current_page = 0;
                Task::none()
            }
            LibraryMessage::ToggleToReadOnly => {
                self.to_read_only = !self.to_read_only;
                self.current_page = 0;
                Task::none()
            }
            LibraryMessage::PrevPage => {
                if self.current_page > 0 {
                    self.current_page -= 1;
                }
                Task::none()
            }
            LibraryMessage::NextPage => {
                let total = self.total_pages();
                if self.current_page + 1 < total {
                    self.current_page += 1;
                }
                Task::none()
            }
            LibraryMessage::GoToPage(p) => {
                let total = self.total_pages();
                if p < total {
                    self.current_page = p;
                }
                Task::none()
            }
            LibraryMessage::BookClicked(id) => {
                self.selected_book = Some(id);
                Task::none()
            }
            LibraryMessage::SeriesSelected(id) => {
                self.active_series_detail = Some(id);
                self.refresh_active_resume_target();
                Task::none()
            }
            LibraryMessage::BackToSeriesGrid => {
                self.active_series_detail = None;
                self.active_resume_target = ResumeTarget::Unavailable;
                self.detail_back_label = "Back to Library".to_string();
                Task::none()
            }
            LibraryMessage::ReadDbChapter(_)
            | LibraryMessage::ResumeOrReadSeries { .. } => {
                // Handled by main application router
                Task::none()
            }
            LibraryMessage::ToggleSeriesFavorite(id) => {
                if let Some(ref db) = self.db {
                    let _ = db.toggle_series_favorite(id);
                    self.refresh();
                }
                Task::none()
            }
            LibraryMessage::CardAction(card_msg) => {
                match card_msg {
                    CardMessage::OpenBook(id) | CardMessage::ReadNow(id) => {
                        self.selected_book = Some(id);
                    }
                    CardMessage::MarkRead(id) => {
                        if let Some(ref db) = self.db {
                            if let Ok(Some(b)) = db.get_book(id) {
                                let total = b.total_pages.max(1);
                                let _ = db.update_progress(id, total, total);
                                self.refresh();
                            }
                        }
                    }
                    CardMessage::ToggleFavorite(id) => {
                        if let Some(ref db) = self.db {
                            let _ = db.toggle_favorite(id);
                            self.refresh();
                        }
                    }
                    CardMessage::OpenDetails(id) => {
                        self.selected_book = Some(id);
                    }
                    _ => {}
                }
                Task::none()
            }
            LibraryMessage::AddFolderClicked => {
                self.is_scanning = true;
                let db_clone = self.db.clone();
                Task::perform(
                    async move {
                        let handle = rfd::AsyncFileDialog::new()
                            .set_title("Select Manga / Comic Folder")
                            .pick_folder()
                            .await;

                        if let Some(folder) = handle {
                            let folder_path = folder.path().to_path_buf();
                            tokio::task::spawn_blocking(move || {
                                scan_and_persist_directory(&folder_path, db_clone)
                            })
                            .await
                            .unwrap_or_default()
                        } else {
                            Vec::new()
                        }
                    },
                    LibraryMessage::DirectoryScanned,
                )
            }
            LibraryMessage::OpenFileClicked => Task::perform(
                async {
                    let handle = rfd::AsyncFileDialog::new()
                        .set_title("Open Manga or Comic Book")
                        .add_filter("Manga & E-Books", &["cbz", "cbr", "rar", "pdf", "epub", "zip"])
                        .pick_file()
                        .await;
                    handle.map(|h| h.path().to_path_buf())
                },
                LibraryMessage::FileSelected,
            ),
            LibraryMessage::FileSelected(Some(path)) => {
                if let Some(format) = BookFormat::from_path(&path) {
                    if !matches!(
                        format,
                        BookFormat::Cbz | BookFormat::Cbr | BookFormat::Pdf | BookFormat::Epub
                    ) {
                        return Task::none();
                    }
                    let meta = BookMetadata::new(path.clone(), format);
                    if let Some(ref db) = self.db {
                        let _ = db.insert_or_update_book(&meta);
                        let (series_title, chapter_num, ch_title) = parse_series_and_chapter(&path);
                        let cover_path = extract_or_find_series_cover(&path, &series_title, None, db);
                        if let Ok(s_id) = db.get_or_create_series(&series_title, None, cover_path.as_deref()) {
                            let db_ch = DbChapter {
                                id: None,
                                series_id: s_id,
                                title: ch_title,
                                chapter_number: chapter_num,
                                file_path: path,
                                page_count: meta.total_pages,
                                current_page: 0,
                                is_read: false,
                            };
                            let _ = db.insert_or_update_chapter(&db_ch);
                            self.active_series_detail = Some(s_id);
                        }
                        self.refresh();
                    }
                }
                Task::none()
            }
            LibraryMessage::FileSelected(None) => Task::none(),
            LibraryMessage::DirectoryScanned(_books) => {
                self.is_scanning = false;
                self.refresh();
                Task::none()
            }
            LibraryMessage::RefreshLibrary => {
                if let Some(ref db) = self.db {
                    let _ = db.prune_missing_files();
                }
                self.refresh();
                Task::none()
            }
            LibraryMessage::FolderSelected(_) => Task::none(),
            LibraryMessage::CursorMoved(point) => {
                self.cursor_position = point;
                Task::none()
            }
            LibraryMessage::OpenContextMenu(target) => {
                self.active_context_menu = Some(ContextMenuState {
                    target,
                    position: self.cursor_position,
                });
                Task::none()
            }
            LibraryMessage::ShowSeriesContextMenu(s_id) => {
                if let Some(series) = self.series_list.iter().find(|s| s.series.id == Some(s_id)) {
                    let folder_path = series.chapters.first().and_then(|c| c.file_path.parent().map(Path::to_path_buf));
                    let target = ContextMenuTarget::Series {
                        series_id: s_id,
                        title: series.series.title.clone(),
                        is_favorite: series.series.is_favorite,
                        folder_path,
                    };
                    self.active_context_menu = Some(ContextMenuState {
                        target,
                        position: self.cursor_position,
                    });
                }
                Task::none()
            }
            LibraryMessage::ShowChapterContextMenu(ch) => {
                let series_title = self.series_list
                    .iter()
                    .find(|s| s.series.id == Some(ch.series_id))
                    .map(|s| s.series.title.clone())
                    .unwrap_or_else(|| "Series".to_string());

                let target = ContextMenuTarget::Chapter {
                    chapter: ch,
                    series_title,
                };
                self.active_context_menu = Some(ContextMenuState {
                    target,
                    position: self.cursor_position,
                });
                Task::none()
            }
            LibraryMessage::DismissContextMenu => {
                self.active_context_menu = None;
                Task::none()
            }
            LibraryMessage::RequestDeleteSeries(s_id) => {
                self.active_context_menu = None;
                if let Some(series) = self.series_list.iter().find(|s| s.series.id == Some(s_id)) {
                    self.pending_delete = Some(PendingDelete::SeriesFromDisk {
                        series_id: s_id,
                        title: series.series.title.clone(),
                    });
                }
                Task::none()
            }
            LibraryMessage::RequestDeleteChapter(ch) => {
                self.active_context_menu = None;
                let ch_title = if ch.chapter_number > 0.0 {
                    format!("Chapter {}", ch.chapter_number)
                } else {
                    ch.title.clone()
                };
                self.pending_delete = Some(PendingDelete::Chapter {
                    chapter_id: ch.id.unwrap_or(0),
                    title: ch_title,
                    file_path: ch.file_path.clone(),
                });
                Task::none()
            }
            LibraryMessage::CancelDelete => {
                self.pending_delete = None;
                Task::none()
            }
            LibraryMessage::DismissError => {
                self.error_message = None;
                Task::none()
            }
            LibraryMessage::ConfirmDelete => {
                if let Some(pending) = self.pending_delete.take() {
                    self.active_context_menu = None;
                    self.selected_book = None;
                    self.hovered_book = None;
                    self.error_message = None;

                    match pending {
                        PendingDelete::SeriesFromDisk { series_id, title } => {
                            // Capture cached cover path from in-memory state first
                            let cached_cover = self
                                .series_list
                                .iter()
                                .find(|s| s.series.id == Some(series_id))
                                .and_then(|s| s.series.cover_path.clone());

                            if let Some(ref db) = self.db {
                                if let Ok(chapters) = db.get_series_chapters(series_id) {
                                    let mut series_dir: Option<PathBuf> = None;
                                    let mut deleted_chapter_ids = Vec::new();
                                    let mut failed_deletions: Vec<(PathBuf, std::io::Error)> =
                                        Vec::new();

                                    for ch in &chapters {
                                        if series_dir.is_none() {
                                            series_dir =
                                                ch.file_path.parent().map(Path::to_path_buf);
                                        }
                                        match remove_file_or_missing(&ch.file_path) {
                                            Ok(()) => {
                                                if let Some(ch_id) = ch.id {
                                                    deleted_chapter_ids.push(ch_id);
                                                }
                                            }
                                            Err(err) => {
                                                failed_deletions
                                                    .push((ch.file_path.clone(), err));
                                            }
                                        }
                                    }

                                    if failed_deletions.is_empty() {
                                        if let Some(dir) = series_dir {
                                            let dir_name = dir
                                                .file_name()
                                                .and_then(|n| n.to_str())
                                                .unwrap_or("");
                                            if !is_generic_root_folder(dir_name)
                                                && dir.exists()
                                                && is_solstice_managed_dir(&dir, db)
                                            {
                                                let has_other_files = std::fs::read_dir(&dir)
                                                    .map(|entries| {
                                                        entries.filter_map(|e| e.ok()).any(|entry| {
                                                            let name = entry
                                                                .file_name()
                                                                .to_string_lossy()
                                                                .to_ascii_lowercase();
                                                            name != "cover.jpg"
                                                                && name != "cover.png"
                                                        })
                                                    })
                                                    .unwrap_or(true);
                                                if !has_other_files {
                                                    let _ =
                                                        std::fs::remove_file(dir.join("cover.jpg"));
                                                    let _ =
                                                        std::fs::remove_file(dir.join("cover.png"));
                                                    let _ = std::fs::remove_dir(&dir);
                                                }
                                            }
                                        }
                                        if let Some(ref cp) = cached_cover {
                                            if cp.starts_with(db.covers_dir()) {
                                                let _ = std::fs::remove_file(cp);
                                            }
                                        }
                                        let _ = std::fs::remove_file(
                                            db.covers_dir().join(format!("{series_id}.png")),
                                        );
                                        let _ = std::fs::remove_file(
                                            db.covers_dir().join(format!("{series_id}.jpg")),
                                        );

                                        self.series_list
                                            .retain(|s| s.series.id != Some(series_id));
                                        if self.active_series_detail == Some(series_id) {
                                            self.active_series_detail = None;
                                        }
                                        let _ = db.remove_series(series_id);
                                    } else {
                                        for ch_id in deleted_chapter_ids {
                                            let _ = db.delete_chapter(ch_id);
                                        }
                                        let first_detail = failed_deletions
                                            .first()
                                            .map(|(p, e)| format!("{}: {}", p.display(), e))
                                            .unwrap_or_default();
                                        self.error_message = Some(format!(
                                            "Could not delete {} file(s) for \"{}\" (kept in library): {}",
                                            failed_deletions.len(),
                                            title,
                                            first_detail
                                        ));
                                    }
                                }
                            } else {
                                self.series_list.retain(|s| s.series.id != Some(series_id));
                                if self.active_series_detail == Some(series_id) {
                                    self.active_series_detail = None;
                                }
                            }
                            self.refresh();
                        }
                        PendingDelete::Chapter {
                            chapter_id,
                            title,
                            file_path,
                        } => {
                            match remove_file_or_missing(&file_path) {
                                Ok(()) => {
                                    for s in &mut self.series_list {
                                        s.chapters.retain(|c| c.id != Some(chapter_id));
                                    }
                                    self.series_list.retain(|s| !s.chapters.is_empty());
                                    self.books.retain(|b| b.path != file_path);

                                    if let Some(ref db) = self.db {
                                        if let Ok(Some(s_id)) = db.delete_chapter(chapter_id) {
                                            if self.active_series_detail == Some(s_id) {
                                                self.active_series_detail = None;
                                            }
                                        }
                                    }
                                    self.refresh();
                                }
                                Err(err) => {
                                    self.error_message = Some(format!(
                                        "Could not delete \"{}\" ({}): {}",
                                        title,
                                        file_path.display(),
                                        err
                                    ));
                                }
                            }
                        }
                    }
                }
                Task::none()
            }
            LibraryMessage::ContextMenuAction(action) => {
                self.active_context_menu = None;
                match action {
                    ContextMenuAction::OpenSeries(s_id) => {
                        self.active_series_detail = Some(s_id);
                        self.refresh_active_resume_target();
                        Task::none()
                    }
                    ContextMenuAction::ToggleFavorite(s_id) => {
                        if let Some(ref db) = self.db {
                            let _ = db.toggle_series_favorite(s_id);
                            self.refresh();
                        }
                        Task::none()
                    }
                    ContextMenuAction::OpenFolderInExplorer(folder_path) => {
                        if folder_path.exists() {
                            #[cfg(target_os = "windows")]
                            {
                                let _ = std::process::Command::new("explorer")
                                    .arg(&folder_path)
                                    .spawn();
                            }
                            #[cfg(target_os = "macos")]
                            {
                                let _ = std::process::Command::new("open")
                                    .arg(&folder_path)
                                    .spawn();
                            }
                            #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
                            {
                                let _ = std::process::Command::new("xdg-open")
                                    .arg(&folder_path)
                                    .spawn();
                            }
                        }
                        Task::none()
                    }
                    ContextMenuAction::RemoveSeriesFromDb(s_id) => {
                        self.series_list.retain(|s| s.series.id != Some(s_id));
                        if self.active_series_detail == Some(s_id) {
                            self.active_series_detail = None;
                        }
                        if let Some(ref db) = self.db {
                            let _ = db.remove_series(s_id);
                            self.refresh();
                        }
                        Task::none()
                    }
                    ContextMenuAction::RequestDeleteSeriesFromDisk { series_id, title } => {
                        self.pending_delete = Some(PendingDelete::SeriesFromDisk { series_id, title });
                        Task::none()
                    }
                    ContextMenuAction::ReadChapter(ch) => {
                        Task::done(LibraryMessage::ReadDbChapter(ch))
                    }
                    ContextMenuAction::ToggleChapterRead { chapter_id, current_read } => {
                        if let Some(ref db) = self.db {
                            let _ = db.mark_chapter_read(chapter_id, !current_read);
                            self.refresh();
                        }
                        Task::none()
                    }
                    ContextMenuAction::RequestDeleteChapter { chapter_id, title, file_path } => {
                        self.pending_delete = Some(PendingDelete::Chapter { chapter_id, title, file_path });
                        Task::none()
                    }
                }
            }
        }
    }

    fn total_pages(&self) -> usize {
        let total_items = self.filtered_series().len();
        if total_items == 0 {
            1
        } else {
            total_items.div_ceil(self.page_size)
        }
    }

    // ========================================================================
    // VIEW RENDERING
    // ========================================================================

    pub fn view(&self) -> Element<'_, LibraryMessage> {
        let content_view = if let Some(series_id) = self.active_series_detail {
            if let Some(series) = self.series_list.iter().find(|s| s.series.id == Some(series_id)) {
                self.render_series_detail_view(series)
            } else {
                self.render_grid_view()
            }
        } else {
            self.render_grid_view()
        };

        let base_view: Element<'_, LibraryMessage> = if let Some(ref msg) = self.error_message {
            let banner = container(
                row![
                    icons::icon_info_colored(15.0, theme::from_hex(0xFCA5A5)),
                    text(msg.as_str())
                        .size(12)
                        .color(theme::from_hex(0xFEE2E2)),
                    Space::with_width(Length::Fill),
                    button(text("Dismiss").size(12))
                        .style(theme::danger_button)
                        .padding([4, 10])
                        .on_press(LibraryMessage::DismissError),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([8, 14])
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::from_hex_alpha(0xEF4444, 0.18))),
                border: Border {
                    color: theme::from_hex_alpha(0xEF4444, 0.55),
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                },
                text_color: Some(theme::TEXT_PRIMARY),
                shadow: iced::Shadow::default(),
            });

            container(
                column![
                    container(banner).padding(iced::Padding {
                        top: 10.0,
                        bottom: 0.0,
                        left: 16.0,
                        right: 16.0,
                    }),
                    container(content_view)
                        .width(Length::Fill)
                        .height(Length::Fill),
                ]
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::deep_container)
            .into()
        } else {
            content_view
        };

        let mut layers = vec![base_view];

        if let Some(ref context_menu) = self.active_context_menu {
            let viewport_size = iced::Size::new(
                (self.window_size.width - crate::ui::shell::SHELL_RAIL_WIDTH).max(400.0),
                (self.window_size.height - crate::ui::shell::SHELL_TOP_BAR_HEIGHT).max(300.0),
            );
            layers.push(view_context_menu_overlay(
                context_menu,
                viewport_size,
                LibraryMessage::ContextMenuAction,
                LibraryMessage::DismissContextMenu,
            ));
        }

        if let Some(ref pending) = self.pending_delete {
            let (title, message) = match pending {
                PendingDelete::SeriesFromDisk { title, .. } => (
                    "Delete Series from Disk?",
                    format!(
                        "Are you sure you want to permanently delete \"{}\" and all its downloaded chapters from disk? This cannot be undone.",
                        title
                    ),
                ),
                PendingDelete::Chapter { title, .. } => (
                    "Delete Chapter?",
                    format!(
                        "Are you sure you want to permanently delete \"{}\" from disk? This cannot be undone.",
                        title
                    ),
                ),
            };

            layers.push(view_delete_confirmation_modal(
                title,
                message,
                LibraryMessage::ConfirmDelete,
                LibraryMessage::CancelDelete,
            ));
        }

        stack(layers).into()
    }

    /// Renders the main library poster grid view strictly from grouped `series` rows.
    fn render_grid_view(&self) -> Element<'_, LibraryMessage> {
        let stats_bar = self.render_floating_stats_bar();
        let total_pages = self.total_pages();

        let filtered = self.filtered_series();
        let content: Element<'_, LibraryMessage> = if filtered.is_empty() {
            render_empty_state(!self.search_query.trim().is_empty(), &self.search_query)
        } else {
            let start = self.current_page * self.page_size;
            let page_items = filtered
                .into_iter()
                .skip(start)
                .take(self.page_size);

            let mut grid = row![].spacing(12);
            for series in page_items {
                let s_id = series.series.id.unwrap_or(0);
                let is_hovered = self.hovered_book == Some(s_id);
                let card = manga_card::view_series_card_with_delete(
                    series,
                    is_hovered,
                    LibraryMessage::SeriesSelected(s_id),
                    Some(LibraryMessage::RequestDeleteSeries(s_id)),
                );
                let interactive_card = mouse_area(card)
                    .on_right_press(LibraryMessage::ShowSeriesContextMenu(s_id));
                grid = grid.push(interactive_card);
            }

            container(grid.wrap())
                .width(Length::Fill)
                .padding([12, 16])
                .into()
        };

        let pagination_bar = self.render_pagination_bar(total_pages);

        let mut body = column![
            Space::with_height(Length::Fixed(8.0)),
            container(stats_bar).center_x(Length::Fill),
            Space::with_height(Length::Fixed(8.0)),
        ];

        if self.is_scanning {
            let scanning_banner = container(
                row![
                    icons::icon_sparkles(15.0),
                    text("Scanning and indexing local library...")
                        .size(13)
                        .color(theme::TEXT_PRIMARY),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .style(theme::surface_container)
            .padding([8, 16]);

            body = body.push(container(scanning_banner).center_x(Length::Fill));
        }

        body = body.push(
            scrollable(content)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::celestial_scrollable),
        );

        if total_pages > 1 {
            body = body.push(
                container(pagination_bar)
                    .center_x(Length::Fill)
                    .padding([8, 16]),
            );
        }

        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::deep_container)
            .into()
    }

    /// Renders detailed view for a single series and its chapter list
    fn render_series_detail_view<'a>(&'a self, series: &'a SeriesWithChapters) -> Element<'a, LibraryMessage> {
        let back_btn = button(
            row![
                icons::icon_arrow_left_colored(14.0, theme::ICON_LAVENDER),
                text(self.detail_back_label.as_str())
                    .size(12)
                    .color(theme::TEXT_PRIMARY),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .style(theme::ghost_button)
        .padding([6, 12])
        .on_press(LibraryMessage::BackToSeriesGrid);

        let cover_view: Element<'a, LibraryMessage> = if let Some(ref path) = series.series.cover_path {
            ClippedImage::new(iced::widget::image::Handle::from_path(path))
                .content_fit(ContentFit::Cover)
                .width(Length::Fixed(140.0))
                .height(Length::Fixed(210.0))
                .into()
        } else {
            container(
                column![
                    icons::icon_sparkles_colored(32.0, theme::ICON_INACTIVE),
                    Space::with_height(Length::Fixed(6.0)),
                    text("Series").size(12).color(theme::TEXT_MUTED),
                ]
                .align_x(Alignment::Center),
            )
            .width(Length::Fixed(140.0))
            .height(Length::Fixed(210.0))
            .center_x(Length::Fixed(140.0))
            .center_y(Length::Fixed(210.0))
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::BG_CARD)),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_CARD),
                },
                text_color: Some(theme::TEXT_MUTED),
                shadow: iced::Shadow::default(),
            })
            .into()
        };

        let cover_box = container(cover_view)
            .style(|_t| container::Style {
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_CARD),
                },
                ..container::Style::default()
            });

        let s_id = series.series.id.unwrap_or(0);
        let resume_target = if self.active_series_detail == series.series.id
            && (!matches!(self.active_resume_target, ResumeTarget::Unavailable)
                || series.chapters.is_empty())
        {
            self.active_resume_target.clone()
        } else {
            db::resolve_local_resume_target(&series.chapters, None)
        };

        let read_resume_btn = if let Some((chapter_index, start_page)) = resume_target.target() {
            button(
                row![
                    icons::icon_play_colored(13.0, iced::Color::WHITE),
                    text(resume_target.label().to_string())
                        .size(12)
                        .color(iced::Color::WHITE),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .style(theme::primary_button)
            .padding([7, 16])
            .on_press(LibraryMessage::ResumeOrReadSeries {
                series_id: s_id,
                chapter_index,
                start_page,
            })
        } else {
            button(
                row![
                    icons::icon_play_colored(13.0, theme::TEXT_MUTED),
                    text(resume_target.label().to_string())
                        .size(12)
                        .color(theme::TEXT_MUTED),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .style(theme::celestial_button)
            .padding([7, 16])
        };

        let fav_btn = button(
            row![
                icons::icon_heart_colored(
                    14.0,
                    if series.series.is_favorite {
                        theme::ACCENT_LAVENDER
                    } else {
                        theme::ICON_INACTIVE
                    },
                ),
                text(if series.series.is_favorite {
                    "Favorited"
                } else {
                    "Favorite"
                })
                .size(12)
                .color(theme::TEXT_PRIMARY),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .style(if series.series.is_favorite {
            theme::active_tab_button
        } else {
            theme::ghost_button
        })
        .padding([7, 14])
        .on_press(LibraryMessage::ToggleSeriesFavorite(s_id));

        let chapter_count_badge = container(
            text(format!("{} Chapters", series.chapters.len()))
                .size(11)
                .color(iced::Color::WHITE),
        )
        .padding([3, 8])
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::ACCENT_PURPLE)),
            border: Border {
                color: theme::BORDER_VIOLET_BRIGHT,
                width: 1.0,
                radius: iced::border::Radius::from(theme::RADIUS_BADGE),
            },
            text_color: Some(iced::Color::WHITE),
            shadow: iced::Shadow::default(),
        });

        let hero_details = column![
            text(&series.series.title)
                .size(22)
                .color(theme::TEXT_PRIMARY),
            chapter_count_badge,
            Space::with_height(Length::Fixed(2.0)),
            row![read_resume_btn, fav_btn]
                .spacing(10)
                .align_y(Alignment::Center),
        ]
        .spacing(8);

        let hero_card = container(
            row![cover_box, Space::with_width(Length::Fixed(20.0)), hero_details,]
                .align_y(Alignment::Center)
                .width(Length::Fill),
        )
        .padding(16)
        .style(theme::card_container);

        let mut chapters_col = column![
            text("Downloaded Chapters")
                .size(16)
                .color(theme::TEXT_PRIMARY),
            Space::with_height(Length::Fixed(8.0)),
        ]
        .spacing(6);

        if series.chapters.is_empty() {
            chapters_col = chapters_col.push(
                container(
                    text("No downloaded chapters in this series yet")
                        .size(13)
                        .color(theme::TEXT_MUTED),
                )
                .padding(20)
                .center_x(Length::Fill),
            );
        } else {
            for (idx, ch) in series.chapters.iter().enumerate() {
                let status_label = if ch.is_read {
                    text("Completed").size(11).color(theme::ACCENT_LAVENDER)
                } else if ch.current_page > 0 {
                    text(format!("Page {} / {}", ch.current_page + 1, ch.page_count))
                        .size(11)
                        .color(theme::TEXT_MUTED)
                } else {
                    text(format!("{} pages", ch.page_count))
                        .size(11)
                        .color(theme::TEXT_MUTED)
                };

                let ch_label = if ch.chapter_number > 0.0 {
                    format!("Chapter {}", ch.chapter_number)
                } else {
                    ch.title.clone()
                };

                let is_resume_row = resume_target.target_chapter_index() == Some(idx)
                    && resume_target.is_resume();
                let row_border = if is_resume_row {
                    theme::BORDER_ACTIVE
                } else {
                    theme::BORDER_SUBTLE
                };

                let ch_row = container(
                    row![
                        icons::icon_file_colored(14.0, theme::TEXT_MUTED),
                        column![
                            text(ch_label).size(13).color(theme::TEXT_PRIMARY),
                            if !ch.title.is_empty() && ch.chapter_number > 0.0 {
                                text(&ch.title).size(11).color(theme::TEXT_MUTED)
                            } else {
                                text("").size(0)
                            },
                        ]
                        .spacing(2),
                        Space::with_width(Length::Fill),
                        status_label,
                        Space::with_width(Length::Fixed(16.0)),
                        button(
                            row![
                                icons::icon_book_colored(13.0, iced::Color::WHITE),
                                text("Read").size(12).color(iced::Color::WHITE),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        )
                        .style(theme::primary_button)
                        .padding([6, 14])
                        .on_press(LibraryMessage::ReadDbChapter(ch.clone())),
                        Space::with_width(Length::Fixed(8.0)),
                        button(icons::icon_trash_2_colored(13.0, theme::ACCENT_DANGER))
                            .style(theme::ghost_button)
                            .padding([6, 8])
                            .on_press(LibraryMessage::RequestDeleteChapter(ch.clone())),
                    ]
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
                )
                .padding([10, 14])
                .style(move |_t| container::Style {
                    background: Some(Background::Color(theme::BG_CARD)),
                    border: Border {
                        color: row_border,
                        width: 1.0,
                        radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                    },
                    text_color: Some(theme::TEXT_PRIMARY),
                    shadow: iced::Shadow::default(),
                });

                let interactive_ch_row = mouse_area(ch_row)
                    .on_right_press(LibraryMessage::ShowChapterContextMenu(ch.clone()));

                chapters_col = chapters_col.push(interactive_ch_row);
            }
        }

        let body = column![
            back_btn,
            Space::with_height(Length::Fixed(8.0)),
            hero_card,
            Space::with_height(Length::Fixed(16.0)),
            chapters_col,
        ]
        .spacing(8)
        .padding([12, 24]);

        container(
            scrollable(body)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::celestial_scrollable),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::deep_container)
        .into()
    }

    /// Floating Centered Top Stats/Filter Bar
    fn render_floating_stats_bar(&self) -> Element<'_, LibraryMessage> {
        let total_count = self.series_list.len();
        let favorites_count = self.series_list.iter().filter(|s| s.series.is_favorite).count();
        let total_chapters: usize = self.series_list.iter().map(|s| s.chapters.len()).sum();

        let search_input = text_input("Search library...", &self.search_query)
            .on_input(LibraryMessage::SearchChanged)
            .style(theme::celestial_input)
            .width(Length::Fixed(200.0))
            .padding([4, 8]);

        let bar_content = row![
            icons::icon_library_colored(15.0, theme::ICON_LAVENDER),
            text(format!("{} Titles", total_count))
                .size(12)
                .color(theme::TEXT_PRIMARY),
            text("•").size(12).color(theme::BORDER_SUBTLE),
            icons::icon_heart_colored(13.0, theme::ACCENT_LAVENDER),
            text(format!("{} Favorites", favorites_count))
                .size(12)
                .color(theme::ACCENT_LAVENDER),
            text("•").size(12).color(theme::BORDER_SUBTLE),
            icons::icon_book_colored(13.0, theme::TEXT_MUTED),
            text(format!("{} Chapters", total_chapters))
                .size(12)
                .color(theme::TEXT_MUTED),
            Space::with_width(Length::Fixed(12.0)),
            search_input,
            Space::with_width(Length::Fixed(8.0)),
            button(
                row![
                    icons::icon_check_colored(12.0, if self.to_read_only { iced::Color::WHITE } else { theme::ICON_INACTIVE }),
                    text(if self.to_read_only { "To Read: ON" } else { "To Read" })
                        .size(11)
                        .color(if self.to_read_only { iced::Color::WHITE } else { theme::TEXT_SECONDARY }),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .style(if self.to_read_only {
                theme::active_tab_button
            } else {
                theme::ghost_button
            })
            .padding(iced::Padding {
                top: 4.0,
                bottom: 4.0,
                left: 8.0,
                right: 8.0,
            })
            .on_press(LibraryMessage::ToggleToReadOnly),
            button(icons::icon_refresh_colored(14.0, theme::ICON_INACTIVE))
                .style(theme::ghost_button)
                .padding(4)
                .on_press(LibraryMessage::RefreshLibrary),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        container(bar_content)
            .padding(iced::Padding {
                top: 6.0,
                bottom: 6.0,
                left: 14.0,
                right: 14.0,
            })
            .style(theme::stats_filter_bar_container)
            .into()
    }

    /// Floating Bottom Pagination Bar
    fn render_pagination_bar(&self, total_pages: usize) -> Element<'_, LibraryMessage> {
        let prev_btn = button(
            row![
                icons::icon_chevron_left(13.0),
                text("Previous").size(11),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .style(theme::celestial_button)
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 10.0,
            right: 10.0,
        });

        let prev_btn = if self.current_page > 0 {
            prev_btn.on_press(LibraryMessage::PrevPage)
        } else {
            prev_btn
        };

        let next_btn = button(
            row![
                text("Next").size(11),
                icons::icon_chevron_right(13.0),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .style(theme::celestial_button)
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 10.0,
            right: 10.0,
        });

        let next_btn = if self.current_page + 1 < total_pages {
            next_btn.on_press(LibraryMessage::NextPage)
        } else {
            next_btn
        };

        let page_info = text(format!(
            "Page {} of {}",
            self.current_page + 1,
            total_pages
        ))
        .size(12)
        .color(theme::TEXT_SECONDARY);

        let bar = row![prev_btn, page_info, next_btn]
            .spacing(12)
            .align_y(Alignment::Center);

        container(bar)
            .padding(iced::Padding {
                top: 4.0,
                bottom: 4.0,
                left: 12.0,
                right: 12.0,
            })
            .style(theme::stats_filter_bar_container)
            .into()
    }
}

/// Renders empty state when no books exist or search matches nothing
fn render_empty_state<'a>(is_search: bool, query: &str) -> Element<'a, LibraryMessage> {
    let (icon, headline, sub) = if is_search {
        (
            icons::icon_search(36.0),
            format!("No titles match \"{}\"", query),
            "Check spelling or try a different keyword".to_string(),
        )
    } else {
        (
            icons::icon_sparkles(40.0),
            "Your Solstice Library is Empty".to_string(),
            "Add a folder of manga or comic files (.cbz, .cbr, .rar, .pdf, .epub) to begin".to_string(),
        )
    };

    let card = column![
        icon,
        Space::with_height(Length::Fixed(8.0)),
        text(headline)
            .size(16)
            .color(theme::TEXT_PRIMARY),
        Space::with_height(Length::Fixed(4.0)),
        text(sub)
            .size(12)
            .color(theme::TEXT_MUTED),
        Space::with_height(Length::Fixed(16.0)),
        row![
            button(
                row![
                    icons::icon_folder_colored(14.0, iced::Color::WHITE),
                    text("Add Folder").size(12).color(iced::Color::WHITE),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .style(theme::primary_button)
            .padding([8, 16])
            .on_press(LibraryMessage::AddFolderClicked),
            button(
                row![
                    icons::icon_book_colored(14.0, theme::ICON_INACTIVE),
                    text("Open File").size(12),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .style(theme::celestial_button)
            .padding([8, 16])
            .on_press(LibraryMessage::OpenFileClicked),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(6)
    .align_x(Alignment::Center);

    container(card)
        .center_x(Length::Fill)
        .padding([60, 20])
        .into()
}

fn is_generic_root_folder(folder_name: &str) -> bool {
    matches!(
        folder_name.trim().to_ascii_lowercase().as_str(),
        "" | "downloads" | "solstice" | "manga" | "comics" | "books" | "library" | "novels"
    )
}

fn normalize_path_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn is_strictly_inside(dir: &Path, root: &Path) -> bool {
    if let (Ok(dir_canon), Ok(root_canon)) = (std::fs::canonicalize(dir), std::fs::canonicalize(root)) {
        return dir_canon != root_canon && dir_canon.starts_with(&root_canon);
    }
    let dir_norm = normalize_path_lexical(dir);
    let root_norm = normalize_path_lexical(root);
    dir_norm != root_norm && dir_norm.starts_with(&root_norm)
}

/// Returns `true` only if `dir` is strictly inside a Solstice-managed directory
/// (configured `download_dir`, default Solstice `downloads` directory, or `db.covers_dir()` / app data dir).
/// Prevents deleting `cover.jpg`/`cover.png` or folders in arbitrary user-imported directories.
pub fn is_solstice_managed_dir(dir: &Path, db: &Database) -> bool {
    let mut managed_roots: Vec<PathBuf> = Vec::new();

    if let Ok(Some(dl_dir)) = db.get_setting("download_dir") {
        let trimmed = dl_dir.trim();
        if !trimmed.is_empty() {
            managed_roots.push(PathBuf::from(trimmed));
        }
    }

    if let Some(proj_dirs) = directories::ProjectDirs::from("com", "solstice", "solstice") {
        managed_roots.push(proj_dirs.data_dir().join("downloads"));
    }

    let covers_dir = db.covers_dir();
    managed_roots.push(covers_dir.to_path_buf());
    if !db.is_in_memory() {
        if let Some(parent) = covers_dir.parent() {
            if parent != std::env::temp_dir().as_path() {
                managed_roots.push(parent.to_path_buf());
            }
        }
    }

    managed_roots.iter().any(|root| is_strictly_inside(dir, root))
}

fn parse_number_prefix(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    let num_str: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if num_str.is_empty() {
        return None;
    }
    num_str.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn parse_leading_chapter_number(s: &str) -> Option<f64> {
    let bytes = s.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return None;
    }

    let mut end = 0;
    let mut seen_dot = false;
    while end < bytes.len() {
        let b = bytes[end];
        if b.is_ascii_digit() {
            end += 1;
        } else if b == b'.'
            && !seen_dot
            && end + 1 < bytes.len()
            && bytes[end + 1].is_ascii_digit()
        {
            seen_dot = true;
            end += 1;
        } else {
            break;
        }
    }

    let rest = &s[end..];
    let valid_boundary = match rest.chars().next() {
        None => true,
        Some(c) => c.is_whitespace() || matches!(c, '-' | '_' | '.'),
    };
    if !valid_boundary {
        return None;
    }

    s[..end].parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Helper to extract normalized series name, chapter number, and chapter stem from a file path.
pub fn parse_series_and_chapter(file_path: &Path) -> (String, f64, String) {
    parse_series_and_chapter_in_root(file_path, None)
}

/// Extracts normalized series name and chapter number, treating `root_dir` as a library container
/// rather than a series folder when files live directly inside `root_dir`.
pub fn parse_series_and_chapter_in_root(file_path: &Path, root_dir: Option<&Path>) -> (String, f64, String) {
    let parent_dir = file_path.parent();
    let parent_name = parent_dir
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .trim();

    let stem = file_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();

    let stem_lower = stem.to_lowercase();
    let mut chapter_num: Option<f64> = None;

    if let Some(pos) = stem_lower.find("ch.") {
        chapter_num = parse_number_prefix(&stem_lower[pos + 3..]);
    }
    if chapter_num.is_none() {
        if let Some(pos) = stem_lower.find("chapter") {
            chapter_num = parse_number_prefix(&stem_lower[pos + 7..]);
        }
    }
    if chapter_num.is_none() {
        if let Some(pos) = stem_lower.find("vol.") {
            chapter_num = parse_number_prefix(&stem_lower[pos + 4..]);
        }
    }
    if chapter_num.is_none() {
        if let Some(pos) = stem_lower.rfind(" - ") {
            chapter_num = parse_number_prefix(&stem_lower[pos + 3..]);
        }
    }
    if chapter_num.is_none() {
        chapter_num = parse_leading_chapter_number(stem);
    }
    if chapter_num.is_none() {
        if let Some((_, tail)) = stem.rsplit_once(char::is_whitespace) {
            let tail = tail.trim();
            if tail.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                chapter_num = tail.parse::<f64>().ok().filter(|n| n.is_finite());
            }
        }
    }

    let chapter_num = chapter_num.unwrap_or(1.0);

    let is_at_scan_root = root_dir.is_some_and(|r| parent_dir == Some(r));
    let normalized_stem = crate::db::normalize_series_title(stem);

    // If the file sits directly in a library root or generic folder, prefer normalized filename
    let raw_series = if !is_at_scan_root && !is_generic_root_folder(parent_name) {
        parent_name.to_string()
    } else if !normalized_stem.is_empty() {
        normalized_stem
    } else {
        stem.to_string()
    };

    let series_name = crate::db::normalize_series_title(&raw_series);
    let final_series = if series_name.trim().is_empty() {
        stem.to_string()
    } else {
        series_name
    };

    (final_series, chapter_num, stem.to_string())
}

/// Finds a per-series folder cover (`cover.jpg`/`cover.png`) or extracts page 1 into deterministic cache.
fn extract_or_find_series_cover(
    book_path: &Path,
    series_title: &str,
    root_dir: Option<&Path>,
    database: &Database,
) -> Option<PathBuf> {
    if let Some(parent) = book_path.parent() {
        let parent_name = parent.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let is_at_root = root_dir.is_some_and(|r| r == parent);
        if !is_at_root && !is_generic_root_folder(parent_name) {
            let jpg = parent.join("cover.jpg");
            let png = parent.join("cover.png");
            if jpg.exists() {
                return Some(jpg);
            } else if png.exists() {
                return Some(png);
            }
        }
    }

    if let Ok((container, _)) = formats::open_book(book_path) {
        if let Ok(Some(bytes)) = container.load_cover_bytes() {
            if let Ok(cover_path) = database.save_series_cover(series_title, None, &bytes) {
                return Some(cover_path);
            }
        }
    }
    None
}

/// Removes a file from disk, treating `ErrorKind::NotFound` as already removed.
fn remove_file_or_missing(path: &Path) -> Result<(), std::io::Error> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[allow(dead_code)]
fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect()
}

/// Recursively scans directory for comic/manga archives
pub fn scan_directory(dir: &Path) -> Vec<BookMetadata> {
    let mut found = Vec::new();
    for entry in walkdir::WalkDir::new(dir).follow_links(true).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() {
            let path = entry.into_path();
            if let Some(format) = BookFormat::from_path(&path) {
                if matches!(
                    format,
                    BookFormat::Cbz | BookFormat::Cbr | BookFormat::Pdf | BookFormat::Epub
                ) {
                    found.push(BookMetadata::new(path, format));
                }
            }
        }
    }
    found
}

/// Scans directory, prunes stale missing records, and persists grouped series/chapters into SQLite.
pub fn scan_and_persist_directory(dir: &Path, db: Option<Database>) -> Vec<BookMetadata> {
    let mut scanned = scan_directory(dir);
    if let Some(ref database) = db {
        let _ = database.prune_missing_files();

        for book in &mut scanned {
            if let Ok(id) = database.insert_or_update_book(book) {
                book.id = Some(id);
            }

            // Group into canonical normalized series and chapters
            let (series_title, chapter_num, ch_title) =
                parse_series_and_chapter_in_root(&book.path, Some(dir));

            let cover_path =
                extract_or_find_series_cover(&book.path, &series_title, Some(dir), database);

            if let Ok(s_id) = database.get_or_create_series(&series_title, None, cover_path.as_deref()) {
                let db_ch = DbChapter {
                    id: None,
                    series_id: s_id,
                    title: ch_title,
                    chapter_number: chapter_num,
                    file_path: book.path.clone(),
                    page_count: book.total_pages,
                    current_page: book.last_page,
                    is_read: crate::types::is_progress_completed(book.progress_percent),
                };
                let _ = database.insert_or_update_chapter(&db_ch);
            }
        }
    }
    scanned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_local_filenames_parse_distinct_chapters() {
        let root = Path::new("library");
        let cases = [
            ("library/Berserk/01.cbz", 1.0),
            ("library/Berserk/02.cbz", 2.0),
            ("library/Berserk/01 - Prologue.cbz", 1.0),
            ("library/Berserk/02_chapter.cbz", 2.0),
            ("library/Berserk/02_Extra.cbz", 2.0),
            ("library/Berserk/03.5 - Extra.cbz", 3.5),
            ("library/Berserk/04-Interlude.cbz", 4.0),
            ("library/Berserk/05. Side Story.cbz", 5.0),
            ("library/20th Century Boys/20th Century Boys.cbz", 1.0),
            ("library/20th Century Boys/20th Century Boys - 07.cbz", 7.0),
        ];

        for (path_str, expected) in cases {
            let (_, ch_num, _) = parse_series_and_chapter_in_root(Path::new(path_str), Some(root));
            assert!(
                (ch_num - expected).abs() < f64::EPSILON,
                "expected chapter {expected} for {path_str}, got {ch_num}"
            );
        }
    }

    #[test]
    fn solstice_managed_dir_guards_user_folders() {
        let managed_tmp = tempfile::tempdir().expect("managed tempdir");
        let user_tmp = tempfile::tempdir().expect("user tempdir");

        let managed_series = managed_tmp.path().join("MyDownloadedSeries");
        let user_series = user_tmp.path().join("UserOwnedSeries");
        std::fs::create_dir_all(&managed_series).expect("create managed series dir");
        std::fs::create_dir_all(&user_series).expect("create user series dir");

        let db = Database::open_in_memory().expect("in-memory db");
        db.set_setting("download_dir", &managed_tmp.path().to_string_lossy())
            .expect("set download_dir");

        assert!(is_solstice_managed_dir(&managed_series, &db));
        assert!(!is_solstice_managed_dir(managed_tmp.path(), &db));
        assert!(!is_solstice_managed_dir(&user_series, &db));
    }

    #[test]
    fn to_read_only_filter_uses_0_to_100_progress_scale() {
        let mut library = Library::new(None);
        library.to_read_only = true;

        let mut half_read = BookMetadata::new(PathBuf::from("half.cbz"), BookFormat::Cbz);
        half_read.title = "Half Read".to_string();
        half_read.progress_percent = 50.0;

        let mut almost_done = BookMetadata::new(PathBuf::from("almost.cbz"), BookFormat::Cbz);
        almost_done.title = "Almost Done".to_string();
        almost_done.progress_percent = 99.9;

        let mut completed = BookMetadata::new(PathBuf::from("done.cbz"), BookFormat::Cbz);
        completed.title = "Completed".to_string();
        completed.progress_percent = 100.0;

        library.books = vec![half_read, almost_done, completed];

        let filtered_titles: Vec<&str> = library
            .filtered_books()
            .into_iter()
            .map(|b| b.title.as_str())
            .collect();
        assert!(filtered_titles.contains(&"Half Read"));
        assert!(filtered_titles.contains(&"Almost Done"));
        assert!(!filtered_titles.contains(&"Completed"));
    }

    #[test]
    fn context_menu_open_series_refreshes_active_resume_target() {
        let db = Database::open_in_memory().expect("in-memory db");
        let series_id = db
            .get_or_create_series("Test Series", None, None)
            .expect("create series");
        let ch1_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id,
                title: "Chapter 1".to_string(),
                chapter_number: 1.0,
                file_path: PathBuf::from("test_series/ch1.cbz"),
                page_count: 20,
                current_page: 0,
                is_read: false,
            })
            .expect("insert ch1");
        db.update_chapter_progress(ch1_id, 5, 20)
            .expect("update progress");

        let mut library = Library::new(Some(db));
        assert!(matches!(
            library.active_resume_target,
            ResumeTarget::Unavailable
        ));

        let _ = library.update(LibraryMessage::ContextMenuAction(
            ContextMenuAction::OpenSeries(series_id),
        ));

        assert_eq!(library.active_series_detail, Some(series_id));
        assert!(library.active_resume_target.is_resume());
        assert_eq!(library.active_resume_target.target(), Some((0, 5)));
    }

    #[test]
    fn confirm_delete_chapter_preserves_db_record_when_file_removal_fails_and_allows_missing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        // A directory path reliably fails std::fs::remove_file with a non-NotFound error across platforms
        let unremovable_path = tmp.path().join("locked_or_dir");
        std::fs::create_dir_all(&unremovable_path).expect("create dir");
        let missing_path = tmp.path().join("already_missing.cbz");

        let db = Database::open_in_memory().expect("in-memory db");
        let series_id = db
            .get_or_create_series("Delete Test", None, None)
            .expect("create series");
        let locked_ch_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id,
                title: "Locked Ch".to_string(),
                chapter_number: 1.0,
                file_path: unremovable_path.clone(),
                page_count: 10,
                current_page: 0,
                is_read: false,
            })
            .expect("insert locked chapter");
        let missing_ch_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id,
                title: "Missing Ch".to_string(),
                chapter_number: 2.0,
                file_path: missing_path.clone(),
                page_count: 10,
                current_page: 0,
                is_read: false,
            })
            .expect("insert missing chapter");

        let mut library = Library::new(Some(db.clone()));

        // Failed file deletion must keep DB record and surface error
        library.pending_delete = Some(PendingDelete::Chapter {
            chapter_id: locked_ch_id,
            title: "Chapter 1".to_string(),
            file_path: unremovable_path,
        });
        let _ = library.update(LibraryMessage::ConfirmDelete);

        assert!(library.error_message.is_some());
        let chapters_after_fail = db.get_series_chapters(series_id).expect("list chapters");
        assert_eq!(chapters_after_fail.len(), 2);
        assert!(chapters_after_fail.iter().any(|c| c.id == Some(locked_ch_id)));

        // Already-missing file (NotFound) should cleanly remove the DB record and clear error
        library.pending_delete = Some(PendingDelete::Chapter {
            chapter_id: missing_ch_id,
            title: "Chapter 2".to_string(),
            file_path: missing_path,
        });
        let _ = library.update(LibraryMessage::ConfirmDelete);

        assert!(library.error_message.is_none());
        let chapters_after_missing = db.get_series_chapters(series_id).expect("list chapters");
        assert_eq!(chapters_after_missing.len(), 1);
        assert_eq!(chapters_after_missing[0].id, Some(locked_ch_id));
    }

    #[test]
    fn confirm_delete_series_keeps_failed_chapter_and_series_in_db() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let deletable_file = tmp.path().join("ch1.cbz");
        std::fs::write(&deletable_file, b"dummy").expect("write ch1");
        let unremovable_path = tmp.path().join("ch2_dir");
        std::fs::create_dir_all(&unremovable_path).expect("create ch2 dir");

        let db = Database::open_in_memory().expect("in-memory db");
        let series_id = db
            .get_or_create_series("Partial Delete Series", None, None)
            .expect("create series");
        let ch1_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id,
                title: "Chapter 1".to_string(),
                chapter_number: 1.0,
                file_path: deletable_file.clone(),
                page_count: 10,
                current_page: 0,
                is_read: false,
            })
            .expect("insert ch1");
        let ch2_id = db
            .insert_or_update_chapter(&DbChapter {
                id: None,
                series_id,
                title: "Chapter 2".to_string(),
                chapter_number: 2.0,
                file_path: unremovable_path,
                page_count: 10,
                current_page: 0,
                is_read: false,
            })
            .expect("insert ch2");

        let mut library = Library::new(Some(db.clone()));
        library.pending_delete = Some(PendingDelete::SeriesFromDisk {
            series_id,
            title: "Partial Delete Series".to_string(),
        });
        let _ = library.update(LibraryMessage::ConfirmDelete);

        assert!(!deletable_file.exists(), "ch1 file should be deleted");
        assert!(library.error_message.is_some());

        let remaining = db.get_series_chapters(series_id).expect("remaining chapters");
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, Some(ch2_id));
        assert!(!remaining.iter().any(|c| c.id == Some(ch1_id)));
        assert!(db.get_series_by_id(series_id).expect("series query").is_some());
    }

    #[test]
    fn scan_directory_discovers_cbz_cbr_rar_pdf_epub_and_ignores_txt() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let files = [
            "a.cbz",
            "b.cbr",
            "c.rar",
            "d.pdf",
            "e.epub",
            "notes.txt",
        ];
        for name in &files {
            std::fs::write(tmp.path().join(name), b"test").expect("write sample file");
        }

        let scanned = scan_directory(tmp.path());
        let mut names: Vec<String> = scanned
            .iter()
            .filter_map(|b| b.path.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()))
            .collect();
        names.sort();

        assert_eq!(names, vec!["a.cbz", "b.cbr", "c.rar", "d.pdf", "e.epub"]);
    }
}
