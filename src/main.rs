#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub use solstice::db;
pub use solstice::downloader;
pub use solstice::formats;
pub use solstice::pipeline;
pub use solstice::sources;
pub use solstice::types;
pub use solstice::ui;

use std::path::PathBuf;
use std::sync::Arc;
use iced::event::{self, Event};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key};
use iced::window::{self, Mode};
use iced::{Element, Subscription, Task, Theme};

use db::Database;
use downloader::Downloader;
use formats::BookContainer;
use pipeline::PagePipeline;
use sources::mangadex::MangaDexProvider;
use sources::SourceRegistry;
use types::{BookFormat, BookMetadata, MangaDetail, MangaItem, NavTab, PageData, ReadingDirection, SpreadMode};
use ui::browse::{BrowseCategory, BrowseMessage, BrowseView};
use ui::components::manga_card::CardMessage;
use ui::detail::{DetailMessage, DetailView};
use ui::downloads::{DownloadsMessage, DownloadsView};
use ui::epub::{EpubMessage, EpubReader};
use ui::favorites::{FavoritesMessage, FavoritesView};
use ui::library::{Library, LibraryMessage};
use ui::manga::{MangaMessage, MangaReader};
use ui::settings::{SettingsMessage, SettingsView};
use ui::shell::{view_shell, ShellMessage, ShellModal, ShellState};

#[derive(Debug, Clone, Copy)]
struct ReaderViewPrefs {
    layout: types::PageLayout,
    spread_mode: SpreadMode,
    fit_mode: types::FitMode,
    zoom_mode: types::ZoomMode,
    long_strip_padding: f32,
    auto_crop_margins: bool,
    direction: ReadingDirection,
    show_osd: bool,
    is_fullscreen: bool,
}

struct NextChapterStaging {
    chapter_id: String,
    generation: u64,
    container: Arc<dyn BookContainer>,
    pages: Vec<PageData>,
}

// ============================================================================
// APPLICATION VIEWS & STATE
// ============================================================================

pub enum AppView {
    Library(Library),
    Browse(BrowseView),
    Detail(DetailView),
    Downloads(DownloadsView),
    Favorites(FavoritesView),
    Settings(SettingsView),
    Manga {
        reader: MangaReader,
        container: Arc<dyn BookContainer>,
        pipeline: PagePipeline,
        book_id: i64,
        total_pages: usize,
    },
    Epub {
        reader: EpubReader,
        container: Arc<dyn BookContainer>,
        book_id: i64,
        local_chapter_id: Option<i64>,
        total_spines: usize,
    },
}

pub struct SolsticeApp {
    db: Database,
    downloader: Downloader,
    source_registry: SourceRegistry,
    mangadex: Arc<MangaDexProvider>,
    shell_state: ShellState,
    view: AppView,
    fullscreen: bool,
    active_window_id: Option<window::Id>,
    covers_dir: PathBuf,
    preferred_language: String,
    reading_direction: ReadingDirection,
    concurrent_downloads: usize,
    invert_arrow_keys: bool,
    reader_layout: types::PageLayout,
    reader_fit_mode: types::FitMode,
    long_strip_padding: f32,
    auto_crop_margins: bool,
    load_generation: u64,
    pending_reader_prefs: Option<ReaderViewPrefs>,
    next_chapter_staging: Option<NextChapterStaging>,
    next_chapter_prefetch_inflight: Option<(String, u64)>,
    active_remote_cover_url: String,
    cursor_position: iced::Point,
    window_size: iced::Size,
}

// ============================================================================
// APPLICATION MESSAGES
// ============================================================================

#[derive(Clone)]
pub enum AppMessage {
    // Window & Environment
    Event(Event),
    WindowIdReceived(Option<window::Id>),
    ToggleFullscreen,
    Tick,

    // Shell Navigation
    Shell(ShellMessage),

    // Sub-view Messages
    Library(LibraryMessage),
    Browse(BrowseMessage),
    Detail(DetailMessage),
    Downloads(DownloadsMessage),
    Favorites(FavoritesMessage),
    Settings(SettingsMessage),
    Manga(MangaMessage),
    Epub(EpubMessage),

    // Async Data Handlers
    BookOpened {
        generation: u64,
        book: BookMetadata,
        container: Arc<dyn BookContainer>,
    },
    RemoteChapterOpened {
        generation: u64,
        manga_id: String,
        manga_title: String,
        cover_url: String,
        chapter_id: String,
        chapter_number: String,
        all_chapters: Vec<types::ChapterItem>,
        chapter_index: usize,
        container: Arc<dyn BookContainer>,
        initial_page: Option<usize>,
    },
    LocalChapterOpened {
        generation: u64,
        chapter: db::DbChapter,
        all_chapters: Vec<db::DbChapter>,
        chapter_index: usize,
        series_title: String,
        container: Arc<dyn BookContainer>,
        format: BookFormat,
        initial_page: Option<usize>,
    },
    PageDataLoaded {
        generation: u64,
        page: PageData,
    },
    NextChapterStaged {
        generation: u64,
        chapter_id: String,
        container: Arc<dyn BookContainer>,
        pages: Vec<PageData>,
    },
    NextChapterPrefetchFailed,
    EpubSpineLoaded {
        generation: u64,
        item: types::EpubSpineItem,
    },
    PopularLoaded(Result<Vec<MangaItem>, String>),
    MangaDetailLoaded {
        generation: u64,
        result: Result<(MangaDetail, Option<PathBuf>), String>,
    },
    CoverCached {
        manga_id: String,
        path: PathBuf,
    },
    CoverCacheSkipped,
    OperationFailed(String),
}

impl std::fmt::Debug for AppMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Event(e) => write!(f, "Event({:?})", e),
            Self::WindowIdReceived(id) => write!(f, "WindowIdReceived({:?})", id),
            Self::ToggleFullscreen => write!(f, "ToggleFullscreen"),
            Self::Tick => write!(f, "Tick"),
            Self::Shell(m) => write!(f, "Shell({:?})", m),
            Self::Library(m) => write!(f, "Library({:?})", m),
            Self::Browse(m) => write!(f, "Browse({:?})", m),
            Self::Detail(m) => write!(f, "Detail({:?})", m),
            Self::Downloads(m) => write!(f, "Downloads({:?})", m),
            Self::Favorites(m) => write!(f, "Favorites({:?})", m),
            Self::Settings(m) => write!(f, "Settings({:?})", m),
            Self::Manga(m) => write!(f, "Manga({:?})", m),
            Self::Epub(m) => write!(f, "Epub({:?})", m),
            Self::BookOpened { book, .. } => write!(f, "BookOpened({:?})", book.title),
            Self::RemoteChapterOpened { chapter_id, .. } => write!(f, "RemoteChapterOpened({})", chapter_id),
            Self::LocalChapterOpened { chapter, .. } => write!(f, "LocalChapterOpened({:?})", chapter.title),
            Self::PageDataLoaded { page, .. } => write!(f, "PageDataLoaded({})", page.page_index),
            Self::NextChapterStaged { chapter_id, pages, .. } => {
                write!(f, "NextChapterStaged({}, {} pages)", chapter_id, pages.len())
            }
            Self::NextChapterPrefetchFailed => write!(f, "NextChapterPrefetchFailed"),
            Self::EpubSpineLoaded { item, .. } => write!(f, "EpubSpineLoaded({})", item.index),
            Self::PopularLoaded(_) => write!(f, "PopularLoaded"),
            Self::MangaDetailLoaded { .. } => write!(f, "MangaDetailLoaded"),
            Self::CoverCached { manga_id, .. } => write!(f, "CoverCached({})", manga_id),
            Self::CoverCacheSkipped => write!(f, "CoverCacheSkipped"),
            Self::OperationFailed(e) => write!(f, "OperationFailed({})", e),
        }
    }
}

// ============================================================================
// APPLICATION INITIALIZATION & MAIN
// ============================================================================

fn main() -> iced::Result {
    let icon = {
        let icon_bytes = include_bytes!("../assets/icon_256.png");
        let img = image::load_from_memory(icon_bytes).expect("embedded icon must decode");
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        window::icon::from_rgba(rgba.into_raw(), w, h).ok()
    };

    iced::application("✦ SOLSTICE ✦", SolsticeApp::update, SolsticeApp::view)
        .theme(SolsticeApp::theme)
        .subscription(SolsticeApp::subscription)
        .window(window::Settings {
            size: iced::Size::new(1320.0, 860.0),
            min_size: Some(iced::Size::new(900.0, 620.0)),
            decorations: false,
            resizable: true,
            icon,
            ..Default::default()
        })
        .run_with(SolsticeApp::boot)
}

impl SolsticeApp {
    pub fn theme(&self) -> Theme {
        ui::theme::create_iced_theme(ui::theme::ThemeMode::Dark)
    }

    pub fn boot() -> (Self, Task<AppMessage>) {
        let mut startup_error: Option<String> = None;
        let db = Database::open(None).unwrap_or_else(|e| {
            startup_error = Some(format!(
                "Could not open local database ({}); running in temporary in-memory mode.",
                e
            ));
            Database::open_in_memory().expect("in-memory db must succeed")
        });

        let covers_dir = db.covers_dir().to_path_buf();
        let default_download_dir = if let Some(proj_dirs) = directories::ProjectDirs::from("com", "solstice", "solstice") {
            proj_dirs.data_dir().join("downloads")
        } else {
            PathBuf::from("./downloads")
        };

        let download_dir = db
            .get_setting("download_dir")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or(default_download_dir);

        let preferred_language = db
            .get_setting("preferred_language")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "en".to_string());

        let reading_direction = match db.get_setting("reading_direction").ok().flatten().as_deref() {
            Some("ltr") => ReadingDirection::LeftToRight,
            _ => ReadingDirection::RightToLeft,
        };

        let concurrent_downloads = db
            .get_setting("concurrent_downloads")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(4)
            .clamp(1, 8);

        let invert_arrow_keys = db
            .get_setting("invert_arrow_keys")
            .ok()
            .flatten()
            .map(|s| s == "true" || s == "1")
            .unwrap_or(false);

        let reader_layout = db
            .get_setting("reader_layout")
            .ok()
            .flatten()
            .map(|s| types::PageLayout::from_setting_str(&s))
            .unwrap_or_default();

        let reader_fit_mode = db
            .get_setting("reader_fit_mode")
            .ok()
            .flatten()
            .map(|s| types::FitMode::from_setting_str(&s))
            .unwrap_or_else(|| {
                if reader_layout == types::PageLayout::LongStrip {
                    types::FitMode::FitWidth
                } else {
                    types::FitMode::FitPage
                }
            });

        let long_strip_padding = db
            .get_setting("long_strip_padding")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<f32>().ok())
            .unwrap_or(0.0)
            .clamp(0.0, 64.0);

        let auto_crop_margins = db
            .get_setting("auto_crop_margins")
            .ok()
            .flatten()
            .map(|s| s == "true" || s == "1")
            .unwrap_or(false);

        let downloader = Downloader::new(db.clone(), download_dir);
        downloader.set_concurrent_downloads(concurrent_downloads);

        let mangadex = Arc::new(MangaDexProvider::new());
        mangadex.set_preferred_language(&preferred_language);

        let mut source_registry = SourceRegistry::new();
        source_registry.register(mangadex.clone());

        let favorites_count = db.list_favorite_series().map(|v| v.len()).unwrap_or(0);

        let shell_state = ShellState {
            current_tab: NavTab::Home,
            favorites_count,
            downloads_count: downloader.active_downloads_count(),
            error_banner: startup_error,
            ..Default::default()
        };

        let browse = BrowseView {
            is_loading: true,
            ..Default::default()
        };

        let provider = source_registry.default_source();
        let load_popular = Task::perform(
            async move {
                provider.get_popular(1).await.map_err(|e| e.to_string())
            },
            AppMessage::PopularLoaded,
        );

        let app = Self {
            db,
            downloader,
            source_registry,
            mangadex,
            shell_state,
            view: AppView::Browse(browse),
            fullscreen: false,
            active_window_id: None,
            covers_dir,
            preferred_language,
            reading_direction,
            concurrent_downloads,
            invert_arrow_keys,
            reader_layout,
            reader_fit_mode,
            long_strip_padding,
            auto_crop_margins,
            load_generation: 0,
            pending_reader_prefs: None,
            next_chapter_staging: None,
            next_chapter_prefetch_inflight: None,
            active_remote_cover_url: String::new(),
            cursor_position: iced::Point::ORIGIN,
            window_size: iced::Size::new(1320.0, 860.0),
        };

        let init_task = window::get_latest().map(AppMessage::WindowIdReceived);

        (app, Task::batch([init_task, load_popular]))
    }

    pub fn subscription(&self) -> Subscription<AppMessage> {
        let events = event::listen().map(AppMessage::Event);
        let timer = iced::time::every(std::time::Duration::from_millis(500)).map(|_| AppMessage::Tick);
        Subscription::batch([events, timer])
    }

    pub fn update(&mut self, message: AppMessage) -> Task<AppMessage> {
        match message {
            // Window ID tracking
            AppMessage::WindowIdReceived(id) => {
                self.active_window_id = id;
                Task::none()
            }

            // Periodic tick to sync download progress and shell badges
            AppMessage::Tick => {
                let active_dl = self.downloader.active_downloads_count();
                self.shell_state.downloads_count = active_dl;

                if let AppView::Downloads(ref mut dl_view) = self.view {
                    dl_view.tasks = self.downloader.get_tasks();
                }
                Task::none()
            }

            // Fullscreen Toggling
            AppMessage::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                if let AppView::Manga { ref mut reader, .. } = self.view {
                    reader.is_fullscreen = self.fullscreen;
                }
                let target_mode = if self.fullscreen {
                    Mode::Fullscreen
                } else {
                    Mode::Windowed
                };

                if let Some(id) = self.active_window_id {
                    window::change_mode(id, target_mode)
                } else {
                    window::get_latest().and_then(move |id| window::change_mode(id, target_mode))
                }
            }

            // Shell Messages
            AppMessage::Shell(shell_msg) => self.handle_shell_message(shell_msg),

            // Global Keyboard Navigation
            AppMessage::Event(Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                ..
            })) => self.handle_keyboard_shortcut(key, modifiers),
            AppMessage::Event(Event::Window(window::Event::Resized(size))) => {
                self.window_size = size;
                self.shell_state.window_size = size;
                if let AppView::Library(ref mut library) = self.view {
                    library.window_size = size;
                }
                Task::none()
            }
            AppMessage::Event(Event::Mouse(iced::mouse::Event::CursorMoved { position })) => {
                self.cursor_position = position;
                if let AppView::Library(ref mut library) = self.view {
                    let local_pos = iced::Point::new(
                        (position.x - ui::shell::SHELL_RAIL_WIDTH).max(0.0),
                        (position.y - ui::shell::SHELL_TOP_BAR_HEIGHT).max(0.0),
                    );
                    let _ = library.update(LibraryMessage::CursorMoved(local_pos));
                }
                Task::none()
            }
            AppMessage::Event(_) => Task::none(),

            // Library Messages
            AppMessage::Library(lib_msg) => self.handle_library_message(lib_msg),

            // Browse Messages
            AppMessage::Browse(browse_msg) => self.handle_browse_message(browse_msg),

            // Detail Messages
            AppMessage::Detail(detail_msg) => self.handle_detail_message(detail_msg),

            // Downloads Messages
            AppMessage::Downloads(dl_msg) => self.handle_downloads_message(dl_msg),

            // Favorites Messages
            AppMessage::Favorites(fav_msg) => self.handle_favorites_message(fav_msg),

            // Settings Messages
            AppMessage::Settings(set_msg) => self.handle_settings_message(set_msg),

            // Manga Messages
            AppMessage::Manga(manga_msg) => self.handle_manga_message(manga_msg),

            // EPUB Messages
            AppMessage::Epub(epub_msg) => self.handle_epub_message(epub_msg),

            // Asynchronous Book Opened
            AppMessage::BookOpened {
                generation,
                book,
                container,
            } => {
                if generation != self.load_generation {
                    return Task::none();
                }
                self.handle_book_opened(book, container)
            }

            // Asynchronous Remote Chapter Opened (Streaming)
            AppMessage::RemoteChapterOpened {
                generation,
                manga_id,
                manga_title,
                cover_url,
                chapter_id,
                chapter_number,
                all_chapters,
                chapter_index,
                container,
                initial_page,
            } => {
                if generation != self.load_generation {
                    self.pending_reader_prefs = None;
                    return Task::none();
                }
                let prefs = self.pending_reader_prefs.take();
                self.release_active_reader_handles();
                self.active_remote_cover_url = cover_url.clone();

                let total_pages = container.page_count();
                let start_page = if let Some(p) = initial_page {
                    p.min(total_pages.saturating_sub(1))
                } else {
                    self.db
                        .get_online_chapter_progress(&chapter_id)
                        .ok()
                        .flatten()
                        .map(|entry| entry.page_index.min(total_pages.saturating_sub(1)))
                        .unwrap_or(0)
                };

                let chapter_title = all_chapters
                    .get(chapter_index)
                    .map(|c| c.title.clone())
                    .unwrap_or_default();

                let _ = self.db.upsert_online_history(&db::OnlineHistoryEntry {
                    id: 0,
                    manga_id: manga_id.clone(),
                    manga_title: manga_title.clone(),
                    cover_url,
                    chapter_id: chapter_id.clone(),
                    chapter_number: chapter_number.clone(),
                    chapter_title,
                    page_index: start_page,
                    total_pages,
                    updated_at: 0,
                });

                let pipeline = PagePipeline::new(container.clone());
                let mut reader = MangaReader::new(0, total_pages, start_page)
                    .with_settings(self.reading_direction, self.invert_arrow_keys)
                    .with_chapter_info(ui::manga::StreamChapterInfo {
                        manga_id,
                        manga_title,
                        chapter_id,
                        chapter_number,
                        all_chapters,
                        chapter_index,
                    });
                reader.apply_reader_preferences(
                    self.reader_layout,
                    self.reader_fit_mode,
                    self.long_strip_padding,
                    self.auto_crop_margins,
                );
                reader.is_fullscreen = self.fullscreen;
                if let Some(p) = prefs {
                    apply_reader_prefs(&mut reader, p);
                }

                self.view = AppView::Manga {
                    reader,
                    container,
                    pipeline,
                    book_id: 0,
                    total_pages,
                };

                self.ensure_pages_loaded()
            }

            // Asynchronous Local Chapter Opened
            AppMessage::LocalChapterOpened {
                generation,
                chapter,
                all_chapters,
                chapter_index,
                series_title,
                container,
                format,
                initial_page,
            } => {
                if generation != self.load_generation {
                    self.pending_reader_prefs = None;
                    return Task::none();
                }
                let prefs = self.pending_reader_prefs.take();
                self.release_active_reader_handles();

                match format {
                    BookFormat::Epub => {
                        let total_spines = container.page_count();
                        let start_spine = if let Some(p) = initial_page {
                            p.min(total_spines.saturating_sub(1))
                        } else {
                            chapter.current_page.min(total_spines.saturating_sub(1))
                        };
                        let toc = container.toc();
                        let reader = EpubReader::new(0, total_spines, start_spine, toc);
                        let local_chapter_id = chapter.id;

                        self.view = AppView::Epub {
                            reader,
                            container: container.clone(),
                            book_id: 0,
                            local_chapter_id,
                            total_spines,
                        };

                        let gen = self.load_generation;
                        let cont_clone = container.clone();
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || cont_clone.load_epub_spine(start_spine))
                                    .await
                                    .map_err(|e| anyhow::anyhow!("Epub spine task failed: {}", e))?
                            },
                            move |res| match res {
                                Ok(item) => AppMessage::EpubSpineLoaded {
                                    generation: gen,
                                    item,
                                },
                                Err(e) => AppMessage::OperationFailed(e.to_string()),
                            },
                        )
                    }
                    BookFormat::Cbz => {
                        let total_pages = container.page_count();
                        let start_page = if let Some(p) = initial_page {
                            p.min(total_pages.saturating_sub(1))
                        } else {
                            chapter.current_page.min(total_pages.saturating_sub(1))
                        };
                        let pipeline = PagePipeline::new(container.clone());
                        let mut reader = MangaReader::new(0, total_pages, start_page)
                            .with_settings(self.reading_direction, self.invert_arrow_keys)
                            .with_local_chapter_info(ui::manga::LocalChapterInfo {
                                series_id: chapter.series_id,
                                series_title,
                                chapter_index,
                                all_chapters,
                            });
                        reader.apply_reader_preferences(
                            self.reader_layout,
                            self.reader_fit_mode,
                            self.long_strip_padding,
                            self.auto_crop_margins,
                        );
                        reader.is_fullscreen = self.fullscreen;
                        if let Some(p) = prefs {
                            apply_reader_prefs(&mut reader, p);
                        }

                        self.view = AppView::Manga {
                            reader,
                            container,
                            pipeline,
                            book_id: 0,
                            total_pages,
                        };

                        self.ensure_pages_loaded()
                    }
                    BookFormat::Cbr | BookFormat::Pdf => {
                        self.update(AppMessage::OperationFailed(format!(
                            "{} format is not supported",
                            format.as_str()
                        )))
                    }
                }
            }

            // Asynchronously Loaded Page Data
            AppMessage::PageDataLoaded { generation, page } => {
                if generation == self.load_generation {
                    let mut should_prefetch_ahead = false;
                    if let AppView::Manga { reader, .. } = &mut self.view {
                        let page_idx = page.page_index;
                        let _ = reader.update(MangaMessage::PageLoaded(page));
                        if reader.pages_to_display().contains(&page_idx) {
                            should_prefetch_ahead = true;
                        }
                    }
                    if should_prefetch_ahead {
                        return self.schedule_background_prefetch();
                    }
                }
                Task::none()
            }

            // Asynchronously Staged Next Chapter (first 2-3 pages pre-decoded)
            AppMessage::NextChapterStaged {
                generation,
                chapter_id,
                container,
                pages,
            } => {
                if generation == self.load_generation
                    && matches!(self.view, AppView::Manga { .. })
                {
                    self.next_chapter_staging = Some(NextChapterStaging {
                        chapter_id,
                        generation,
                        container,
                        pages,
                    });
                }
                self.next_chapter_prefetch_inflight = None;
                Task::none()
            }

            AppMessage::NextChapterPrefetchFailed => {
                self.next_chapter_prefetch_inflight = None;
                Task::none()
            }

            // Asynchronously Loaded EPUB Spine Item
            AppMessage::EpubSpineLoaded { generation, item } => {
                if generation == self.load_generation {
                    if let AppView::Epub { reader, .. } = &mut self.view {
                        let _ = reader.update(EpubMessage::SpineLoaded(item));
                    }
                }
                Task::none()
            }

            // Online Browse Items Loaded
            AppMessage::PopularLoaded(result) => {
                match result {
                    Ok(items) => {
                        let covers_dir = self.covers_dir.clone();
                        let items_clone = items.clone();

                        if let AppView::Browse(ref mut browse) = self.view {
                            let _ = browse.update(BrowseMessage::ItemsLoaded(items));
                        }

                        // Background fetch covers using shared MangaDexProvider
                        let mut cover_tasks = Vec::new();
                        let provider = self.mangadex.clone();
                        for item in items_clone {
                            if !item.cover_url.is_empty() {
                                let prov = provider.clone();
                                let m_id = item.id.clone();
                                let c_url = item.cover_url.clone();
                                let c_dir = covers_dir.clone();
                                cover_tasks.push(Task::perform(
                                    async move {
                                        prov.download_cover_to_cache(&m_id, &c_url, &c_dir).await
                                    },
                                    move |res| match res {
                                        Ok(path) => AppMessage::CoverCached { manga_id: item.id.clone(), path },
                                        Err(_) => AppMessage::CoverCacheSkipped,
                                    },
                                ));
                            }
                        }
                        Task::batch(cover_tasks)
                    }
                    Err(e) => {
                        if let AppView::Browse(ref mut browse) = self.view {
                            let _ = browse.update(BrowseMessage::LoadFailed(e));
                        }
                        Task::none()
                    }
                }
            }

            // Cover Cached
            AppMessage::CoverCached { manga_id, path } => {
                if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::CoverCached { manga_id, path });
                }
                Task::none()
            }

            AppMessage::CoverCacheSkipped => Task::none(),

            // Manga Detail Loaded
            AppMessage::MangaDetailLoaded { generation, result } => {
                if generation != self.load_generation {
                    return Task::none();
                }
                match result {
                    Ok((mut detail, cached_cover)) => {
                        detail.item.in_library = self
                            .db
                            .is_series_in_library(&detail.item.id, &detail.item.title)
                            .unwrap_or(false);
                        for ch in &mut detail.chapters {
                            if let Ok(Some(entry)) = self.db.get_online_chapter_progress(&ch.id) {
                                ch.read = entry.total_pages > 0
                                    && entry.page_index + 1 >= entry.total_pages;
                            }
                        }
                        self.view = AppView::Detail(DetailView::new(detail, cached_cover));
                    }
                    Err(e) => {
                        self.shell_state.error_banner = Some(format!("Failed to load manga details: {}", e));
                    }
                }
                Task::none()
            }

            // Operation Failed
            AppMessage::OperationFailed(err) => {
                self.pending_reader_prefs = None;
                self.shell_state.error_banner = Some(err);
                Task::none()
            }
        }
    }

    fn refresh_favorites_count(&mut self) {
        self.shell_state.favorites_count = self
            .db
            .list_favorite_series()
            .map(|v| v.len())
            .unwrap_or(self.shell_state.favorites_count);
    }

    fn persist_active_manga_progress(&self) {
        if let AppView::Manga {
            reader,
            book_id,
            total_pages,
            ..
        } = &self.view
        {
            let current = reader.effective_progress_page();
            let total = *total_pages;
            let b_id = *book_id;

            if b_id > 0 {
                let _ = self.db.update_progress(b_id, current, total);
            }
            if let Some(ref local) = reader.local_chapter_info {
                if let Some(ch) = local.all_chapters.get(local.chapter_index) {
                    if let Some(ch_id) = ch.id {
                        let _ = self.db.update_chapter_progress(ch_id, current, total);
                    }
                }
            }
            if let Some(ref info) = reader.chapter_info {
                let chapter_title = info
                    .all_chapters
                    .get(info.chapter_index)
                    .map(|c| c.title.clone())
                    .unwrap_or_default();
                let _ = self.db.upsert_online_history(&db::OnlineHistoryEntry {
                    id: 0,
                    manga_id: info.manga_id.clone(),
                    manga_title: info.manga_title.clone(),
                    cover_url: self.active_remote_cover_url.clone(),
                    chapter_id: info.chapter_id.clone(),
                    chapter_number: info.chapter_number.clone(),
                    chapter_title,
                    page_index: current,
                    total_pages: total,
                    updated_at: 0,
                });
            }
        }
    }

    // ========================================================================
    // SHELL NAVIGATION
    // ========================================================================
    fn handle_shell_message(&mut self, message: ShellMessage) -> Task<AppMessage> {
        match message {
            ShellMessage::TabSelected(tab) => {
                self.release_active_reader_handles();
                self.shell_state.current_tab = tab;
                match tab {
                    NavTab::Library => {
                        let mut library = Library::new(Some(self.db.clone()));
                        library.window_size = self.window_size;
                        library.cursor_position = iced::Point::new(
                            (self.cursor_position.x - ui::shell::SHELL_RAIL_WIDTH).max(0.0),
                            (self.cursor_position.y - ui::shell::SHELL_TOP_BAR_HEIGHT).max(0.0),
                        );
                        self.refresh_favorites_count();
                        self.view = AppView::Library(library);
                        Task::none()
                    }
                    NavTab::Favorites => {
                        let favorites = FavoritesView::new(Some(self.db.clone()));
                        self.shell_state.favorites_count = favorites.series_list.len();
                        self.view = AppView::Favorites(favorites);
                        Task::none()
                    }
                    NavTab::History => {
                        let mut library = Library::new(Some(self.db.clone()));
                        library.window_size = self.window_size;
                        library.cursor_position = iced::Point::new(
                            (self.cursor_position.x - ui::shell::SHELL_RAIL_WIDTH).max(0.0),
                            (self.cursor_position.y - ui::shell::SHELL_TOP_BAR_HEIGHT).max(0.0),
                        );
                        let online_entries = self.db.list_online_history(200).unwrap_or_default();
                        let online_ids: std::collections::HashSet<String> = online_entries
                            .iter()
                            .map(|e| e.manga_id.clone())
                            .collect();
                        library.series_list.retain(|s| {
                            s.chapters.iter().any(|c| c.current_page > 0 || c.is_read)
                                || s.series
                                    .source_id
                                    .as_ref()
                                    .is_some_and(|sid| online_ids.contains(sid))
                        });

                        // Also surface online-only manga from reading history that have no local chapters
                        let existing_sources: std::collections::HashSet<String> = library
                            .series_list
                            .iter()
                            .filter_map(|s| s.series.source_id.clone())
                            .collect();
                        let mut seen_online = std::collections::HashSet::new();
                        for entry in online_entries {
                            if !existing_sources.contains(&entry.manga_id)
                                && seen_online.insert(entry.manga_id.clone())
                            {
                                let cover_candidate = self.covers_dir.join(format!("{}.jpg", entry.manga_id));
                                let cover_path = if cover_candidate.exists() {
                                    Some(cover_candidate)
                                } else {
                                    None
                                };
                                library.series_list.push(db::SeriesWithChapters {
                                    series: db::Series {
                                        id: Some(-(entry.id.max(1))),
                                        title: entry.manga_title,
                                        source_id: Some(entry.manga_id),
                                        cover_path,
                                        is_favorite: false,
                                        updated_at: entry.updated_at,
                                    },
                                    chapters: Vec::new(),
                                });
                            }
                        }

                        self.view = AppView::Library(library);
                        Task::none()
                    }
                    NavTab::Home | NavTab::Browse => {
                        let browse = BrowseView {
                            is_loading: true,
                            ..Default::default()
                        };
                        self.view = AppView::Browse(browse);

                        // Automatically fetch MangaDex popular titles
                        let provider = self.source_registry.default_source();
                        Task::perform(
                            async move {
                                provider.get_popular(1).await.map_err(|e| e.to_string())
                            },
                            AppMessage::PopularLoaded,
                        )
                    }
                    NavTab::Downloads => {
                        let dl_view = DownloadsView {
                            tasks: self.downloader.get_tasks(),
                        };
                        self.view = AppView::Downloads(dl_view);
                        Task::none()
                    }
                    NavTab::Search => {
                        let browse = BrowseView {
                            is_loading: true,
                            ..Default::default()
                        };
                        self.view = AppView::Browse(browse);

                        let provider = self.source_registry.default_source();
                        Task::perform(
                            async move {
                                provider.get_latest(1).await.map_err(|e| e.to_string())
                            },
                            AppMessage::PopularLoaded,
                        )
                    }
                    NavTab::Settings => {
                        let settings = SettingsView::new(
                            self.downloader.download_dir(),
                            self.preferred_language.clone(),
                            self.reading_direction,
                            self.concurrent_downloads,
                            self.invert_arrow_keys,
                        );
                        self.view = AppView::Settings(settings);
                        Task::none()
                    }
                }
            }
            ShellMessage::DismissError => {
                self.shell_state.error_banner = None;
                Task::none()
            }
            ShellMessage::MinimizeWindow => {
                if let Some(id) = self.active_window_id {
                    window::minimize(id, true)
                } else {
                    window::get_latest().and_then(|id| window::minimize(id, true))
                }
            }
            ShellMessage::MaximizeWindow => {
                if let Some(id) = self.active_window_id {
                    window::toggle_maximize(id)
                } else {
                    window::get_latest().and_then(window::toggle_maximize)
                }
            }
            ShellMessage::CloseWindow => {
                if let Some(id) = self.active_window_id {
                    window::close(id)
                } else {
                    window::get_latest().and_then(window::close)
                }
            }
            ShellMessage::DragWindow => {
                if let Some(id) = self.active_window_id {
                    window::drag(id)
                } else {
                    window::get_latest().and_then(window::drag)
                }
            }
            ShellMessage::OpenFolders => {
                if let AppView::Library(ref mut library) = self.view {
                    library.update(LibraryMessage::AddFolderClicked).map(AppMessage::Library)
                } else {
                    let mut library = Library::new(Some(self.db.clone()));
                    library.window_size = self.window_size;
                    let task = library.update(LibraryMessage::AddFolderClicked).map(AppMessage::Library);
                    self.view = AppView::Library(library);
                    task
                }
            }
            ShellMessage::OpenAbout => {
                self.shell_state.active_modal = Some(ShellModal::About);
                Task::none()
            }
            ShellMessage::CloseModal => {
                self.shell_state.active_modal = None;
                Task::none()
            }
        }
    }

    // ========================================================================
    // KEYBOARD SHORTCUTS
    // ========================================================================
    fn handle_keyboard_shortcut(&mut self, key: Key, modifiers: keyboard::Modifiers) -> Task<AppMessage> {
        let is_reader_view = matches!(self.view, AppView::Manga { .. } | AppView::Epub { .. });

        // Escape: Exit fullscreen or Return to Library / Home
        if let Key::Named(Named::Escape) = key.as_ref() {
            if self.fullscreen {
                return self.update(AppMessage::ToggleFullscreen);
            } else if matches!(self.view, AppView::Manga { .. } | AppView::Epub { .. }) {
                self.release_active_reader_handles();
                let library = Library::new(Some(self.db.clone()));
                self.shell_state.current_tab = NavTab::Library;
                self.view = AppView::Library(library);
                return Task::none();
            } else if let AppView::Detail(_) = self.view {
                return self.update(AppMessage::Shell(ShellMessage::TabSelected(NavTab::Home)));
            } else {
                return Task::none();
            }
        }

        // Fullscreen: F11 or 'F' (only in reader views for 'F' to protect search input fields)
        match key.as_ref() {
            Key::Named(Named::F11) => return self.update(AppMessage::ToggleFullscreen),
            Key::Character("f") | Key::Character("F") if is_reader_view => {
                return self.update(AppMessage::ToggleFullscreen);
            }
            _ => {}
        }

        // Determine Navigation Intent
        enum NavIntent {
            NextPage,
            PrevPage,
            NextChapter,
            PrevChapter,
        }

        let nav_intent: Option<NavIntent> = match key.as_ref() {
            // Horizontal arrow keys respect invert_arrow_keys (default false: Right = Next, Left = Prev)
            Key::Named(Named::ArrowRight) => {
                if self.invert_arrow_keys {
                    Some(NavIntent::PrevPage)
                } else {
                    Some(NavIntent::NextPage)
                }
            }
            Key::Named(Named::ArrowLeft) => {
                if self.invert_arrow_keys {
                    Some(NavIntent::NextPage)
                } else {
                    Some(NavIntent::PrevPage)
                }
            }
            // Vertical arrows, PageDown/PageUp
            Key::Named(Named::ArrowDown) | Key::Named(Named::PageDown) => Some(NavIntent::NextPage),
            Key::Named(Named::ArrowUp) | Key::Named(Named::PageUp) => Some(NavIntent::PrevPage),

            // Chapter navigation keys
            Key::Named(Named::End) => Some(NavIntent::NextChapter),
            Key::Named(Named::Home) => Some(NavIntent::PrevChapter),

            // Reader-specific navigation keys (only active in reader views to protect text inputs)
            Key::Named(Named::Space) if is_reader_view => {
                if modifiers.shift() {
                    Some(NavIntent::PrevPage)
                } else {
                    Some(NavIntent::NextPage)
                }
            }
            Key::Named(Named::Enter) if is_reader_view => Some(NavIntent::NextPage),
            Key::Named(Named::Backspace) if is_reader_view => Some(NavIntent::PrevPage),

            // WASD & Vim & N/P chapter keys (in reader views only)
            Key::Character("d") | Key::Character("D") | Key::Character("s") | Key::Character("S") | Key::Character("j") | Key::Character("J") if is_reader_view => {
                Some(NavIntent::NextPage)
            }
            Key::Character("a") | Key::Character("A") | Key::Character("w") | Key::Character("W") | Key::Character("k") | Key::Character("K") if is_reader_view => {
                Some(NavIntent::PrevPage)
            }
            Key::Character("n") | Key::Character("N") | Key::Character("]") if is_reader_view => {
                Some(NavIntent::NextChapter)
            }
            Key::Character("p") | Key::Character("P") | Key::Character("[") if is_reader_view => {
                Some(NavIntent::PrevChapter)
            }
            _ => None,
        };

        if let Some(intent) = nav_intent {
            match &mut self.view {
                AppView::Manga { .. } => match intent {
                    NavIntent::NextPage => self.update(AppMessage::Manga(MangaMessage::NextPage)),
                    NavIntent::PrevPage => self.update(AppMessage::Manga(MangaMessage::PrevPage)),
                    NavIntent::NextChapter => self.update(AppMessage::Manga(MangaMessage::NextChapter)),
                    NavIntent::PrevChapter => self.update(AppMessage::Manga(MangaMessage::PrevChapter)),
                },
                AppView::Epub { .. } => match intent {
                    NavIntent::NextPage | NavIntent::NextChapter => self.update(AppMessage::Epub(EpubMessage::NextChapter)),
                    NavIntent::PrevPage | NavIntent::PrevChapter => self.update(AppMessage::Epub(EpubMessage::PrevChapter)),
                },
                AppView::Library(ref mut library) => match intent {
                    NavIntent::NextPage | NavIntent::NextChapter => {
                        library.update(LibraryMessage::NextPage).map(AppMessage::Library)
                    }
                    NavIntent::PrevPage | NavIntent::PrevChapter => {
                        library.update(LibraryMessage::PrevPage).map(AppMessage::Library)
                    }
                },
                _ => Task::none(),
            }
        } else if is_reader_view {
            // Reader-specific hotkeys
            match key.as_ref() {
                // '1': Switch to Single Page
                Key::Character("1") => {
                    if let AppView::Manga { .. } = &self.view {
                        self.update(AppMessage::Manga(MangaMessage::SetLayout(
                            types::PageLayout::Single,
                        )))
                    } else {
                        Task::none()
                    }
                }
                // '2': Switch to Double Page
                Key::Character("2") => {
                    if let AppView::Manga { .. } = &self.view {
                        self.update(AppMessage::Manga(MangaMessage::SetLayout(
                            types::PageLayout::Double,
                        )))
                    } else {
                        Task::none()
                    }
                }
                // '3': Switch to Long-Strip / Webtoon mode
                Key::Character("3") => {
                    if let AppView::Manga { .. } = &self.view {
                        self.update(AppMessage::Manga(MangaMessage::SetLayout(
                            types::PageLayout::LongStrip,
                        )))
                    } else {
                        Task::none()
                    }
                }
                // 'r' or 'R': Reverse/Toggle Reading Direction
                Key::Character("r") | Key::Character("R") => {
                    if let AppView::Manga { .. } = &mut self.view {
                        self.update(AppMessage::Manga(MangaMessage::ToggleDirection))
                    } else {
                        Task::none()
                    }
                }
                // 'o' / 'O' or 'h' / 'H': Toggle OSD
                Key::Character("o") | Key::Character("O") | Key::Character("h") | Key::Character("H") => {
                    if let AppView::Manga { .. } = &mut self.view {
                        self.update(AppMessage::Manga(MangaMessage::ToggleOsd))
                    } else if let AppView::Epub { .. } = &mut self.view {
                        self.update(AppMessage::Epub(EpubMessage::ToggleToc))
                    } else {
                        Task::none()
                    }
                }
                _ => Task::none(),
            }
        } else {
            Task::none()
        }
    }

    // ========================================================================
    // LIBRARY ACTIONS
    // ========================================================================
    fn handle_library_message(&mut self, lib_msg: LibraryMessage) -> Task<AppMessage> {
        match lib_msg {
            LibraryMessage::BookClicked(book_id) => {
                let book = match self.db.get_book(book_id) {
                    Ok(Some(b)) => b,
                    Ok(None) => {
                        self.shell_state.error_banner =
                            Some(format!("Book #{} was not found in database", book_id));
                        return Task::none();
                    }
                    Err(e) => {
                        self.shell_state.error_banner = Some(format!("Database error: {}", e));
                        return Task::none();
                    }
                };

                self.load_generation = self.load_generation.wrapping_add(1);
                let gen = self.load_generation;
                let path = book.path.clone();
                let book_clone = book.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || formats::open_book(&path))
                            .await
                            .map_err(|e| anyhow::anyhow!("Spawn blocking failed: {}", e))?
                    },
                    move |result| match result {
                        Ok((container, _format)) => AppMessage::BookOpened {
                            generation: gen,
                            book: book_clone.clone(),
                            container: Arc::from(container),
                        },
                        Err(e) => AppMessage::OperationFailed(e.to_string()),
                    },
                )
            }
            LibraryMessage::SeriesSelected(series_id) => {
                let online_source_id = if let AppView::Library(ref library) = self.view {
                    library
                        .series_list
                        .iter()
                        .find(|s| s.series.id == Some(series_id))
                        .and_then(|s| {
                            if s.chapters.is_empty() {
                                s.series.source_id.clone()
                            } else {
                                None
                            }
                        })
                } else {
                    None
                };
                if let Some(source_id) = online_source_id {
                    return self.handle_browse_message(BrowseMessage::MangaSelected(source_id));
                }
                if let AppView::Library(ref mut library) = self.view {
                    library
                        .update(LibraryMessage::SeriesSelected(series_id))
                        .map(AppMessage::Library)
                } else {
                    Task::none()
                }
            }
            LibraryMessage::ReadDbChapter(ch) => {
                let series_id = ch.series_id;
                let all_chapters = self.db.get_series_chapters(series_id).unwrap_or_default();
                let series_title = self
                    .db
                    .get_series_by_id(series_id)
                    .ok()
                    .flatten()
                    .map(|s| s.series.title)
                    .unwrap_or_else(|| ch.title.clone());
                let chapter_index = all_chapters.iter().position(|c| c.id == ch.id).unwrap_or(0);

                self.open_local_chapter(ch, all_chapters, chapter_index, series_title, None)
            }
            LibraryMessage::CardAction(card_msg) => {
                match card_msg {
                    ui::components::manga_card::CardMessage::OpenBook(id)
                    | ui::components::manga_card::CardMessage::ReadNow(id) => {
                        self.handle_library_message(LibraryMessage::BookClicked(id))
                    }
                    other => {
                        if let AppView::Library(ref mut library) = self.view {
                            let task = library.update(LibraryMessage::CardAction(other)).map(AppMessage::Library);
                            self.refresh_favorites_count();
                            task
                        } else {
                            Task::none()
                        }
                    }
                }
            }
            LibraryMessage::ConfirmDelete => {
                // Drop any open reader BookContainer / pipeline decode tasks before touching disk
                self.release_active_reader_handles();
                if matches!(self.view, AppView::Manga { .. } | AppView::Epub { .. }) {
                    self.view = AppView::Library(Library::new(Some(self.db.clone())));
                }

                // Cancel any active downloader tasks matching the series being deleted
                if let AppView::Library(ref library) = self.view {
                    if let Some(ref pending) = library.pending_delete {
                        match pending {
                            ui::components::context_menu::PendingDelete::SeriesFromDisk { series_id, title } => {
                                let norm_del = db::normalize_series_title(title).to_lowercase();
                                let source_id = self
                                    .db
                                    .get_series_by_id(*series_id)
                                    .ok()
                                    .flatten()
                                    .and_then(|s| s.series.source_id);
                                for task in self.downloader.get_tasks() {
                                    let norm_task = db::normalize_series_title(&task.manga_title).to_lowercase();
                                    let matches_source = source_id.as_deref().is_some_and(|sid| sid == task.manga_id);
                                    if matches_source || norm_task == norm_del {
                                        self.downloader.cancel(&task.id);
                                    }
                                }
                            }
                            ui::components::context_menu::PendingDelete::Chapter { chapter_id: _, title: _, file_path } => {
                                if let Some(parent_name) = file_path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
                                    let norm_parent = db::normalize_series_title(parent_name).to_lowercase();
                                    for task in self.downloader.get_tasks() {
                                        let norm_task = db::normalize_series_title(&task.manga_title).to_lowercase();
                                        if norm_task == norm_parent {
                                            self.downloader.cancel(&task.id);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if let AppView::Library(ref mut library) = self.view {
                    let task = library.update(LibraryMessage::ConfirmDelete).map(AppMessage::Library);
                    self.refresh_favorites_count();
                    task
                } else {
                    Task::none()
                }
            }
            other => {
                if let AppView::Library(ref mut library) = self.view {
                    let task = library.update(other).map(AppMessage::Library);
                    self.refresh_favorites_count();
                    task
                } else {
                    Task::none()
                }
            }
        }
    }

    // ========================================================================
    // BROWSE ACTIONS
    // ========================================================================
    fn handle_browse_message(&mut self, browse_msg: BrowseMessage) -> Task<AppMessage> {
        match browse_msg {
            BrowseMessage::CategorySelected(cat) => {
                if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::CategorySelected(cat));
                }

                let provider = self.source_registry.default_source();
                Task::perform(
                    async move {
                        match cat {
                            BrowseCategory::Popular => provider.get_popular(1).await.map_err(|e| e.to_string()),
                            BrowseCategory::Latest => provider.get_latest(1).await.map_err(|e| e.to_string()),
                        }
                    },
                    AppMessage::PopularLoaded,
                )
            }
            BrowseMessage::SearchSubmit => {
                let query = if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::SearchSubmit);
                    browse.search_query.clone()
                } else {
                    String::new()
                };

                let provider = self.source_registry.default_source();
                Task::perform(
                    async move {
                        provider.search(&query, 1).await.map_err(|e| e.to_string())
                    },
                    AppMessage::PopularLoaded,
                )
            }
            BrowseMessage::MangaSelected(manga_id) => {
                let cached_cover = if let AppView::Browse(ref browse) = self.view {
                    browse.cached_covers.get(&manga_id).cloned()
                } else {
                    None
                };

                self.load_generation = self.load_generation.wrapping_add(1);
                let gen = self.load_generation;
                let provider = self.source_registry.default_source();
                Task::perform(
                    async move {
                        let detail = provider.get_manga_details(&manga_id).await.map_err(|e| e.to_string())?;
                        Ok((detail, cached_cover))
                    },
                    move |result| AppMessage::MangaDetailLoaded {
                        generation: gen,
                        result,
                    },
                )
            }
            other => {
                if let AppView::Browse(ref mut browse) = self.view {
                    browse.update(other).map(AppMessage::Browse)
                } else {
                    Task::none()
                }
            }
        }
    }

    // ========================================================================
    // DETAIL ACTIONS
    // ========================================================================
    fn handle_detail_message(&mut self, detail_msg: DetailMessage) -> Task<AppMessage> {
        match detail_msg {
            DetailMessage::BackToBrowse => {
                self.update(AppMessage::Shell(ShellMessage::TabSelected(NavTab::Home)))
            }
            DetailMessage::ToggleLibrary => {
                if let AppView::Detail(ref mut detail_view) = self.view {
                    let target_state = !detail_view.in_library;
                    match self.db.set_series_in_library(
                        &detail_view.detail.item.id,
                        &detail_view.detail.item.title,
                        detail_view.cached_cover.as_deref(),
                        target_state,
                    ) {
                        Ok(actual) => {
                            detail_view.set_in_library(actual);
                            self.refresh_favorites_count();
                        }
                        Err(e) => {
                            self.shell_state.error_banner =
                                Some(format!("Failed to update library membership: {}", e));
                        }
                    }
                }
                Task::none()
            }
            DetailMessage::DownloadChapter(ref ch) => {
                if let Some(url) = ch.external_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
                    open_url_in_browser(url);
                    self.shell_state.error_banner = Some(format!(
                        "Chapter {} is externally hosted ({}) and cannot be downloaded from MangaDex — opened in your browser.",
                        ch.chapter_number, url
                    ));
                    return Task::none();
                }
                let (manga_id, manga_title) = if let AppView::Detail(ref detail_view) = self.view {
                    (detail_view.detail.item.id.clone(), detail_view.detail.item.title.clone())
                } else {
                    return Task::none();
                };

                let provider = self.source_registry.default_source();
                if let Err(e) = self.downloader.enqueue(&manga_id, &manga_title, ch, provider) {
                    self.shell_state.error_banner = Some(format!("Failed to enqueue download: {}", e));
                }
                self.shell_state.downloads_count = self.downloader.active_downloads_count();
                Task::none()
            }
            DetailMessage::DownloadSelected => {
                if let AppView::Detail(ref detail_view) = self.view {
                    let manga_id = detail_view.detail.item.id.clone();
                    let manga_title = detail_view.detail.item.title.clone();
                    let provider = self.source_registry.default_source();
                    let mut skipped_external = 0usize;

                    for ch in &detail_view.detail.chapters {
                        if detail_view.selected_chapters.contains(&ch.id) {
                            if ch.external_url.as_deref().is_some_and(|u| !u.trim().is_empty()) {
                                skipped_external += 1;
                                continue;
                            }
                            if let Err(e) = self
                                .downloader
                                .enqueue(&manga_id, &manga_title, ch, provider.clone())
                            {
                                self.shell_state.error_banner =
                                    Some(format!("Failed to enqueue download: {}", e));
                                break;
                            }
                        }
                    }
                    if skipped_external > 0 && self.shell_state.error_banner.is_none() {
                        self.shell_state.error_banner = Some(format!(
                            "Skipped {} externally hosted chapter(s) that must be read on the official publisher site.",
                            skipped_external
                        ));
                    }
                    self.shell_state.downloads_count = self.downloader.active_downloads_count();
                }
                Task::none()
            }
            DetailMessage::ReadChapter(ch) => {
                if let Some(url) = ch.external_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
                    open_url_in_browser(url);
                    self.shell_state.error_banner = Some(format!(
                        "Chapter {} is hosted externally ({}) — opened in your default browser.",
                        ch.chapter_number, url
                    ));
                    return Task::none();
                }
                if let AppView::Detail(ref detail_view) = self.view {
                    let manga_id = detail_view.detail.item.id.clone();
                    let manga_title = detail_view.detail.item.title.clone();
                    let cover_url = detail_view.detail.item.cover_url.clone();
                    let all_chapters = detail_view.detail.chapters.clone();
                    let chapter_index = all_chapters.iter().position(|c| c.id == ch.id).unwrap_or(0);
                    self.stream_remote_chapter(
                        manga_id,
                        manga_title,
                        cover_url,
                        all_chapters,
                        chapter_index,
                        None,
                    )
                } else {
                    Task::none()
                }
            }
            other => {
                if let AppView::Detail(ref mut detail_view) = self.view {
                    detail_view.update(other).map(AppMessage::Detail)
                } else {
                    Task::none()
                }
            }
        }
    }

    // ========================================================================
    // DOWNLOADS ACTIONS
    // ========================================================================
    fn handle_downloads_message(&mut self, dl_msg: DownloadsMessage) -> Task<AppMessage> {
        match dl_msg {
            DownloadsMessage::PauseTask(ref id) => {
                self.downloader.pause(id);
                if let AppView::Downloads(ref mut view) = self.view {
                    let _ = view.update(dl_msg);
                }
                Task::none()
            }
            DownloadsMessage::ResumeTask(ref id) => {
                self.downloader.resume(id);
                if let AppView::Downloads(ref mut view) = self.view {
                    let _ = view.update(dl_msg);
                }
                Task::none()
            }
            DownloadsMessage::CancelTask(ref id) => {
                self.downloader.cancel(id);
                if let AppView::Downloads(ref mut view) = self.view {
                    let _ = view.update(dl_msg);
                }
                Task::none()
            }
            DownloadsMessage::ClearCompleted => {
                self.downloader.clear_completed();
                if let AppView::Downloads(ref mut view) = self.view {
                    let _ = view.update(dl_msg);
                }
                Task::none()
            }
            other => {
                if let AppView::Downloads(ref mut view) = self.view {
                    view.update(other).map(AppMessage::Downloads)
                } else {
                    Task::none()
                }
            }
        }
    }

    // ========================================================================
    // FAVORITES ACTIONS
    // ========================================================================
    fn handle_favorites_message(&mut self, fav_msg: FavoritesMessage) -> Task<AppMessage> {
        match fav_msg {
            FavoritesMessage::OpenSeries(series_id) => {
                match self.db.get_series_by_id(series_id) {
                    Ok(Some(series_with_chapters)) => {
                        if series_with_chapters.chapters.is_empty() {
                            if let Some(source_id) = series_with_chapters.series.source_id {
                                return self.handle_browse_message(BrowseMessage::MangaSelected(source_id));
                            }
                        }
                    }
                    Ok(None) => {
                        self.shell_state.error_banner =
                            Some(format!("Series #{} was not found in database", series_id));
                        return Task::none();
                    }
                    Err(e) => {
                        self.shell_state.error_banner = Some(format!("Database error: {}", e));
                        return Task::none();
                    }
                }

                self.shell_state.current_tab = NavTab::Library;
                let mut library = Library::new(Some(self.db.clone()));
                library.window_size = self.window_size;
                library.cursor_position = iced::Point::new(
                    (self.cursor_position.x - ui::shell::SHELL_RAIL_WIDTH).max(0.0),
                    (self.cursor_position.y - ui::shell::SHELL_TOP_BAR_HEIGHT).max(0.0),
                );
                library.active_series_detail = Some(series_id);
                self.view = AppView::Library(library);
                Task::none()
            }
            FavoritesMessage::ToggleSeriesFavorite(series_id) => {
                if let AppView::Favorites(ref mut fav) = self.view {
                    let _ = fav.update(FavoritesMessage::ToggleSeriesFavorite(series_id));
                    self.shell_state.favorites_count = fav.series_list.len();
                } else {
                    let _ = self.db.toggle_series_favorite(series_id);
                    self.refresh_favorites_count();
                }
                Task::none()
            }
            FavoritesMessage::Card(card_msg) => match card_msg {
                CardMessage::OpenBook(_)
                | CardMessage::ReadNow(_)
                | CardMessage::OpenDetails(_)
                | CardMessage::MarkRead(_) => {
                    self.handle_library_message(LibraryMessage::CardAction(card_msg))
                }
                CardMessage::ToggleFavorite(id) => {
                    if let AppView::Favorites(ref mut fav) = self.view {
                        let _ = fav.update(FavoritesMessage::Card(CardMessage::ToggleFavorite(id)));
                        self.shell_state.favorites_count = fav.series_list.len();
                    } else {
                        let _ = self.db.toggle_series_favorite(id);
                        self.refresh_favorites_count();
                    }
                    Task::none()
                }
                CardMessage::OpenOnline(manga_id) => {
                    self.handle_browse_message(BrowseMessage::MangaSelected(manga_id))
                }
            },
            other => {
                if let AppView::Favorites(ref mut fav) = self.view {
                    let task = fav.update(other).map(AppMessage::Favorites);
                    self.shell_state.favorites_count = fav.series_list.len();
                    task
                } else {
                    Task::none()
                }
            }
        }
    }

    // ========================================================================
    // SETTINGS ACTIONS
    // ========================================================================
    fn handle_settings_message(&mut self, set_msg: SettingsMessage) -> Task<AppMessage> {
        match set_msg {
            SettingsMessage::DownloadDirSelected(ref path) => {
                self.downloader.set_download_dir(path.clone());
                let _ = self.db.set_setting("download_dir", &path.to_string_lossy());
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            SettingsMessage::SetLanguage(ref lang) => {
                let trimmed = lang.trim();
                if !trimmed.is_empty() {
                    self.preferred_language = trimmed.to_string();
                    self.mangadex.set_preferred_language(&self.preferred_language);
                    let _ = self
                        .db
                        .set_setting("preferred_language", &self.preferred_language);
                }
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            SettingsMessage::SetReadingDirection(dir) => {
                self.reading_direction = dir;
                let dir_val = match dir {
                    ReadingDirection::RightToLeft => "rtl",
                    ReadingDirection::LeftToRight => "ltr",
                };
                let _ = self.db.set_setting("reading_direction", dir_val);
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            SettingsMessage::SetConcurrentDownloads(limit) => {
                let clamped = limit.clamp(1, 8);
                self.concurrent_downloads = clamped;
                self.downloader.set_concurrent_downloads(clamped);
                let _ = self
                    .db
                    .set_setting("concurrent_downloads", &clamped.to_string());
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            SettingsMessage::SetInvertArrowKeys(invert) => {
                self.invert_arrow_keys = invert;
                let _ = self
                    .db
                    .set_setting("invert_arrow_keys", if invert { "true" } else { "false" });
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            other => {
                if let AppView::Settings(ref mut view) = self.view {
                    view.update(other).map(AppMessage::Settings)
                } else {
                    Task::none()
                }
            }
        }
    }

    // ========================================================================
    // BOOK OPENED HANDLER
    // ========================================================================
    fn handle_book_opened(
        &mut self,
        book: BookMetadata,
        container: Arc<dyn BookContainer>,
    ) -> Task<AppMessage> {
        let prefs = self.pending_reader_prefs.take();
        self.release_active_reader_handles();

        let book_id = book.id.unwrap_or(0);

        if book.cover_path.is_none() && book_id > 0 {
            if let Ok(Some(cover_bytes)) = container.load_cover_bytes() {
                let _ = self.db.save_cover(book_id, &cover_bytes);
            }
        }

        match book.format {
            BookFormat::Cbz => {
                let total_pages = container.page_count();
                let initial_page = book.last_page.min(total_pages.saturating_sub(1));
                let pipeline = PagePipeline::new(container.clone());
                let mut reader = MangaReader::new(book_id, total_pages, initial_page)
                    .with_settings(self.reading_direction, self.invert_arrow_keys);
                reader.apply_reader_preferences(
                    self.reader_layout,
                    self.reader_fit_mode,
                    self.long_strip_padding,
                    self.auto_crop_margins,
                );
                reader.is_fullscreen = self.fullscreen;
                if let Some(p) = prefs {
                    apply_reader_prefs(&mut reader, p);
                }

                self.view = AppView::Manga {
                    reader,
                    container,
                    pipeline,
                    book_id,
                    total_pages,
                };

                self.ensure_pages_loaded()
            }
            BookFormat::Epub => {
                let total_spines = container.page_count();
                let initial_spine = book.last_page.min(total_spines.saturating_sub(1));
                let toc = container.toc();
                let reader = EpubReader::new(book_id, total_spines, initial_spine, toc);

                self.view = AppView::Epub {
                    reader,
                    container: container.clone(),
                    book_id,
                    local_chapter_id: None,
                    total_spines,
                };

                let gen = self.load_generation;
                let cont_clone = container.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || cont_clone.load_epub_spine(initial_spine))
                            .await
                            .map_err(|e| anyhow::anyhow!("Epub spine task failed: {}", e))?
                    },
                    move |res| match res {
                        Ok(item) => AppMessage::EpubSpineLoaded {
                            generation: gen,
                            item,
                        },
                        Err(e) => AppMessage::OperationFailed(e.to_string()),
                    },
                )
            }
            BookFormat::Cbr | BookFormat::Pdf => {
                self.update(AppMessage::OperationFailed(format!(
                    "{} format is not currently supported",
                    book.format.as_str()
                )))
            }
        }
    }

    // ========================================================================
    // REMOTE STREAMING ACTIONS
    // ========================================================================
    fn stream_remote_chapter(
        &mut self,
        manga_id: String,
        manga_title: String,
        cover_url: String,
        all_chapters: Vec<types::ChapterItem>,
        target_index: usize,
        initial_page: Option<usize>,
    ) -> Task<AppMessage> {
        if target_index >= all_chapters.len() {
            return Task::none();
        }
        let ch = all_chapters[target_index].clone();
        if let Some(url) = ch.external_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
            open_url_in_browser(url);
            self.pending_reader_prefs = None;
            self.shell_state.error_banner = Some(format!(
                "Chapter {} is hosted externally ({}) — opened in your default browser.",
                ch.chapter_number, url
            ));
            return Task::none();
        }

        let chapter_id = ch.id.clone();
        let chapter_number = ch.chapter_number.clone();

        // Promote matching pre-fetched next-chapter staging cache immediately if available
        if let Some(staged) = self.next_chapter_staging.take() {
            if staged.chapter_id == chapter_id {
                let prefs = self.pending_reader_prefs.take();
                self.release_active_reader_handles();
                self.active_remote_cover_url = cover_url.clone();

                let total_pages = staged.container.page_count();
                let start_page = if let Some(p) = initial_page {
                    p.min(total_pages.saturating_sub(1))
                } else {
                    self.db
                        .get_online_chapter_progress(&chapter_id)
                        .ok()
                        .flatten()
                        .map(|entry| entry.page_index.min(total_pages.saturating_sub(1)))
                        .unwrap_or(0)
                };

                let chapter_title = all_chapters
                    .get(target_index)
                    .map(|c| c.title.clone())
                    .unwrap_or_default();

                let _ = self.db.upsert_online_history(&db::OnlineHistoryEntry {
                    id: 0,
                    manga_id: manga_id.clone(),
                    manga_title: manga_title.clone(),
                    cover_url,
                    chapter_id: chapter_id.clone(),
                    chapter_number: chapter_number.clone(),
                    chapter_title,
                    page_index: start_page,
                    total_pages,
                    updated_at: 0,
                });

                let pipeline = PagePipeline::new(staged.container.clone());
                let mut reader = MangaReader::new(0, total_pages, start_page)
                    .with_settings(self.reading_direction, self.invert_arrow_keys)
                    .with_chapter_info(ui::manga::StreamChapterInfo {
                        manga_id,
                        manga_title,
                        chapter_id,
                        chapter_number,
                        all_chapters,
                        chapter_index: target_index,
                    });
                reader.apply_reader_preferences(
                    self.reader_layout,
                    self.reader_fit_mode,
                    self.long_strip_padding,
                    self.auto_crop_margins,
                );
                reader.is_fullscreen = self.fullscreen;
                if let Some(p) = prefs {
                    apply_reader_prefs(&mut reader, p);
                }

                // Promote pre-decoded pages directly into the new reader
                for page in staged.pages {
                    if page.auto_cropped == reader.auto_crop_margins {
                        let _ = reader.update(MangaMessage::PageLoaded(page));
                    }
                }

                self.view = AppView::Manga {
                    reader,
                    container: staged.container,
                    pipeline,
                    book_id: 0,
                    total_pages,
                };

                return self.ensure_pages_loaded();
            }
        }

        self.load_generation = self.load_generation.wrapping_add(1);
        let gen = self.load_generation;

        Task::perform(
            async move {
                formats::RemoteChapterContainer::open(&chapter_id, false)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |res| match res {
                Ok(container) => AppMessage::RemoteChapterOpened {
                    generation: gen,
                    manga_id: manga_id.clone(),
                    manga_title: manga_title.clone(),
                    cover_url: cover_url.clone(),
                    chapter_id: ch.id.clone(),
                    chapter_number: chapter_number.clone(),
                    all_chapters: all_chapters.clone(),
                    chapter_index: target_index,
                    container: Arc::new(container),
                    initial_page,
                },
                Err(e) => AppMessage::OperationFailed(format!("Streaming error: {}", e)),
            },
        )
    }

    fn open_local_chapter(
        &mut self,
        chapter: db::DbChapter,
        all_chapters: Vec<db::DbChapter>,
        chapter_index: usize,
        series_title: String,
        initial_page: Option<usize>,
    ) -> Task<AppMessage> {
        let staging_key = local_chapter_staging_key(&chapter.file_path);
        if let Some(staged) = self.next_chapter_staging.take() {
            if staged.chapter_id == staging_key {
                let prefs = self.pending_reader_prefs.take();
                self.release_active_reader_handles();

                let total_pages = staged.container.page_count();
                let start_page = if let Some(p) = initial_page {
                    p.min(total_pages.saturating_sub(1))
                } else {
                    chapter.current_page.min(total_pages.saturating_sub(1))
                };
                let pipeline = PagePipeline::new(staged.container.clone());
                let mut reader = MangaReader::new(0, total_pages, start_page)
                    .with_settings(self.reading_direction, self.invert_arrow_keys)
                    .with_local_chapter_info(ui::manga::LocalChapterInfo {
                        series_id: chapter.series_id,
                        series_title,
                        chapter_index,
                        all_chapters,
                    });
                reader.apply_reader_preferences(
                    self.reader_layout,
                    self.reader_fit_mode,
                    self.long_strip_padding,
                    self.auto_crop_margins,
                );
                reader.is_fullscreen = self.fullscreen;
                if let Some(p) = prefs {
                    apply_reader_prefs(&mut reader, p);
                }

                for page in staged.pages {
                    if page.auto_cropped == reader.auto_crop_margins {
                        let _ = reader.update(MangaMessage::PageLoaded(page));
                    }
                }

                self.view = AppView::Manga {
                    reader,
                    container: staged.container,
                    pipeline,
                    book_id: 0,
                    total_pages,
                };

                return self.ensure_pages_loaded();
            }
        }

        self.load_generation = self.load_generation.wrapping_add(1);
        let gen = self.load_generation;
        let path = chapter.file_path.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || formats::open_book(&path))
                    .await
                    .map_err(|e| anyhow::anyhow!("Spawn blocking failed: {}", e))?
            },
            move |result| match result {
                Ok((container, format)) => AppMessage::LocalChapterOpened {
                    generation: gen,
                    chapter: chapter.clone(),
                    all_chapters: all_chapters.clone(),
                    chapter_index,
                    series_title: series_title.clone(),
                    container: Arc::from(container),
                    format,
                    initial_page,
                },
                Err(e) => AppMessage::OperationFailed(format!("Local chapter open error: {}", e)),
            },
        )
    }

    // ========================================================================
    // MANGA VIEWER ACTIONS
    // ========================================================================
    fn handle_manga_message(&mut self, manga_msg: MangaMessage) -> Task<AppMessage> {
        match manga_msg {
            MangaMessage::BackToLibrary => {
                let is_remote = matches!(
                    &self.view,
                    AppView::Manga { reader, .. } if reader.chapter_info.is_some()
                );
                self.release_active_reader_handles();
                if is_remote {
                    return self.update(AppMessage::Shell(ShellMessage::TabSelected(NavTab::Home)));
                }
                let library = Library::new(Some(self.db.clone()));
                self.shell_state.current_tab = NavTab::Library;
                self.view = AppView::Library(library);
                Task::none()
            }
            MangaMessage::ToggleFullscreen => {
                self.update(AppMessage::ToggleFullscreen)
            }
            MangaMessage::NextChapter => {
                enum NextTarget {
                    Remote {
                        manga_id: String,
                        manga_title: String,
                        all_chapters: Vec<types::ChapterItem>,
                        target_index: usize,
                    },
                    Local {
                        chapter: db::DbChapter,
                        all_chapters: Vec<db::DbChapter>,
                        chapter_index: usize,
                        series_title: String,
                    },
                }

                let captured = if let AppView::Manga { reader, .. } = &self.view {
                    let prefs = capture_reader_prefs(reader);
                    if let Some(ref info) = reader.chapter_info {
                        if info.chapter_index + 1 < info.all_chapters.len() {
                            Some((
                                prefs,
                                NextTarget::Remote {
                                    manga_id: info.manga_id.clone(),
                                    manga_title: info.manga_title.clone(),
                                    all_chapters: info.all_chapters.clone(),
                                    target_index: info.chapter_index + 1,
                                },
                            ))
                        } else {
                            None
                        }
                    } else if let Some(ref local) = reader.local_chapter_info {
                        if local.chapter_index + 1 < local.all_chapters.len() {
                            Some((
                                prefs,
                                NextTarget::Local {
                                    chapter: local.all_chapters[local.chapter_index + 1].clone(),
                                    all_chapters: local.all_chapters.clone(),
                                    chapter_index: local.chapter_index + 1,
                                    series_title: local.series_title.clone(),
                                },
                            ))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some((prefs, target)) = captured {
                    self.persist_active_manga_progress();
                    self.pending_reader_prefs = Some(prefs);
                    let cover_url = self.active_remote_cover_url.clone();
                    match target {
                        NextTarget::Remote {
                            manga_id,
                            manga_title,
                            all_chapters,
                            target_index,
                        } => self.stream_remote_chapter(
                            manga_id,
                            manga_title,
                            cover_url,
                            all_chapters,
                            target_index,
                            Some(0),
                        ),
                        NextTarget::Local {
                            chapter,
                            all_chapters,
                            chapter_index,
                            series_title,
                        } => self.open_local_chapter(
                            chapter,
                            all_chapters,
                            chapter_index,
                            series_title,
                            Some(0),
                        ),
                    }
                } else {
                    Task::none()
                }
            }
            MangaMessage::PrevChapter => {
                enum PrevTarget {
                    Remote {
                        manga_id: String,
                        manga_title: String,
                        all_chapters: Vec<types::ChapterItem>,
                        target_index: usize,
                    },
                    Local {
                        chapter: db::DbChapter,
                        all_chapters: Vec<db::DbChapter>,
                        chapter_index: usize,
                        series_title: String,
                    },
                }

                let captured = if let AppView::Manga { reader, .. } = &self.view {
                    let prefs = capture_reader_prefs(reader);
                    if let Some(ref info) = reader.chapter_info {
                        if info.chapter_index > 0 {
                            Some((
                                prefs,
                                PrevTarget::Remote {
                                    manga_id: info.manga_id.clone(),
                                    manga_title: info.manga_title.clone(),
                                    all_chapters: info.all_chapters.clone(),
                                    target_index: info.chapter_index - 1,
                                },
                            ))
                        } else {
                            None
                        }
                    } else if let Some(ref local) = reader.local_chapter_info {
                        if local.chapter_index > 0 {
                            Some((
                                prefs,
                                PrevTarget::Local {
                                    chapter: local.all_chapters[local.chapter_index - 1].clone(),
                                    all_chapters: local.all_chapters.clone(),
                                    chapter_index: local.chapter_index - 1,
                                    series_title: local.series_title.clone(),
                                },
                            ))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some((prefs, target)) = captured {
                    self.persist_active_manga_progress();
                    self.pending_reader_prefs = Some(prefs);
                    let cover_url = self.active_remote_cover_url.clone();
                    match target {
                        PrevTarget::Remote {
                            manga_id,
                            manga_title,
                            all_chapters,
                            target_index,
                        } => self.stream_remote_chapter(
                            manga_id,
                            manga_title,
                            cover_url,
                            all_chapters,
                            target_index,
                            Some(usize::MAX),
                        ),
                        PrevTarget::Local {
                            chapter,
                            all_chapters,
                            chapter_index,
                            series_title,
                        } => self.open_local_chapter(
                            chapter,
                            all_chapters,
                            chapter_index,
                            series_title,
                            Some(usize::MAX),
                        ),
                    }
                } else {
                    Task::none()
                }
            }
            MangaMessage::NextPage => {
                let should_advance_chapter = matches!(
                    &self.view,
                    AppView::Manga { reader, .. } if reader.is_at_end() && reader.has_next_chapter()
                );
                if should_advance_chapter {
                    return self.update(AppMessage::Manga(MangaMessage::NextChapter));
                }
                if let AppView::Manga { reader, .. } = &mut self.view {
                    let _ = reader.update(manga_msg);
                } else {
                    return Task::none();
                }
                self.persist_active_manga_progress();
                self.ensure_pages_loaded()
            }
            MangaMessage::PrevPage => {
                let should_prev_chapter = matches!(
                    &self.view,
                    AppView::Manga { reader, .. } if reader.is_at_start() && reader.has_prev_chapter()
                );
                if should_prev_chapter {
                    return self.update(AppMessage::Manga(MangaMessage::PrevChapter));
                }
                if let AppView::Manga { reader, .. } = &mut self.view {
                    let _ = reader.update(manga_msg);
                } else {
                    return Task::none();
                }
                self.persist_active_manga_progress();
                self.ensure_pages_loaded()
            }
            _ => {
                let is_crop_toggle = matches!(manga_msg, MangaMessage::ToggleAutoCropMargins);
                let is_pref_change = matches!(
                    manga_msg,
                    MangaMessage::ToggleSpreadMode
                        | MangaMessage::SetLayout(_)
                        | MangaMessage::ToggleLongStrip
                        | MangaMessage::SetZoom(_)
                        | MangaMessage::SetFitMode(_)
                        | MangaMessage::SetLongStripPadding(_)
                        | MangaMessage::ToggleAutoCropMargins
                );

                if let AppView::Manga {
                    reader, pipeline, ..
                } = &mut self.view
                {
                    let _ = reader.update(manga_msg);
                    if is_crop_toggle {
                        pipeline.clear_cache();
                    }
                    if is_pref_change {
                        self.reader_layout = reader.layout;
                        self.reader_fit_mode = reader.fit_mode;
                        self.long_strip_padding = reader.long_strip_padding;
                        self.auto_crop_margins = reader.auto_crop_margins;
                        let _ = self
                            .db
                            .set_setting("reader_layout", self.reader_layout.as_setting_str());
                        let _ = self
                            .db
                            .set_setting("reader_fit_mode", self.reader_fit_mode.as_setting_str());
                        let _ = self.db.set_setting(
                            "long_strip_padding",
                            &format!("{:.1}", self.long_strip_padding),
                        );
                        let _ = self.db.set_setting(
                            "auto_crop_margins",
                            if self.auto_crop_margins { "true" } else { "false" },
                        );
                    }
                } else {
                    return Task::none();
                }

                if is_crop_toggle {
                    self.next_chapter_staging = None;
                    self.next_chapter_prefetch_inflight = None;
                }

                self.persist_active_manga_progress();
                self.ensure_pages_loaded()
            }
        }
    }

    fn ensure_pages_loaded(&mut self) -> Task<AppMessage> {
        let gen = self.load_generation;
        let mut tasks = Vec::new();
        let mut all_visible_loaded = true;

        if let AppView::Manga {
            reader,
            pipeline,
            ..
        } = &mut self.view
        {
            let current = reader.current_page;
            let auto_crop = reader.auto_crop_margins;
            pipeline.request_window_prefetch_with_crop(current, auto_crop);

            let needed = reader.pages_to_display();
            for idx in needed {
                let has_matching = reader
                    .page_data_for(idx)
                    .is_some_and(|p| p.auto_cropped == auto_crop);
                if !has_matching {
                    if let Some(cached) = pipeline.get_cached_page_with_crop(idx, auto_crop) {
                        let _ = reader.update(MangaMessage::PageLoaded(cached));
                    } else {
                        all_visible_loaded = false;
                        let pipe = pipeline.clone();
                        tasks.push(Task::perform(
                            async move { pipe.load_page_with_crop(idx, auto_crop).await },
                            move |res| match res {
                                Ok(data) => AppMessage::PageDataLoaded {
                                    generation: gen,
                                    page: data,
                                },
                                Err(e) => AppMessage::OperationFailed(format!(
                                    "Failed to load page {}: {}",
                                    idx + 1,
                                    e
                                )),
                            },
                        ));
                    }
                }
            }
        } else {
            return Task::none();
        }

        if all_visible_loaded {
            tasks.push(self.schedule_background_prefetch());
        } else {
            tasks.push(self.maybe_stage_next_chapter());
        }

        Task::batch(tasks)
    }

    /// Asynchronously pre-fetch and pre-decode the next 2-3 pages without blocking the active page,
    /// and stage the first 2-3 pages of the next chapter when near the end.
    fn schedule_background_prefetch(&mut self) -> Task<AppMessage> {
        let gen = self.load_generation;
        let mut tasks = Vec::new();

        if let AppView::Manga {
            reader,
            pipeline,
            ..
        } = &mut self.view
        {
            let auto_crop = reader.auto_crop_margins;
            let prefetch_indices = reader.prefetch_page_indices();

            for idx in prefetch_indices {
                let has_matching = reader
                    .page_data_for(idx)
                    .is_some_and(|p| p.auto_cropped == auto_crop);
                if has_matching {
                    continue;
                }
                if let Some(cached) = pipeline.get_cached_page_with_crop(idx, auto_crop) {
                    let _ = reader.update(MangaMessage::PageLoaded(cached));
                } else {
                    let pipe = pipeline.clone();
                    tasks.push(Task::perform(
                        async move { pipe.load_page_with_crop(idx, auto_crop).await },
                        move |res| match res {
                            Ok(data) => AppMessage::PageDataLoaded {
                                generation: gen,
                                page: data,
                            },
                            Err(_) => AppMessage::NextChapterPrefetchFailed,
                        },
                    ));
                }
            }
        }

        tasks.push(self.maybe_stage_next_chapter());
        Task::batch(tasks)
    }

    /// When within the last 2-3 pages of the current chapter, silently pre-fetch and pre-decode
    /// the first 2-3 pages of the next chapter into the bounded staging cache.
    fn maybe_stage_next_chapter(&mut self) -> Task<AppMessage> {
        let gen = self.load_generation;
        let (is_near_end, auto_crop, remote_next, local_next) =
            if let AppView::Manga { reader, .. } = &self.view {
                let remote_next = reader.chapter_info.as_ref().and_then(|info| {
                    info.all_chapters.get(info.chapter_index + 1).and_then(|ch| {
                        if ch.external_url.as_deref().is_some_and(|u| !u.trim().is_empty()) {
                            None
                        } else {
                            Some(ch.id.clone())
                        }
                    })
                });
                let local_next = reader.local_chapter_info.as_ref().and_then(|local| {
                    local
                        .all_chapters
                        .get(local.chapter_index + 1)
                        .and_then(|ch| {
                            if BookFormat::from_path(&ch.file_path) == Some(BookFormat::Cbz) {
                                Some(ch.file_path.clone())
                            } else {
                                None
                            }
                        })
                });
                (
                    reader.is_near_chapter_end(),
                    reader.auto_crop_margins,
                    remote_next,
                    local_next,
                )
            } else {
                return Task::none();
            };

        if !is_near_end {
            return Task::none();
        }

        if let Some(next_chapter_id) = remote_next {
            let already_staged = self
                .next_chapter_staging
                .as_ref()
                .is_some_and(|s| s.chapter_id == next_chapter_id && s.generation == gen);
            let already_inflight = self
                .next_chapter_prefetch_inflight
                .as_ref()
                .is_some_and(|(id, g)| id == &next_chapter_id && *g == gen);

            if already_staged || already_inflight {
                return Task::none();
            }

            self.next_chapter_prefetch_inflight = Some((next_chapter_id.clone(), gen));
            let ch_id_task = next_chapter_id.clone();

            return Task::perform(
                async move {
                    let container =
                        formats::RemoteChapterContainer::open(&ch_id_task, false).await?;
                    let arc_container: Arc<dyn BookContainer> = Arc::new(container);
                    let total = arc_container.page_count();
                    let prefetch_count = total.min(3);
                    let mut pages = Vec::with_capacity(prefetch_count);
                    for idx in 0..prefetch_count {
                        let cont = arc_container.clone();
                        let decoded = tokio::task::spawn_blocking(move || {
                            PagePipeline::decode_page_from_container(&*cont, idx, auto_crop)
                        })
                        .await;
                        if let Ok(Ok(page)) = decoded {
                            pages.push(page);
                        }
                    }
                    Ok::<(Arc<dyn BookContainer>, Vec<PageData>), anyhow::Error>((
                        arc_container,
                        pages,
                    ))
                },
                move |res| match res {
                    Ok((container, pages)) => AppMessage::NextChapterStaged {
                        generation: gen,
                        chapter_id: next_chapter_id.clone(),
                        container,
                        pages,
                    },
                    Err(_) => AppMessage::NextChapterPrefetchFailed,
                },
            );
        }

        if let Some(next_path) = local_next {
            let staging_key = local_chapter_staging_key(&next_path);
            let already_staged = self
                .next_chapter_staging
                .as_ref()
                .is_some_and(|s| s.chapter_id == staging_key && s.generation == gen);
            let already_inflight = self
                .next_chapter_prefetch_inflight
                .as_ref()
                .is_some_and(|(id, g)| id == &staging_key && *g == gen);

            if already_staged || already_inflight {
                return Task::none();
            }

            self.next_chapter_prefetch_inflight = Some((staging_key.clone(), gen));
            return Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let (container, _fmt) = formats::open_book(&next_path)?;
                        let arc_container: Arc<dyn BookContainer> = Arc::from(container);
                        let total = arc_container.page_count();
                        let prefetch_count = total.min(3);
                        let mut pages = Vec::with_capacity(prefetch_count);
                        for idx in 0..prefetch_count {
                            if let Ok(page) = PagePipeline::decode_page_from_container(
                                &*arc_container,
                                idx,
                                auto_crop,
                            ) {
                                pages.push(page);
                            }
                        }
                        Ok::<(Arc<dyn BookContainer>, Vec<PageData>), anyhow::Error>((
                            arc_container,
                            pages,
                        ))
                    })
                    .await
                    .map_err(|e| anyhow::anyhow!("Next chapter staging join error: {e}"))?
                },
                move |res| match res {
                    Ok((container, pages)) => AppMessage::NextChapterStaged {
                        generation: gen,
                        chapter_id: staging_key.clone(),
                        container,
                        pages,
                    },
                    Err(_) => AppMessage::NextChapterPrefetchFailed,
                },
            );
        }

        Task::none()
    }

    // ========================================================================
    // EPUB VIEWER ACTIONS
    // ========================================================================
    fn handle_epub_message(&mut self, epub_msg: EpubMessage) -> Task<AppMessage> {
        match epub_msg {
            EpubMessage::BackToLibrary => {
                self.release_active_reader_handles();
                let library = Library::new(Some(self.db.clone()));
                self.shell_state.current_tab = NavTab::Library;
                self.view = AppView::Library(library);
                Task::none()
            }
            _ => {
                let gen = self.load_generation;
                if let AppView::Epub {
                    reader,
                    container,
                    book_id,
                    local_chapter_id,
                    total_spines,
                } = &mut self.view
                {
                    let prev_spine = reader.current_spine;
                    let _ = reader.update(epub_msg);
                    let new_spine = reader.current_spine;
                    let b_id = *book_id;
                    let ch_id = *local_chapter_id;
                    let total = *total_spines;

                    if b_id > 0 {
                        let _ = self.db.update_progress(b_id, new_spine, total);
                    }
                    if let Some(ch_id) = ch_id {
                        let _ = self.db.update_chapter_progress(ch_id, new_spine, total);
                    }

                    if prev_spine != new_spine || reader.current_content.is_none() {
                        let cont = container.clone();
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || cont.load_epub_spine(new_spine))
                                    .await
                                    .map_err(|e| anyhow::anyhow!("Spine load failed: {}", e))?
                            },
                            move |res| match res {
                                Ok(item) => AppMessage::EpubSpineLoaded {
                                    generation: gen,
                                    item,
                                },
                                Err(e) => AppMessage::OperationFailed(e.to_string()),
                            },
                        )
                    } else {
                        Task::none()
                    }
                } else {
                    Task::none()
                }
            }
        }
    }

    fn release_active_reader_handles(&mut self) {
        self.load_generation = self.load_generation.wrapping_add(1);
        self.pending_reader_prefs = None;
        self.next_chapter_staging = None;
        self.next_chapter_prefetch_inflight = None;
        self.active_remote_cover_url.clear();
        if let AppView::Manga { pipeline, reader, .. } = &mut self.view {
            pipeline.clear_cache();
            reader.clear_cached_handles();
        }
    }

    // ========================================================================
    // VIEW RENDERING WITH SHELL
    // ========================================================================
    pub fn view(&self) -> Element<'_, AppMessage> {
        match &self.view {
            // Reader modes render full screen without the outer shell
            AppView::Manga { reader, .. } => reader.view().map(AppMessage::Manga),
            AppView::Epub { reader, .. } => reader.view().map(AppMessage::Epub),

            // Desktop application tabs wrapped in persistent shell
            AppView::Library(library) => {
                let content = library.view().map(AppMessage::Library);
                view_shell(&self.shell_state, content, AppMessage::Shell)
            }
            AppView::Browse(browse) => {
                let content = browse.view().map(AppMessage::Browse);
                view_shell(&self.shell_state, content, AppMessage::Shell)
            }
            AppView::Detail(detail) => {
                let content = detail.view().map(AppMessage::Detail);
                view_shell(&self.shell_state, content, AppMessage::Shell)
            }
            AppView::Downloads(downloads) => {
                let content = downloads.view().map(AppMessage::Downloads);
                view_shell(&self.shell_state, content, AppMessage::Shell)
            }
            AppView::Favorites(favorites) => {
                let content = favorites.view().map(AppMessage::Favorites);
                view_shell(&self.shell_state, content, AppMessage::Shell)
            }
            AppView::Settings(settings) => {
                let content = settings.view().map(AppMessage::Settings);
                view_shell(&self.shell_state, content, AppMessage::Shell)
            }
        }
    }
}

fn capture_reader_prefs(reader: &MangaReader) -> ReaderViewPrefs {
    ReaderViewPrefs {
        layout: reader.layout,
        spread_mode: reader.spread_mode,
        fit_mode: reader.fit_mode,
        zoom_mode: reader.zoom_mode,
        long_strip_padding: reader.long_strip_padding,
        auto_crop_margins: reader.auto_crop_margins,
        direction: reader.direction,
        show_osd: reader.show_osd,
        is_fullscreen: reader.is_fullscreen,
    }
}

fn apply_reader_prefs(reader: &mut MangaReader, prefs: ReaderViewPrefs) {
    reader.layout = prefs.layout;
    reader.spread_mode = prefs.spread_mode;
    reader.fit_mode = prefs.fit_mode;
    reader.zoom_mode = prefs.zoom_mode;
    reader.long_strip_padding = prefs.long_strip_padding;
    reader.auto_crop_margins = prefs.auto_crop_margins;
    reader.direction = prefs.direction;
    reader.show_osd = prefs.show_osd;
    reader.is_fullscreen = prefs.is_fullscreen;
}

fn local_chapter_staging_key(path: &std::path::Path) -> String {
    format!("local:{}", path.display())
}

fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}
