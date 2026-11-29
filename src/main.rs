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
        total_spines: usize,
    },
}

pub struct SolsticeApp {
    db: Database,
    downloader: Downloader,
    source_registry: SourceRegistry,
    shell_state: ShellState,
    view: AppView,
    fullscreen: bool,
    active_window_id: Option<window::Id>,
    covers_dir: PathBuf,
    preferred_language: String,
    reading_direction: ReadingDirection,
    concurrent_downloads: usize,
    invert_arrow_keys: bool,
    theme_mode: ui::theme::ThemeMode,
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
        book: BookMetadata,
        container: Arc<dyn BookContainer>,
    },
    RemoteChapterOpened {
        manga_id: String,
        manga_title: String,
        chapter_id: String,
        chapter_number: String,
        all_chapters: Vec<types::ChapterItem>,
        chapter_index: usize,
        container: Arc<dyn BookContainer>,
    },
    LocalChapterOpened {
        chapter: db::DbChapter,
        all_chapters: Vec<db::DbChapter>,
        chapter_index: usize,
        series_title: String,
        container: Arc<dyn BookContainer>,
        initial_page: Option<usize>,
    },
    PageDataLoaded(PageData),
    EpubSpineLoaded(types::EpubSpineItem),
    PopularLoaded(Result<Vec<MangaItem>, String>),
    MangaDetailLoaded(Result<(MangaDetail, Option<PathBuf>), String>),
    CoverCached {
        manga_id: String,
        path: PathBuf,
    },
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
            Self::PageDataLoaded(p) => write!(f, "PageDataLoaded({})", p.page_index),
            Self::EpubSpineLoaded(s) => write!(f, "EpubSpineLoaded({})", s.index),
            Self::PopularLoaded(_) => write!(f, "PopularLoaded"),
            Self::MangaDetailLoaded(_) => write!(f, "MangaDetailLoaded"),
            Self::CoverCached { manga_id, .. } => write!(f, "CoverCached({})", manga_id),
            Self::OperationFailed(e) => write!(f, "OperationFailed({})", e),
        }
    }
}

// ============================================================================
// APPLICATION INITIALIZATION & MAIN
// ============================================================================

fn main() -> iced::Result {
    iced::application("✦ SOLSTICE ✦", SolsticeApp::update, SolsticeApp::view)
        .theme(SolsticeApp::theme)
        .subscription(SolsticeApp::subscription)
        .window(window::Settings {
            size: iced::Size::new(1320.0, 860.0),
            min_size: Some(iced::Size::new(900.0, 620.0)),
            decorations: false,
            resizable: true,
            ..Default::default()
        })
        .run_with(SolsticeApp::boot)
}

impl SolsticeApp {
    pub fn theme(&self) -> Theme {
        ui::theme::create_iced_theme(self.theme_mode)
    }

    pub fn boot() -> (Self, Task<AppMessage>) {
        let db = Database::open(None).unwrap_or_else(|e| {
            eprintln!("Warning: could not open database file, using in-memory: {}", e);
            Database::open_in_memory().expect("in-memory db must succeed")
        });

        let covers_dir = db.covers_dir().to_path_buf();
        let download_dir = if let Some(proj_dirs) = directories::ProjectDirs::from("com", "solstice", "solstice") {
            proj_dirs.data_dir().join("downloads")
        } else {
            PathBuf::from("./downloads")
        };

        let downloader = Downloader::new(db.clone(), download_dir);
        let source_registry = SourceRegistry::new();
        let library = Library::new(Some(db.clone()));

        let theme_mode = db
            .get_setting("theme_mode")
            .ok()
            .flatten()
            .and_then(|s| ui::theme::ThemeMode::from_str_opt(&s))
            .unwrap_or(ui::theme::ThemeMode::Dark);

        let invert_arrow_keys = db
            .get_setting("invert_arrow_keys")
            .ok()
            .flatten()
            .map(|s| s == "true" || s == "1")
            .unwrap_or(false);

        let shell_state = ShellState {
            current_tab: NavTab::Home,
            favorites_count: library.series_list.iter().filter(|s| s.series.is_favorite).count(),
            dark_mode: theme_mode.is_dark(),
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
            shell_state,
            view: AppView::Browse(browse),
            fullscreen: false,
            active_window_id: None,
            covers_dir,
            preferred_language: "en".to_string(),
            reading_direction: ReadingDirection::RightToLeft,
            concurrent_downloads: 4,
            invert_arrow_keys,
            theme_mode,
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

                if let AppView::Library(ref lib) = self.view {
                    self.shell_state.favorites_count = lib.series_list.iter().filter(|s| s.series.is_favorite).count();
                }

                if let AppView::Downloads(ref mut dl_view) = self.view {
                    dl_view.tasks = self.downloader.get_tasks();
                }
                Task::none()
            }

            // Fullscreen Toggling
            AppMessage::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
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
            AppMessage::BookOpened { book, container } => {
                self.handle_book_opened(book, container)
            }

            // Asynchronous Remote Chapter Opened (Streaming)
            AppMessage::RemoteChapterOpened {
                manga_id,
                manga_title,
                chapter_id,
                chapter_number,
                all_chapters,
                chapter_index,
                container,
            } => {
                let total_pages = container.page_count();
                let pipeline = PagePipeline::new(container.clone());
                let reader = MangaReader::new(0, total_pages, 0).with_chapter_info(
                    ui::manga::StreamChapterInfo {
                        manga_id,
                        manga_title,
                        chapter_id,
                        chapter_number,
                        all_chapters,
                        chapter_index,
                    },
                );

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
                chapter,
                all_chapters,
                chapter_index,
                series_title,
                container,
                initial_page,
            } => {
                let total_pages = container.page_count();
                let start_page = if let Some(p) = initial_page {
                    p.min(total_pages.saturating_sub(1))
                } else {
                    chapter.current_page.min(total_pages.saturating_sub(1))
                };
                let pipeline = PagePipeline::new(container.clone());
                let reader = MangaReader::new(0, total_pages, start_page).with_local_chapter_info(
                    ui::manga::LocalChapterInfo {
                        series_id: chapter.series_id,
                        series_title,
                        chapter_index,
                        all_chapters,
                    },
                );

                self.view = AppView::Manga {
                    reader,
                    container,
                    pipeline,
                    book_id: 0,
                    total_pages,
                };

                self.ensure_pages_loaded()
            }

            // Asynchronously Loaded Page Data
            AppMessage::PageDataLoaded(page_data) => {
                if let AppView::Manga { reader, .. } = &mut self.view {
                    let _ = reader.update(MangaMessage::PageLoaded(page_data));
                }
                Task::none()
            }

            // Asynchronously Loaded EPUB Spine Item
            AppMessage::EpubSpineLoaded(spine_item) => {
                if let AppView::Epub { reader, .. } = &mut self.view {
                    let _ = reader.update(EpubMessage::SpineLoaded(spine_item));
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

                        // Background fetch covers
                        let mut cover_tasks = Vec::new();
                        let provider = Arc::new(MangaDexProvider::new());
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
                                        Err(_) => AppMessage::OperationFailed("Cover download failed".into()),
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

            // Manga Detail Loaded
            AppMessage::MangaDetailLoaded(result) => {
                match result {
                    Ok((detail, cached_cover)) => {
                        self.view = AppView::Detail(DetailView::new(detail, cached_cover));
                    }
                    Err(e) => eprintln!("Failed to load manga details: {}", e),
                }
                Task::none()
            }

            // Operation Failed
            AppMessage::OperationFailed(err) => {
                eprintln!("Operation failed: {}", err);
                Task::none()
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
                        self.shell_state.favorites_count = library.series_list.iter().filter(|s| s.series.is_favorite).count();
                        self.view = AppView::Library(library);
                        Task::none()
                    }
                    NavTab::Favorites => {
                        let favorites = FavoritesView::new(Some(self.db.clone()));
                        self.shell_state.favorites_count = favorites.books.len();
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
                        library.series_list.retain(|s| s.chapters.iter().any(|c| c.current_page > 0 || c.is_read));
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
            ShellMessage::ToggleTheme => {
                self.theme_mode = self.theme_mode.toggle();
                self.shell_state.dark_mode = self.theme_mode.is_dark();
                let _ = self.db.set_setting("theme_mode", self.theme_mode.as_str());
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
                    if let AppView::Manga { reader, .. } = &mut self.view {
                        reader.spread_mode = SpreadMode::Single;
                        self.ensure_pages_loaded()
                    } else {
                        Task::none()
                    }
                }
                // '2': Switch to Double Page
                Key::Character("2") => {
                    if let AppView::Manga { reader, .. } = &mut self.view {
                        reader.spread_mode = SpreadMode::Double;
                        self.ensure_pages_loaded()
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
                    _ => return Task::none(),
                };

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
                            book: book_clone.clone(),
                            container: Arc::from(container),
                        },
                        Err(e) => AppMessage::OperationFailed(e.to_string()),
                    },
                )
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
                            library.update(LibraryMessage::CardAction(other)).map(AppMessage::Library)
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
                                        let _ = self.downloader.cancel(&task.id);
                                    }
                                }
                            }
                            ui::components::context_menu::PendingDelete::Chapter { chapter_id: _, title: _, file_path } => {
                                if let Some(parent_name) = file_path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) {
                                    let norm_parent = db::normalize_series_title(parent_name).to_lowercase();
                                    for task in self.downloader.get_tasks() {
                                        let norm_task = db::normalize_series_title(&task.manga_title).to_lowercase();
                                        if norm_task == norm_parent {
                                            let _ = self.downloader.cancel(&task.id);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                if let AppView::Library(ref mut library) = self.view {
                    let task = library.update(LibraryMessage::ConfirmDelete).map(AppMessage::Library);
                    self.shell_state.favorites_count = library.series_list.iter().filter(|s| s.series.is_favorite).count();
                    task
                } else {
                    Task::none()
                }
            }
            other => {
                if let AppView::Library(ref mut library) = self.view {
                    let task = library.update(other).map(AppMessage::Library);
                    self.shell_state.favorites_count = library.series_list.iter().filter(|s| s.series.is_favorite).count();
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
                let query = if let AppView::Browse(ref browse) = self.view {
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

                let provider = self.source_registry.default_source();
                Task::perform(
                    async move {
                        let detail = provider.get_manga_details(&manga_id).await.map_err(|e| e.to_string())?;
                        Ok((detail, cached_cover))
                    },
                    AppMessage::MangaDetailLoaded,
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
            DetailMessage::DownloadChapter(ref ch) => {
                let (manga_id, manga_title) = if let AppView::Detail(ref detail_view) = self.view {
                    (detail_view.detail.item.id.clone(), detail_view.detail.item.title.clone())
                } else {
                    return Task::none();
                };

                let provider = self.source_registry.default_source();
                let _ = self.downloader.enqueue(&manga_id, &manga_title, ch, provider);
                self.shell_state.downloads_count = self.downloader.active_downloads_count();
                Task::none()
            }
            DetailMessage::DownloadSelected => {
                if let AppView::Detail(ref detail_view) = self.view {
                    let manga_id = detail_view.detail.item.id.clone();
                    let manga_title = detail_view.detail.item.title.clone();
                    let provider = self.source_registry.default_source();

                    for ch in &detail_view.detail.chapters {
                        if detail_view.selected_chapters.contains(&ch.id) {
                            let _ = self.downloader.enqueue(&manga_id, &manga_title, ch, provider.clone());
                        }
                    }
                    self.shell_state.downloads_count = self.downloader.active_downloads_count();
                }
                Task::none()
            }
            DetailMessage::ReadChapter(ch) => {
                if let AppView::Detail(ref detail_view) = self.view {
                    let manga_id = detail_view.detail.item.id.clone();
                    let manga_title = detail_view.detail.item.title.clone();
                    let all_chapters = detail_view.detail.chapters.clone();
                    let chapter_index = all_chapters.iter().position(|c| c.id == ch.id).unwrap_or(0);
                    self.stream_remote_chapter(manga_id, manga_title, all_chapters, chapter_index)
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
            FavoritesMessage::Card(card_msg) => match card_msg {
                CardMessage::OpenBook(_)
                | CardMessage::ReadNow(_)
                | CardMessage::OpenDetails(_)
                | CardMessage::MarkRead(_) => {
                    self.handle_library_message(LibraryMessage::CardAction(card_msg))
                }
                CardMessage::ToggleFavorite(id) => {
                    let _ = self.db.toggle_favorite(id);
                    if let AppView::Favorites(ref mut fav) = self.view {
                        fav.refresh();
                    }
                    self.shell_state.favorites_count = self
                        .db
                        .list_books(None)
                        .unwrap_or_default()
                        .iter()
                        .filter(|b| b.is_favorite)
                        .count();
                    Task::none()
                }
                CardMessage::OpenOnline(manga_id) => {
                    self.handle_browse_message(BrowseMessage::MangaSelected(manga_id))
                }
            },
            other => {
                if let AppView::Favorites(ref mut fav) = self.view {
                    fav.update(other).map(AppMessage::Favorites)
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
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            SettingsMessage::SetLanguage(ref lang) => {
                self.preferred_language = lang.clone();
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            SettingsMessage::SetReadingDirection(dir) => {
                self.reading_direction = dir;
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            SettingsMessage::SetConcurrentDownloads(limit) => {
                self.concurrent_downloads = limit;
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                Task::none()
            }
            SettingsMessage::SetInvertArrowKeys(invert) => {
                self.invert_arrow_keys = invert;
                let _ = self.db.set_setting("invert_arrow_keys", if invert { "true" } else { "false" });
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
        let book_id = book.id.unwrap_or(0);

        if book.cover_path.is_none() {
            if let Ok(Some(cover_bytes)) = container.load_cover_bytes() {
                let _ = self.db.save_cover(book_id, &cover_bytes);
            }
        }

        match book.format {
            BookFormat::Cbz | BookFormat::Cbr => {
                let total_pages = container.page_count();
                let initial_page = book.last_page.min(total_pages.saturating_sub(1));
                let pipeline = PagePipeline::new(container.clone());
                let reader = MangaReader::new(book_id, total_pages, initial_page);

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
                    total_spines,
                };

                let cont_clone = container.clone();
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || cont_clone.load_epub_spine(initial_spine))
                            .await
                            .map_err(|e| anyhow::anyhow!("Epub spine task failed: {}", e))?
                    },
                    |res| match res {
                        Ok(item) => AppMessage::EpubSpineLoaded(item),
                        Err(e) => AppMessage::OperationFailed(e.to_string()),
                    },
                )
            }
            BookFormat::Pdf => {
                eprintln!("PDF reader scheduled for Phase 2");
                Task::none()
            }
        }
    }

    // ========================================================================
    // REMOTE STREAMING ACTIONS
    // ========================================================================
    fn stream_remote_chapter(
        &self,
        manga_id: String,
        manga_title: String,
        all_chapters: Vec<types::ChapterItem>,
        target_index: usize,
    ) -> Task<AppMessage> {
        if target_index >= all_chapters.len() {
            return Task::none();
        }
        let ch = all_chapters[target_index].clone();
        let chapter_id = ch.id.clone();
        let chapter_number = ch.chapter_number.clone();

        Task::perform(
            async move {
                formats::RemoteChapterContainer::open(&chapter_id, false)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |res| match res {
                Ok(container) => AppMessage::RemoteChapterOpened {
                    manga_id: manga_id.clone(),
                    manga_title: manga_title.clone(),
                    chapter_id: ch.id.clone(),
                    chapter_number: chapter_number.clone(),
                    all_chapters: all_chapters.clone(),
                    chapter_index: target_index,
                    container: Arc::new(container),
                },
                Err(e) => AppMessage::OperationFailed(format!("Streaming error: {}", e)),
            },
        )
    }

    fn open_local_chapter(
        &self,
        chapter: db::DbChapter,
        all_chapters: Vec<db::DbChapter>,
        chapter_index: usize,
        series_title: String,
        initial_page: Option<usize>,
    ) -> Task<AppMessage> {
        let path = chapter.file_path.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || formats::open_book(&path))
                    .await
                    .map_err(|e| anyhow::anyhow!("Spawn blocking failed: {}", e))?
            },
            move |result| match result {
                Ok((container, _format)) => AppMessage::LocalChapterOpened {
                    chapter: chapter.clone(),
                    all_chapters: all_chapters.clone(),
                    chapter_index,
                    series_title: series_title.clone(),
                    container: Arc::from(container),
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
                self.view = AppView::Library(library);
                Task::none()
            }
            MangaMessage::ToggleFullscreen => {
                self.update(AppMessage::ToggleFullscreen)
            }
            MangaMessage::NextChapter => {
                if let AppView::Manga { reader, .. } = &self.view {
                    if let Some(ref info) = reader.chapter_info {
                        if info.chapter_index + 1 < info.all_chapters.len() {
                            return self.stream_remote_chapter(
                                info.manga_id.clone(),
                                info.manga_title.clone(),
                                info.all_chapters.clone(),
                                info.chapter_index + 1,
                            );
                        }
                    } else if let Some(ref local) = reader.local_chapter_info {
                        if local.chapter_index + 1 < local.all_chapters.len() {
                            let next_ch = local.all_chapters[local.chapter_index + 1].clone();
                            return self.open_local_chapter(
                                next_ch,
                                local.all_chapters.clone(),
                                local.chapter_index + 1,
                                local.series_title.clone(),
                                Some(0),
                            );
                        }
                    }
                }
                Task::none()
            }
            MangaMessage::PrevChapter => {
                if let AppView::Manga { reader, .. } = &self.view {
                    if let Some(ref info) = reader.chapter_info {
                        if info.chapter_index > 0 {
                            return self.stream_remote_chapter(
                                info.manga_id.clone(),
                                info.manga_title.clone(),
                                info.all_chapters.clone(),
                                info.chapter_index - 1,
                            );
                        }
                    } else if let Some(ref local) = reader.local_chapter_info {
                        if local.chapter_index > 0 {
                            let prev_ch = local.all_chapters[local.chapter_index - 1].clone();
                            return self.open_local_chapter(
                                prev_ch,
                                local.all_chapters.clone(),
                                local.chapter_index - 1,
                                local.series_title.clone(),
                                Some(usize::MAX),
                            );
                        }
                    }
                }
                Task::none()
            }
            MangaMessage::NextPage => {
                if let AppView::Manga {
                    reader,
                    book_id,
                    total_pages,
                    ..
                } = &mut self.view
                {
                    if reader.is_at_end() && reader.has_next_chapter() {
                        return self.update(AppMessage::Manga(MangaMessage::NextChapter));
                    }
                    let _ = reader.update(manga_msg);
                    let current = reader.current_page;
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
                    self.ensure_pages_loaded()
                } else {
                    Task::none()
                }
            }
            MangaMessage::PrevPage => {
                if let AppView::Manga {
                    reader,
                    book_id,
                    total_pages,
                    ..
                } = &mut self.view
                {
                    if reader.is_at_start() && reader.has_prev_chapter() {
                        return self.update(AppMessage::Manga(MangaMessage::PrevChapter));
                    }
                    let _ = reader.update(manga_msg);
                    let current = reader.current_page;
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
                    self.ensure_pages_loaded()
                } else {
                    Task::none()
                }
            }
            _ => {
                if let AppView::Manga {
                    reader,
                    book_id,
                    total_pages,
                    ..
                } = &mut self.view
                {
                    let _ = reader.update(manga_msg);
                    let current = reader.current_page;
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
                    self.ensure_pages_loaded()
                } else {
                    Task::none()
                }
            }
        }
    }

    fn ensure_pages_loaded(&mut self) -> Task<AppMessage> {
        if let AppView::Manga {
            reader,
            pipeline,
            ..
        } = &mut self.view
        {
            let current = reader.current_page;
            pipeline.request_window_prefetch(current);

            let needed = reader.pages_to_display();
            let mut tasks = Vec::new();

            for idx in needed {
                if reader.page_data_for(idx).is_none() {
                    if let Some(cached) = pipeline.get_cached_page(idx) {
                        let _ = reader.update(MangaMessage::PageLoaded(cached));
                    } else {
                        let pipe = pipeline.clone();
                        tasks.push(Task::perform(
                            async move { pipe.load_page(idx).await },
                            |res| match res {
                                Ok(data) => AppMessage::PageDataLoaded(data),
                                Err(_) => AppMessage::OperationFailed("Failed page load".into()),
                            },
                        ));
                    }
                }
            }

            Task::batch(tasks)
        } else {
            Task::none()
        }
    }

    // ========================================================================
    // EPUB VIEWER ACTIONS
    // ========================================================================
    fn handle_epub_message(&mut self, epub_msg: EpubMessage) -> Task<AppMessage> {
        match epub_msg {
            EpubMessage::BackToLibrary => {
                let library = Library::new(Some(self.db.clone()));
                self.view = AppView::Library(library);
                Task::none()
            }
            _ => {
                if let AppView::Epub {
                    reader,
                    container,
                    book_id,
                    total_spines,
                } = &mut self.view
                {
                    let prev_spine = reader.current_spine;
                    let _ = reader.update(epub_msg);
                    let new_spine = reader.current_spine;
                    let b_id = *book_id;
                    let total = *total_spines;

                    let _ = self.db.update_progress(b_id, new_spine, total);

                    if prev_spine != new_spine || reader.current_content.is_none() {
                        let cont = container.clone();
                        Task::perform(
                            async move {
                                tokio::task::spawn_blocking(move || cont.load_epub_spine(new_spine))
                                    .await
                                    .map_err(|e| anyhow::anyhow!("Spine load failed: {}", e))?
                            },
                            |res| match res {
                                Ok(item) => AppMessage::EpubSpineLoaded(item),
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
        if let AppView::Manga { pipeline, reader, .. } = &mut self.view {
            pipeline.clear_cache();
            reader.current_pages_data.clear();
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
