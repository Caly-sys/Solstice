#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

pub use solstice::db;
pub use solstice::downloader;
pub use solstice::formats;
pub use solstice::pipeline;
pub use solstice::sources;
pub use solstice::types;
pub use solstice::ui;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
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
use sources::{
    build_source_from_config, build_validated_custom_config, cover_cache_path,
    download_cover_for_source, validate_source_url, MangaSource, SourceRegistry, PRIMARY_SOURCE_ID,
};
use types::{
    BookFormat, BookMetadata, MangaDetail, MangaItem, NavTab, PageData, ReadingDirection,
    SourceCatalogIndex, SpreadMode,
};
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
use ui::sources_window::{
    InstalledSourceDto, SourceTestResultDto, SourcesWindowController, SourcesWindowEvent,
    SourcesWindowStateDto,
};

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

#[derive(Default, Clone)]
struct CachedSourceBrowse {
    shelves: HashMap<types::DiscoverySectionKind, Vec<MangaItem>>,
    catalog_items: Vec<MangaItem>,
    catalog_total: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootOrigin {
    Browse,
    Library,
    Favorites,
    History,
}

impl RootOrigin {
    fn nav_tab(self) -> NavTab {
        match self {
            RootOrigin::Browse => NavTab::Browse,
            RootOrigin::Library => NavTab::Library,
            RootOrigin::Favorites => NavTab::Favorites,
            RootOrigin::History => NavTab::History,
        }
    }

    fn back_button_label(self) -> &'static str {
        match self {
            RootOrigin::Browse => "Back to Discover",
            RootOrigin::Library => "Back to Library",
            RootOrigin::Favorites => "Back to Favorites",
            RootOrigin::History => "Back to History",
        }
    }
}

#[derive(Debug)]
enum ReturnTarget {
    Root(RootOrigin),
    LocalSeriesDetail {
        series_id: i64,
        return_to: RootOrigin,
    },
    OnlineSeriesDetail {
        detail: Box<MangaDetail>,
        cached_cover: Option<PathBuf>,
        source_id: String,
        return_to: RootOrigin,
    },
}

#[derive(Default)]
struct NavigationHistory {
    detail_return_target: Option<RootOrigin>,
    reader_return_target: Option<ReturnTarget>,
}

impl NavigationHistory {
    fn enter_detail(&mut self, origin: RootOrigin) {
        self.detail_return_target = Some(origin);
    }

    fn enter_reader_from_local_detail(&mut self, series_id: i64) {
        let return_to = self.detail_return_target.unwrap_or(RootOrigin::Library);
        self.reader_return_target = Some(ReturnTarget::LocalSeriesDetail {
            series_id,
            return_to,
        });
    }

    fn enter_reader_from_online_detail(
        &mut self,
        detail: MangaDetail,
        cached_cover: Option<PathBuf>,
        source_id: String,
    ) {
        let return_to = self.detail_return_target.unwrap_or(RootOrigin::Browse);
        self.reader_return_target = Some(ReturnTarget::OnlineSeriesDetail {
            detail: Box::new(detail),
            cached_cover,
            source_id,
            return_to,
        });
    }

    fn enter_reader_direct(&mut self, origin: RootOrigin) {
        self.reader_return_target = Some(ReturnTarget::Root(origin));
    }

    fn exit_detail(&mut self, fallback: RootOrigin) -> RootOrigin {
        self.detail_return_target.take().unwrap_or(fallback)
    }

    fn exit_reader(&mut self, was_remote: bool) -> ReturnTarget {
        match self.reader_return_target.take() {
            Some(ReturnTarget::LocalSeriesDetail {
                series_id,
                return_to,
            }) => {
                self.detail_return_target = Some(return_to);
                ReturnTarget::LocalSeriesDetail {
                    series_id,
                    return_to,
                }
            }
            Some(ReturnTarget::OnlineSeriesDetail {
                detail,
                cached_cover,
                source_id,
                return_to,
            }) => {
                self.detail_return_target = Some(return_to);
                ReturnTarget::OnlineSeriesDetail {
                    detail,
                    cached_cover,
                    source_id,
                    return_to,
                }
            }
            Some(ReturnTarget::Root(origin)) => ReturnTarget::Root(origin),
            None => ReturnTarget::Root(if was_remote {
                RootOrigin::Browse
            } else {
                RootOrigin::Library
            }),
        }
    }

    fn clear(&mut self) {
        self.detail_return_target = None;
        self.reader_return_target = None;
    }
}

fn is_standalone_local_book(chapters: &[db::DbChapter]) -> bool {
    chapters.len() == 1
        && BookFormat::from_path(&chapters[0].file_path) == Some(BookFormat::Epub)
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
    source_registry: Arc<RwLock<SourceRegistry>>,
    mangadex: Arc<MangaDexProvider>,
    active_source_id: String,
    active_remote_source_id: String,
    shell_state: ShellState,
    view: AppView,
    fullscreen: bool,
    active_window_id: Option<window::Id>,
    cache_dir: PathBuf,
    covers_dir: PathBuf,
    sources_window: SourcesWindowController,
    sources_window_rx: Option<
        Arc<tokio::sync::Mutex<tokio::sync::mpsc::UnboundedReceiver<SourcesWindowEvent>>>,
    >,
    catalog_index: SourceCatalogIndex,
    catalog_repo_url: String,
    is_syncing_catalog: bool,
    catalog_sync_status: Option<String>,
    catalog_sync_error: Option<String>,
    source_test_results: HashMap<String, SourceTestResultDto>,
    sources_status_banner: Option<String>,
    sources_error_banner: Option<String>,
    preferred_language: String,
    reading_direction: ReadingDirection,
    concurrent_downloads: usize,
    invert_arrow_keys: bool,
    reader_layout: types::PageLayout,
    reader_fit_mode: types::FitMode,
    long_strip_padding: f32,
    auto_crop_margins: bool,
    load_generation: u64,
    discovery_generation: u64,
    catalog_generation: u64,
    cached_source_browse: HashMap<String, CachedSourceBrowse>,
    cached_covers: HashMap<String, PathBuf>,
    in_flight_covers: std::collections::HashSet<String>,
    cover_http_client: reqwest::Client,
    cover_semaphore: Arc<tokio::sync::Semaphore>,
    pending_reader_prefs: Option<ReaderViewPrefs>,
    in_flight_pages: std::collections::HashSet<(usize, bool)>,
    last_persisted_manga_progress: Option<(i64, String, usize)>,
    next_chapter_staging: Option<NextChapterStaging>,
    next_chapter_prefetch_inflight: Option<(String, u64)>,
    active_remote_cover_url: String,
    nav: NavigationHistory,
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
        source_id: String,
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
    PageLoadFailed {
        generation: u64,
        page_index: usize,
        auto_crop: bool,
        error: Option<String>,
    },
    NextChapterStaged {
        generation: u64,
        chapter_id: String,
        container: Arc<dyn BookContainer>,
        pages: Vec<PageData>,
    },
    NextChapterPrefetchFailed {
        generation: u64,
    },
    EpubSpineLoaded {
        generation: u64,
        item: types::EpubSpineItem,
    },
    PopularLoaded(Result<Vec<MangaItem>, String>),
    DiscoveryShelfLoaded {
        generation: u64,
        source_id: String,
        section: types::DiscoverySectionKind,
        result: Result<Vec<MangaItem>, String>,
    },
    CatalogPageLoaded {
        generation: u64,
        source_id: String,
        offset: usize,
        result: Result<(Vec<MangaItem>, usize), String>,
    },
    SourceTestFinished {
        source_id: Option<String>,
        result: Result<String, String>,
    },
    SourcesWindow(SourcesWindowEvent),
    CatalogSyncFinished(Result<SourceCatalogIndex, String>),
    MangaDetailLoaded {
        generation: u64,
        origin: RootOrigin,
        result: Result<(MangaDetail, Option<PathBuf>), String>,
    },
    CoverCached {
        manga_id: String,
        path: PathBuf,
    },
    CoverCacheSkipped(String),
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
            Self::PageLoadFailed { page_index, .. } => write!(f, "PageLoadFailed({})", page_index),
            Self::NextChapterStaged { chapter_id, pages, .. } => {
                write!(f, "NextChapterStaged({}, {} pages)", chapter_id, pages.len())
            }
            Self::NextChapterPrefetchFailed { generation } => {
                write!(f, "NextChapterPrefetchFailed(gen={generation})")
            }
            Self::EpubSpineLoaded { item, .. } => write!(f, "EpubSpineLoaded({})", item.index),
            Self::PopularLoaded(_) => write!(f, "PopularLoaded"),
            Self::DiscoveryShelfLoaded { section, .. } => {
                write!(f, "DiscoveryShelfLoaded({:?})", section)
            }
            Self::CatalogPageLoaded { offset, .. } => {
                write!(f, "CatalogPageLoaded(offset={})", offset)
            }
            Self::MangaDetailLoaded { .. } => write!(f, "MangaDetailLoaded"),
            Self::SourceTestFinished { source_id, .. } => {
                write!(f, "SourceTestFinished({:?})", source_id)
            }
            Self::SourcesWindow(ev) => write!(f, "SourcesWindow({:?})", ev),
            Self::CatalogSyncFinished(res) => {
                write!(f, "CatalogSyncFinished(ok={})", res.is_ok())
            }
            Self::CoverCached { manga_id, .. } => write!(f, "CoverCached({})", manga_id),
            Self::CoverCacheSkipped(id) => write!(f, "CoverCacheSkipped({})", id),
            Self::OperationFailed(e) => write!(f, "OperationFailed({})", e),
        }
    }
}

// ============================================================================
// APPLICATION INITIALIZATION & MAIN
// ============================================================================

fn main() -> iced::Result {
    // Enforce a single Solstice GUI instance on Windows: if already running,
    // restore & focus the existing window and exit cleanly without opening a 2nd window.
    let _single_instance_guard = match acquire_single_instance_guard() {
        Some(guard) => guard,
        None => return Ok(()),
    };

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
        let cache_dir = covers_dir
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("./cache"));
        let catalog_index = sources::catalog::load_effective_catalog(Some(&cache_dir));
        let catalog_repo_url = db
            .get_setting("catalog_repo_url")
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut sources_window = SourcesWindowController::new(cache_dir.join("webview2"));
        let sources_window_rx = sources_window
            .take_event_receiver()
            .map(|rx| Arc::new(tokio::sync::Mutex::new(rx)));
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

        let mut registry = SourceRegistry::with_mangadex(mangadex.clone());
        let custom_sources = db.list_custom_sources().unwrap_or_default();
        let source_load_errors = registry.reload_custom_sources(&custom_sources);
        if !source_load_errors.is_empty() && startup_error.is_none() {
            startup_error = Some(source_load_errors.join(" | "));
        }
        let source_registry = Arc::new(RwLock::new(registry));
        downloader.set_source_registry(source_registry.clone());

        let saved_active_source = db
            .get_setting("active_source_id")
            .ok()
            .flatten()
            .unwrap_or_else(|| PRIMARY_SOURCE_ID.to_string());
        let active_source_id = source_registry
            .read()
            .ok()
            .and_then(|reg| {
                reg.list_summaries()
                    .into_iter()
                    .find(|s| s.id == saved_active_source)
                    .map(|s| s.id)
            })
            .unwrap_or_else(|| PRIMARY_SOURCE_ID.to_string());

        let favorites_count = db.list_favorite_series().map(|v| v.len()).unwrap_or(0);

        let shell_state = ShellState {
            current_tab: NavTab::Home,
            favorites_count,
            downloads_count: downloader.active_downloads_count(),
            error_banner: startup_error,
            ..Default::default()
        };

        let cover_http_client = reqwest::Client::builder()
            .user_agent("Solstice/0.3 (github.com/Caly-sys/Solstice)")
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let placeholder_browse = BrowseView::default();

        let mut app = Self {
            db,
            downloader,
            source_registry,
            mangadex,
            active_source_id: active_source_id.clone(),
            active_remote_source_id: active_source_id,
            shell_state,
            view: AppView::Browse(placeholder_browse),
            fullscreen: false,
            active_window_id: None,
            cache_dir,
            covers_dir,
            sources_window,
            sources_window_rx,
            catalog_index,
            catalog_repo_url,
            is_syncing_catalog: false,
            catalog_sync_status: None,
            catalog_sync_error: None,
            source_test_results: HashMap::new(),
            sources_status_banner: None,
            sources_error_banner: None,
            preferred_language,
            reading_direction,
            concurrent_downloads,
            invert_arrow_keys,
            reader_layout,
            reader_fit_mode,
            long_strip_padding,
            auto_crop_margins,
            load_generation: 0,
            discovery_generation: 0,
            catalog_generation: 0,
            cached_source_browse: HashMap::new(),
            cached_covers: HashMap::new(),
            in_flight_covers: std::collections::HashSet::new(),
            cover_http_client,
            cover_semaphore: Arc::new(tokio::sync::Semaphore::new(6)),
            pending_reader_prefs: None,
            in_flight_pages: std::collections::HashSet::new(),
            last_persisted_manga_progress: None,
            next_chapter_staging: None,
            next_chapter_prefetch_inflight: None,
            active_remote_cover_url: String::new(),
            nav: NavigationHistory::default(),
            cursor_position: iced::Point::ORIGIN,
            window_size: iced::Size::new(1320.0, 860.0),
        };

        app.view = AppView::Browse(app.build_browse_view(false));
        app.push_sources_window_state();

        let init_task = window::get_latest().map(AppMessage::WindowIdReceived);
        let initial_browse_task = app.load_active_browse_content();

        (app, Task::batch([init_task, initial_browse_task]))
    }

    pub fn subscription(&self) -> Subscription<AppMessage> {
        let events = if matches!(self.view, AppView::Library(_)) {
            event::listen_with(filter_library_events)
        } else {
            event::listen_with(filter_app_events)
        };

        let mut subs = vec![events];

        if let Some(ref rx_arc) = self.sources_window_rx {
            let rx_clone = rx_arc.clone();
            let ipc_sub = Subscription::run_with_id(
                "solstice-sources-ipc",
                iced::futures::stream::unfold(rx_clone, |rx| async move {
                    let mut guard = rx.lock().await;
                    let ev = guard.recv().await?;
                    drop(guard);
                    Some((AppMessage::SourcesWindow(ev), rx))
                }),
            );
            subs.push(ipc_sub);
        }

        if self.shell_state.downloads_count > 0 || matches!(self.view, AppView::Downloads(_)) {
            let timer =
                iced::time::every(std::time::Duration::from_millis(500)).map(|_| AppMessage::Tick);
            subs.push(timer);
        }

        Subscription::batch(subs)
    }

    pub fn update(&mut self, message: AppMessage) -> Task<AppMessage> {
        match message {
            // Window ID tracking (single primary window guard)
            AppMessage::WindowIdReceived(id) => {
                if let Some(win_id) = id {
                    let _ = register_primary_window_id(&mut self.active_window_id, win_id);
                }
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
                match &mut self.view {
                    AppView::Manga { reader, .. } => {
                        reader.is_fullscreen = self.fullscreen;
                    }
                    AppView::Epub { reader, .. } => {
                        reader.is_fullscreen = self.fullscreen;
                    }
                    _ => {}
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
                } else if let AppView::Browse(ref mut browse) = self.view {
                    browse.viewport_width = (size.width - ui::shell::SHELL_RAIL_WIDTH).max(320.0);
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
            AppMessage::Event(Event::Window(
                window::Event::CloseRequested | window::Event::Closed,
            )) => {
                self.sources_window.shutdown();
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
                source_id,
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
                self.active_remote_source_id = if source_id.trim().is_empty() {
                    PRIMARY_SOURCE_ID.to_string()
                } else {
                    source_id.clone()
                };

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
                    source_id: self.active_remote_source_id.clone(),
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

                let load_task = self.ensure_pages_loaded();
                let scroll_task = self.sync_long_strip_scroll();
                Task::batch([load_task, scroll_task])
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
                    BookFormat::Epub if !container.is_image_based() => {
                        let total_spines = container.page_count();
                        let start_spine = if let Some(p) = initial_page {
                            p.min(total_spines.saturating_sub(1))
                        } else {
                            chapter.current_page.min(total_spines.saturating_sub(1))
                        };
                        let toc = container.toc();
                        let mut reader = EpubReader::new(0, total_spines, start_spine, toc);
                        reader.is_fullscreen = self.fullscreen;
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
                    BookFormat::Cbz | BookFormat::Cbr | BookFormat::Pdf | BookFormat::Epub => {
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

                        let load_task = self.ensure_pages_loaded();
                        let scroll_task = self.sync_long_strip_scroll();
                        Task::batch([load_task, scroll_task])
                    }
                }
            }

            // Asynchronously Loaded Page Data
            AppMessage::PageDataLoaded { generation, page } => {
                if generation == self.load_generation {
                    release_inflight_page(
                        &mut self.in_flight_pages,
                        (page.page_index, page.auto_cropped),
                    );
                    let mut should_prefetch_ahead = false;
                    if let AppView::Manga { reader, .. } = &mut self.view {
                        let page_idx = page.page_index;
                        let _ = reader.update(MangaMessage::PageLoaded(page));
                        if reader.pages_to_display().contains(&page_idx)
                            || !reader.prefetch_page_indices().is_empty()
                        {
                            should_prefetch_ahead = true;
                        }
                    }
                    let scroll_task = self.sync_long_strip_scroll();
                    if should_prefetch_ahead {
                        return Task::batch([scroll_task, self.schedule_background_prefetch()]);
                    }
                    return scroll_task;
                }
                Task::none()
            }

            // Failed Page Load (clears in-flight guard so page can be retried)
            AppMessage::PageLoadFailed {
                generation,
                page_index,
                auto_crop,
                error,
            } => {
                if generation == self.load_generation {
                    release_inflight_page(&mut self.in_flight_pages, (page_index, auto_crop));
                    if let Some(err) = error {
                        if let AppView::Manga { reader, .. } = &mut self.view {
                            let _ = reader.update(MangaMessage::PageFailed {
                                page_index,
                                error: err,
                            });
                        } else {
                            self.shell_state.error_banner = Some(err);
                        }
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
                if generation == self.load_generation {
                    if matches!(self.view, AppView::Manga { .. }) {
                        self.next_chapter_staging = Some(NextChapterStaging {
                            chapter_id,
                            generation,
                            container,
                            pages,
                        });
                    }
                    self.next_chapter_prefetch_inflight = None;
                }
                Task::none()
            }

            AppMessage::NextChapterPrefetchFailed { generation } => {
                if generation == self.load_generation {
                    self.next_chapter_prefetch_inflight = None;
                }
                Task::none()
            }

            // Asynchronously Loaded EPUB Spine Item
            AppMessage::EpubSpineLoaded { generation, item } => {
                if generation == self.load_generation {
                    if let AppView::Epub { reader, .. } = &mut self.view {
                        let _ = reader.update(EpubMessage::SpineLoaded(item));
                        return iced::widget::scrollable::snap_to(
                            EpubReader::content_scroll_id(),
                            iced::widget::scrollable::RelativeOffset::START,
                        );
                    }
                }
                Task::none()
            }

            // Online Browse Items Loaded
            AppMessage::PopularLoaded(result) => {
                match result {
                    Ok(items) => {
                        let items_clone = items.clone();

                        if let AppView::Browse(ref mut browse) = self.view {
                            let _ = browse.update(BrowseMessage::ItemsLoaded(items));
                        }

                        self.queue_cover_downloads(PRIMARY_SOURCE_ID, &items_clone)
                    }
                    Err(e) => {
                        if let AppView::Browse(ref mut browse) = self.view {
                            let _ = browse.update(BrowseMessage::LoadFailed(e));
                        }
                        Task::none()
                    }
                }
            }

            // Discovery Shelf Loaded
            AppMessage::DiscoveryShelfLoaded {
                generation,
                source_id,
                section,
                result,
            } => {
                if generation != self.discovery_generation || source_id != self.active_source_id {
                    return Task::none();
                }
                match result {
                    Ok(items) => {
                        self.cached_source_browse
                            .entry(source_id.clone())
                            .or_default()
                            .shelves
                            .insert(section, items.clone());
                        let cover_task = self.queue_cover_downloads(&source_id, &items);
                        if let AppView::Browse(ref mut browse) = self.view {
                            let _ = browse.update(BrowseMessage::DiscoveryShelfLoaded {
                                section,
                                items,
                            });
                        }
                        cover_task
                    }
                    Err(error) => {
                        if let AppView::Browse(ref mut browse) = self.view {
                            let _ = browse.update(BrowseMessage::DiscoveryShelfFailed {
                                section,
                                error,
                            });
                        }
                        Task::none()
                    }
                }
            }

            // Paginated Catalog Grid Page Loaded
            AppMessage::CatalogPageLoaded {
                generation,
                source_id,
                offset,
                result,
            } => {
                if generation != self.catalog_generation || source_id != self.active_source_id {
                    return Task::none();
                }
                match result {
                    Ok((items, total)) => {
                        let cover_task = self.queue_cover_downloads(&source_id, &items);
                        if let AppView::Browse(ref mut browse) = self.view {
                            let _ = browse.update(BrowseMessage::CatalogPageLoaded {
                                offset,
                                items,
                                total,
                            });
                            let entry = self
                                .cached_source_browse
                                .entry(source_id.clone())
                                .or_default();
                            entry.catalog_items = browse.catalog_items.clone();
                            entry.catalog_total = browse.catalog_total;
                        }
                        cover_task
                    }
                    Err(error) => {
                        if let AppView::Browse(ref mut browse) = self.view {
                            let _ = browse.update(BrowseMessage::CatalogLoadFailed(error));
                        }
                        Task::none()
                    }
                }
            }

            // Source connection test completed
            AppMessage::SourceTestFinished { source_id, result } => {
                if let Some(ref sid) = source_id {
                    self.source_test_results.insert(
                        sid.clone(),
                        SourceTestResultDto {
                            is_testing: false,
                            ok: Some(result.is_ok()),
                            message: match &result {
                                Ok(msg) => msg.clone(),
                                Err(err) => err.clone(),
                            },
                        },
                    );
                    self.push_sources_window_state();
                }
                if let AppView::Settings(ref mut settings) = self.view {
                    let _ = settings.update(SettingsMessage::SourceTestCompleted {
                        source_id,
                        result,
                    });
                }
                Task::none()
            }

            // Native WebView2 Sources Window IPC event
            AppMessage::SourcesWindow(ev) => self.handle_sources_window_event(ev),

            // Remote catalog sync completed
            AppMessage::CatalogSyncFinished(result) => {
                self.is_syncing_catalog = false;
                match result {
                    Ok(index) => {
                        let count = index.sources.len();
                        self.catalog_index = index;
                        self.catalog_sync_error = None;
                        self.catalog_sync_status =
                            Some(format!("Synced {} catalog connector(s).", count));
                    }
                    Err(err) => {
                        self.catalog_sync_status = None;
                        self.catalog_sync_error = Some(err);
                    }
                }
                self.push_sources_window_state();
                Task::none()
            }

            // Cover Cached
            AppMessage::CoverCached { manga_id, path } => {
                self.in_flight_covers.remove(&manga_id);
                self.cached_covers.insert(manga_id.clone(), path.clone());
                if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::CoverCached { manga_id, path });
                }
                Task::none()
            }

            AppMessage::CoverCacheSkipped(manga_id) => {
                self.in_flight_covers.remove(&manga_id);
                Task::none()
            }

            // Manga Detail Loaded
            AppMessage::MangaDetailLoaded {
                generation,
                origin,
                result,
            } => {
                if generation != self.load_generation {
                    return Task::none();
                }
                match result {
                    Ok((mut detail, cached_cover)) => {
                        detail.item.in_library = self
                            .db
                            .is_series_in_library(&detail.item.id, &detail.item.title)
                            .unwrap_or(false);
                        let read_ids = self
                            .db
                            .get_read_online_chapter_ids(&detail.item.id)
                            .unwrap_or_default();
                        for ch in &mut detail.chapters {
                            ch.read = read_ids.contains(&ch.id);
                        }
                        let source_id = if !detail.item.source.trim().is_empty() {
                            detail.item.source.clone()
                        } else {
                            self.active_remote_source_id.clone()
                        };
                        let last_read = self
                            .db
                            .get_last_read_online_chapter(&source_id, &detail.item.id)
                            .ok()
                            .flatten();
                        self.nav.enter_detail(origin);
                        self.shell_state.current_tab = origin.nav_tab();
                        if let AppView::Detail(ref mut detail_view) = self.view {
                            if detail_view.detail.item.id == detail.item.id {
                                let preserved_cover = detail_view.cached_cover.clone().or(cached_cover);
                                detail_view.detail = detail;
                                detail_view.cached_cover = preserved_cover;
                                detail_view.is_loading_chapters = false;
                                detail_view.set_in_library(
                                    detail_view.detail.item.in_library,
                                );
                                detail_view.set_last_read(last_read);
                                detail_view.back_label = origin.back_button_label().to_string();
                            } else {
                                self.view = AppView::Detail(
                                    DetailView::new(detail, cached_cover)
                                        .with_last_read(last_read)
                                        .with_back_label(origin.back_button_label()),
                                );
                            }
                        } else {
                            self.view = AppView::Detail(
                                DetailView::new(detail, cached_cover)
                                    .with_last_read(last_read)
                                    .with_back_label(origin.back_button_label()),
                            );
                        }
                    }
                    Err(e) => {
                        if let AppView::Detail(ref mut detail_view) = self.view {
                            detail_view.is_loading_chapters = false;
                            detail_view.set_loading_chapter(None);
                        }
                        self.shell_state.error_banner =
                            Some(format!("Failed to load manga details: {}", e));
                    }
                }
                Task::none()
            }

            // Operation Failed
            AppMessage::OperationFailed(err) => {
                self.pending_reader_prefs = None;
                if let AppView::Detail(ref mut detail_view) = self.view {
                    detail_view.is_loading_chapters = false;
                    detail_view.set_loading_chapter(None);
                }
                self.shell_state.error_banner = Some(err);
                Task::none()
            }
        }
    }

    fn refresh_favorites_count(&mut self) {
        self.shell_state.favorites_count = self
            .db
            .count_favorite_series()
            .unwrap_or(self.shell_state.favorites_count);
    }

    fn persist_active_manga_progress(&mut self) {
        let key_and_payload = if let AppView::Manga {
            reader,
            book_id,
            total_pages,
            ..
        } = &self.view
        {
            if !reader.can_persist_progress() {
                return;
            }
            let current = reader.effective_progress_page();
            let total = *total_pages;
            let b_id = *book_id;
            let chapter_key = reader
                .chapter_info
                .as_ref()
                .map(|c| c.chapter_id.clone())
                .or_else(|| {
                    reader.local_chapter_info.as_ref().and_then(|l| {
                        l.all_chapters
                            .get(l.chapter_index)
                            .and_then(|c| c.id)
                            .map(|id| id.to_string())
                    })
                })
                .unwrap_or_default();

            let key = (b_id, chapter_key, current);
            if self.last_persisted_manga_progress.as_ref() == Some(&key) {
                return;
            }

            let local_ch_id = reader
                .local_chapter_info
                .as_ref()
                .and_then(|local| local.all_chapters.get(local.chapter_index))
                .and_then(|ch| ch.id);

            let online_entry = reader.chapter_info.as_ref().map(|info| {
                let chapter_title = info
                    .all_chapters
                    .get(info.chapter_index)
                    .map(|c| c.title.clone())
                    .unwrap_or_default();
                let ch_source_id = info
                    .all_chapters
                    .get(info.chapter_index)
                    .map(|c| c.source_id.clone())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| self.active_remote_source_id.clone());
                db::OnlineHistoryEntry {
                    id: 0,
                    source_id: ch_source_id,
                    manga_id: info.manga_id.clone(),
                    manga_title: info.manga_title.clone(),
                    cover_url: self.active_remote_cover_url.clone(),
                    chapter_id: info.chapter_id.clone(),
                    chapter_number: info.chapter_number.clone(),
                    chapter_title,
                    page_index: current,
                    total_pages: total,
                    updated_at: 0,
                }
            });

            Some((key, b_id, current, total, local_ch_id, online_entry))
        } else {
            None
        };

        if let Some((key, b_id, current, total, local_ch_id, online_entry)) = key_and_payload {
            if b_id > 0 {
                let _ = self.db.update_progress(b_id, current, total);
            }
            if let Some(ch_id) = local_ch_id {
                let _ = self.db.update_chapter_progress(ch_id, current, total);
            }
            if let Some(ref entry) = online_entry {
                let _ = self.db.upsert_online_history(entry);
            }
            self.last_persisted_manga_progress = Some(key);
        }
    }

    fn current_root_origin(&self) -> RootOrigin {
        match self.shell_state.current_tab {
            NavTab::Home | NavTab::Browse | NavTab::Search => RootOrigin::Browse,
            NavTab::Favorites => RootOrigin::Favorites,
            NavTab::History => RootOrigin::History,
            NavTab::Library | NavTab::Downloads | NavTab::Settings => RootOrigin::Library,
        }
    }

    fn build_library_view(
        &self,
        active_series_detail: Option<i64>,
        origin: RootOrigin,
    ) -> Library {
        let mut library = Library::new(Some(self.db.clone()));
        library.window_size = self.window_size;
        library.cursor_position = iced::Point::new(
            (self.cursor_position.x - ui::shell::SHELL_RAIL_WIDTH).max(0.0),
            (self.cursor_position.y - ui::shell::SHELL_TOP_BAR_HEIGHT).max(0.0),
        );
        library.active_series_detail = active_series_detail;
        library.detail_back_label = origin.back_button_label().to_string();
        library.refresh_active_resume_target();
        library
    }

    fn navigate_to_root(&mut self, origin: RootOrigin) -> Task<AppMessage> {
        self.nav.clear();
        self.shell_state.current_tab = origin.nav_tab();
        match origin {
            RootOrigin::Browse => {
                self.view = AppView::Browse(self.build_browse_view(false));
                self.load_active_browse_content()
            }
            RootOrigin::Library => {
                self.refresh_favorites_count();
                self.view = AppView::Library(self.build_library_view(None, RootOrigin::Library));
                Task::none()
            }
            RootOrigin::Favorites => {
                let favorites = FavoritesView::new(Some(self.db.clone()));
                self.shell_state.favorites_count = favorites.series_list.len();
                self.view = AppView::Favorites(favorites);
                Task::none()
            }
            RootOrigin::History => {
                self.handle_shell_message(ShellMessage::TabSelected(NavTab::History))
            }
        }
    }

    fn exit_reader_to_previous_view(&mut self) -> Task<AppMessage> {
        match &self.view {
            AppView::Manga { .. } => self.persist_active_manga_progress(),
            AppView::Epub {
                reader,
                local_chapter_id: Some(ch_id),
                total_spines,
                ..
            } => {
                let _ = self
                    .db
                    .update_chapter_progress(*ch_id, reader.current_spine, *total_spines);
            }
            _ => {}
        }
        let was_remote = matches!(
            &self.view,
            AppView::Manga { reader, .. } if reader.chapter_info.is_some()
        );
        self.release_active_reader_handles();

        match self.nav.exit_reader(was_remote) {
            ReturnTarget::OnlineSeriesDetail {
                detail: mut boxed_detail,
                cached_cover,
                source_id,
                return_to,
            } => {
                boxed_detail.item.in_library = self
                    .db
                    .is_series_in_library(&boxed_detail.item.id, &boxed_detail.item.title)
                    .unwrap_or(boxed_detail.item.in_library);
                let read_ids = self
                    .db
                    .get_read_online_chapter_ids(&boxed_detail.item.id)
                    .unwrap_or_default();
                for ch in &mut boxed_detail.chapters {
                    ch.read = read_ids.contains(&ch.id);
                }
                let last_read = self
                    .db
                    .get_last_read_online_chapter(&source_id, &boxed_detail.item.id)
                    .ok()
                    .flatten();
                self.shell_state.current_tab = return_to.nav_tab();
                self.view = AppView::Detail(
                    DetailView::new(*boxed_detail, cached_cover)
                        .with_last_read(last_read)
                        .with_back_label(return_to.back_button_label()),
                );
                Task::none()
            }
            ReturnTarget::LocalSeriesDetail {
                series_id,
                return_to,
            } => {
                self.shell_state.current_tab = return_to.nav_tab();
                self.view = AppView::Library(self.build_library_view(Some(series_id), return_to));
                Task::none()
            }
            ReturnTarget::Root(origin) => self.navigate_to_root(origin),
        }
    }

    // ========================================================================
    // SHELL NAVIGATION
    // ========================================================================
    fn handle_shell_message(&mut self, message: ShellMessage) -> Task<AppMessage> {
        match message {
            ShellMessage::TabSelected(tab) => {
                self.nav.clear();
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
                                let cover_candidate = cover_cache_path(
                                    &self.covers_dir,
                                    &entry.source_id,
                                    &entry.manga_id,
                                );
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
                        self.view = AppView::Browse(self.build_browse_view(false));
                        self.load_active_browse_content()
                    }
                    NavTab::Downloads => {
                        let dl_view = DownloadsView {
                            tasks: self.downloader.get_tasks(),
                        };
                        self.view = AppView::Downloads(dl_view);
                        Task::none()
                    }
                    NavTab::Search => {
                        let filter = types::CatalogFilter {
                            sort: types::CatalogSort::Latest,
                            origin_lang: types::OriginLangFilter::All,
                            query: None,
                        };
                        self.view = AppView::Browse(self.build_browse_view(true));
                        self.fetch_catalog_page(filter, 0)
                    }
                    NavTab::Settings => {
                        let custom_sources = self.db.list_custom_sources().unwrap_or_default();
                        let settings = SettingsView::new(
                            self.downloader.download_dir(),
                            self.preferred_language.clone(),
                            self.reading_direction,
                            self.concurrent_downloads,
                            self.invert_arrow_keys,
                        )
                        .with_custom_sources(custom_sources);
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
                self.sources_window.shutdown();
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
                    self.shell_state.current_tab = NavTab::Library;
                    library.update(LibraryMessage::AddFolderClicked).map(AppMessage::Library)
                } else {
                    let mut library = Library::new(Some(self.db.clone()));
                    library.window_size = self.window_size;
                    let task = library.update(LibraryMessage::AddFolderClicked).map(AppMessage::Library);
                    self.shell_state.current_tab = NavTab::Library;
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
        let is_manga_view = matches!(self.view, AppView::Manga { .. });
        let is_reader_view = matches!(self.view, AppView::Manga { .. } | AppView::Epub { .. });

        // Escape: Close active popover first, then exit fullscreen, then return to Library / Home
        if let Key::Named(Named::Escape) = key.as_ref() {
            if let AppView::Manga { reader, .. } = &self.view {
                if reader.active_popover.is_some() {
                    return self.update(AppMessage::Manga(MangaMessage::ClosePopover));
                }
            } else if let AppView::Epub { reader, .. } = &self.view {
                if reader.active_popover.is_some() {
                    return self.update(AppMessage::Epub(EpubMessage::ClosePopover));
                }
            }
            if self.fullscreen {
                return self.update(AppMessage::ToggleFullscreen);
            } else if matches!(self.view, AppView::Manga { .. } | AppView::Epub { .. }) {
                return self.exit_reader_to_previous_view();
            } else if let AppView::Detail(_) = self.view {
                return self.handle_detail_message(DetailMessage::BackToBrowse);
            } else if matches!(&self.view, AppView::Library(lib) if lib.active_series_detail.is_some())
            {
                return self.handle_library_message(LibraryMessage::BackToSeriesGrid);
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

            // WASD (Manga reader only so EPUB 'S' opens Reading Settings) & Vim J/K & N/P chapter keys
            Key::Character("d")
            | Key::Character("D")
            | Key::Character("s")
            | Key::Character("S")
                if is_manga_view =>
            {
                Some(NavIntent::NextPage)
            }
            Key::Character("j") | Key::Character("J") if is_reader_view => {
                Some(NavIntent::NextPage)
            }
            Key::Character("a")
            | Key::Character("A")
            | Key::Character("w")
            | Key::Character("W")
                if is_manga_view =>
            {
                Some(NavIntent::PrevPage)
            }
            Key::Character("k") | Key::Character("K") if is_reader_view => {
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
                // 'o' / 'O' or 'h' / 'H': Toggle HUD
                Key::Character("o") | Key::Character("O") | Key::Character("h") | Key::Character("H") => {
                    if let AppView::Manga { .. } = &self.view {
                        self.update(AppMessage::Manga(MangaMessage::ToggleOsd))
                    } else if let AppView::Epub { .. } = &self.view {
                        self.update(AppMessage::Epub(EpubMessage::ToggleHud))
                    } else {
                        Task::none()
                    }
                }
                // '?': Toggle Keyboard Shortcuts popover
                Key::Character("?") => {
                    if let AppView::Manga { .. } = &self.view {
                        self.update(AppMessage::Manga(MangaMessage::TogglePopover(
                            ui::manga::ReaderPopover::Shortcuts,
                        )))
                    } else if let AppView::Epub { .. } = &self.view {
                        self.update(AppMessage::Epub(EpubMessage::TogglePopover(
                            ui::epub::EpubPopover::Shortcuts,
                        )))
                    } else {
                        Task::none()
                    }
                }
                // EPUB-specific quick keys: T (TOC), S (Settings), I (Shortcuts), +/- (font size)
                Key::Character("t") | Key::Character("T") => {
                    if let AppView::Epub { .. } = &self.view {
                        self.update(AppMessage::Epub(EpubMessage::TogglePopover(
                            ui::epub::EpubPopover::Toc,
                        )))
                    } else {
                        Task::none()
                    }
                }
                Key::Character("s") | Key::Character("S") => {
                    if let AppView::Epub { .. } = &self.view {
                        self.update(AppMessage::Epub(EpubMessage::TogglePopover(
                            ui::epub::EpubPopover::Settings,
                        )))
                    } else {
                        Task::none()
                    }
                }
                Key::Character("i") | Key::Character("I") => {
                    if let AppView::Epub { .. } = &self.view {
                        self.update(AppMessage::Epub(EpubMessage::TogglePopover(
                            ui::epub::EpubPopover::Shortcuts,
                        )))
                    } else {
                        Task::none()
                    }
                }
                Key::Character("+") | Key::Character("=") => {
                    if let AppView::Epub { .. } = &self.view {
                        self.update(AppMessage::Epub(EpubMessage::IncreaseFontSize))
                    } else {
                        Task::none()
                    }
                }
                Key::Character("-") => {
                    if let AppView::Epub { .. } = &self.view {
                        self.update(AppMessage::Epub(EpubMessage::DecreaseFontSize))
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
                if let Some(manga_id) = online_source_id {
                    let origin = self.current_root_origin();
                    let provider_id = if series_id < 0 {
                        self.db
                            .list_online_history(200)
                            .ok()
                            .and_then(|entries| {
                                entries
                                    .into_iter()
                                    .find(|e| e.manga_id == manga_id)
                                    .map(|e| e.source_id)
                            })
                            .unwrap_or_else(|| PRIMARY_SOURCE_ID.to_string())
                    } else {
                        self.db
                            .get_series_provider_id(series_id)
                            .unwrap_or_else(|_| PRIMARY_SOURCE_ID.to_string())
                    };
                    return self.open_remote_manga_detail(&provider_id, manga_id, origin);
                }
                let origin = self.current_root_origin();
                self.nav.enter_detail(origin);
                if let AppView::Library(ref mut library) = self.view {
                    library.detail_back_label = origin.back_button_label().to_string();
                    library
                        .update(LibraryMessage::SeriesSelected(series_id))
                        .map(AppMessage::Library)
                } else {
                    Task::none()
                }
            }
            LibraryMessage::BackToSeriesGrid => {
                let origin = self.nav.exit_detail(RootOrigin::Library);
                if origin == RootOrigin::Library {
                    self.shell_state.current_tab = NavTab::Library;
                    if let AppView::Library(ref mut library) = self.view {
                        library
                            .update(LibraryMessage::BackToSeriesGrid)
                            .map(AppMessage::Library)
                    } else {
                        Task::none()
                    }
                } else {
                    if let AppView::Library(ref mut library) = self.view {
                        let _ = library.update(LibraryMessage::BackToSeriesGrid);
                    }
                    self.navigate_to_root(origin)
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
                self.nav.enter_reader_from_local_detail(series_id);

                self.open_local_chapter(ch, all_chapters, chapter_index, series_title, None)
            }
            LibraryMessage::ResumeOrReadSeries {
                series_id,
                chapter_index,
                start_page,
            } => {
                let all_chapters = self.db.get_series_chapters(series_id).unwrap_or_default();
                let Some(ch) = all_chapters.get(chapter_index).cloned() else {
                    self.shell_state.error_banner =
                        Some("Selected chapter could not be found in series.".to_string());
                    return Task::none();
                };
                let series_title = self
                    .db
                    .get_series_by_id(series_id)
                    .ok()
                    .flatten()
                    .map(|s| s.series.title)
                    .unwrap_or_else(|| ch.title.clone());
                self.nav.enter_reader_from_local_detail(series_id);

                self.open_local_chapter(
                    ch,
                    all_chapters,
                    chapter_index,
                    series_title,
                    Some(start_page),
                )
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
            LibraryMessage::ToggleSeriesFavorite(series_id) if series_id < 0 => Task::none(),
            LibraryMessage::RequestDeleteSeries(series_id) if series_id < 0 => Task::none(),
            LibraryMessage::ContextMenuAction(action) => {
                use ui::components::context_menu::ContextMenuAction;
                match action {
                    ContextMenuAction::OpenSeries(series_id) if series_id < 0 => {
                        if let AppView::Library(ref mut library) = self.view {
                            let _ = library.update(LibraryMessage::DismissContextMenu);
                        }
                        self.handle_library_message(LibraryMessage::SeriesSelected(series_id))
                    }
                    ContextMenuAction::ToggleFavorite(series_id)
                    | ContextMenuAction::RemoveSeriesFromDb(series_id)
                    | ContextMenuAction::RequestDeleteSeriesFromDisk { series_id, .. }
                        if series_id < 0 =>
                    {
                        if let AppView::Library(ref mut library) = self.view {
                            let _ = library.update(LibraryMessage::DismissContextMenu);
                        }
                        Task::none()
                    }
                    other_action => {
                        if let AppView::Library(ref mut library) = self.view {
                            let task = library
                                .update(LibraryMessage::ContextMenuAction(other_action))
                                .map(AppMessage::Library);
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

                // Cancel any active downloader tasks matching the series or chapter being deleted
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
                                for task in self.downloader.get_tasks() {
                                    if task_matches_chapter_file(&task, file_path) {
                                        self.downloader.cancel(&task.id);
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
                let should_refresh_favorites = is_mutating_library_message(&other);
                if let AppView::Library(ref mut library) = self.view {
                    let task = library.update(other).map(AppMessage::Library);
                    if should_refresh_favorites {
                        self.refresh_favorites_count();
                    }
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
    fn resolve_source(&self, source_id: &str) -> Result<Arc<dyn MangaSource>, String> {
        let id = if source_id.trim().is_empty() {
            PRIMARY_SOURCE_ID
        } else {
            source_id.trim()
        };
        let guard = self
            .source_registry
            .read()
            .map_err(|_| "Source registry lock poisoned".to_string())?;
        guard.resolve_or_err(id).map_err(|e| e.to_string())
    }

    fn available_source_summaries(&self) -> Vec<types::SourceSummary> {
        self.source_registry
            .read()
            .map(|reg| reg.list_summaries())
            .unwrap_or_default()
    }

    fn build_browse_view(&self, for_search: bool) -> BrowseView {
        let available_sources = self.available_source_summaries();
        let active_summary = available_sources
            .iter()
            .find(|s| s.id == self.active_source_id);
        let active_name = active_summary
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "MangaDex".to_string());
        let supports_discovery = active_summary
            .map(|s| s.capabilities.supports_discovery_shelves)
            .unwrap_or(true);
        let viewport_width = (self.window_size.width - ui::shell::SHELL_RAIL_WIDTH).max(320.0);
        let continue_reading = self.db.list_continue_reading(15).unwrap_or_default();
        let cached = self.cached_source_browse.get(&self.active_source_id);

        if for_search || !supports_discovery {
            let filter = types::CatalogFilter {
                sort: if for_search {
                    types::CatalogSort::Latest
                } else {
                    types::CatalogSort::Popular
                },
                origin_lang: types::OriginLangFilter::All,
                query: None,
            };
            let title = if for_search && supports_discovery {
                "Latest Catalog".to_string()
            } else {
                active_name
            };
            let (catalog_items, catalog_total, is_loading_more) = if !for_search {
                if let Some(c) = cached.filter(|c| !c.catalog_items.is_empty()) {
                    (c.catalog_items.clone(), c.catalog_total, false)
                } else {
                    (Vec::new(), 0, true)
                }
            } else {
                (Vec::new(), 0, true)
            };
            let offset = catalog_items.len();
            let has_more = is_loading_more || offset < catalog_total;

            BrowseView {
                mode: types::BrowseMode::CatalogGrid {
                    title,
                    filter,
                    offset,
                    has_more,
                    is_loading_more,
                },
                viewport_width,
                active_source_id: self.active_source_id.clone(),
                available_sources,
                continue_reading,
                catalog_items,
                catalog_total,
                cached_covers: self.cached_covers.clone(),
                is_loading: is_loading_more,
                ..Default::default()
            }
        } else {
            let shelves = cached.map(|c| c.shelves.clone()).unwrap_or_default();
            let mut browse = BrowseView {
                mode: types::BrowseMode::DiscoveryHome,
                viewport_width,
                active_source_id: self.active_source_id.clone(),
                available_sources,
                continue_reading,
                shelves: shelves.clone(),
                cached_covers: self.cached_covers.clone(),
                ..Default::default()
            };
            if shelves.is_empty() {
                browse.mark_all_shelves_loading();
            }
            browse
        }
    }

    fn load_active_browse_content(&mut self) -> Task<AppMessage> {
        let mode_snapshot = if let AppView::Browse(ref browse) = self.view {
            browse.mode.clone()
        } else {
            return Task::none();
        };

        match mode_snapshot {
            types::BrowseMode::DiscoveryHome => self.fetch_missing_discovery_shelves(false),
            types::BrowseMode::CatalogGrid {
                filter,
                offset,
                is_loading_more,
                ..
            } => {
                if is_loading_more && offset == 0 {
                    self.fetch_catalog_page(filter, 0)
                } else {
                    Task::none()
                }
            }
        }
    }

    fn find_cached_browse_item(&self, source_id: &str, manga_id: &str) -> Option<MangaItem> {
        if let AppView::Browse(ref browse) = self.view {
            for items in browse.shelves.values() {
                if let Some(found) = items.iter().find(|it| it.id == manga_id) {
                    return Some(found.clone());
                }
            }
            if let Some(found) = browse.catalog_items.iter().find(|it| it.id == manga_id) {
                return Some(found.clone());
            }
            if let Some(found) = browse.items.iter().find(|it| it.id == manga_id) {
                return Some(found.clone());
            }
            if let Some(cr) = browse
                .continue_reading
                .iter()
                .find(|it| it.remote_manga_id.as_deref() == Some(manga_id))
            {
                return Some(MangaItem {
                    id: manga_id.to_string(),
                    title: cr.title.clone(),
                    cover_url: cr.cover_url.clone().unwrap_or_default(),
                    description: String::new(),
                    status: String::new(),
                    tags: Vec::new(),
                    author: None,
                    latest_chapter: None,
                    updated_at: None,
                    source: if cr.source_id.trim().is_empty() {
                        source_id.to_string()
                    } else {
                        cr.source_id.clone()
                    },
                    in_library: false,
                });
            }
        }
        if let Some(cached) = self.cached_source_browse.get(source_id) {
            for items in cached.shelves.values() {
                if let Some(found) = items.iter().find(|it| it.id == manga_id) {
                    return Some(found.clone());
                }
            }
            if let Some(found) = cached.catalog_items.iter().find(|it| it.id == manga_id) {
                return Some(found.clone());
            }
        }
        None
    }

    fn open_remote_manga_detail(
        &mut self,
        source_id: &str,
        manga_id: String,
        origin: RootOrigin,
    ) -> Task<AppMessage> {
        let cached_cover = if let AppView::Browse(ref browse) = self.view {
            browse
                .cached_covers
                .get(&manga_id)
                .cloned()
                .or_else(|| self.cached_covers.get(&manga_id).cloned())
        } else {
            self.cached_covers.get(&manga_id).cloned()
        }
        .or_else(|| {
            let disk_candidate = cover_cache_path(&self.covers_dir, source_id, &manga_id);
            if disk_candidate.is_file() {
                Some(disk_candidate)
            } else {
                None
            }
        });

        let source = match self.resolve_source(source_id) {
            Ok(s) => s,
            Err(e) => {
                self.shell_state.error_banner = Some(e);
                return Task::none();
            }
        };

        let resolved_source_id = source.id().to_string();
        let mut placeholder_item = self
            .find_cached_browse_item(&resolved_source_id, &manga_id)
            .unwrap_or_else(|| MangaItem {
                id: manga_id.clone(),
                title: "Loading series...".to_string(),
                cover_url: String::new(),
                description: String::new(),
                status: String::new(),
                tags: Vec::new(),
                author: None,
                latest_chapter: None,
                updated_at: None,
                source: resolved_source_id.clone(),
                in_library: false,
            });
        placeholder_item.in_library = self
            .db
            .is_series_in_library(&placeholder_item.id, &placeholder_item.title)
            .unwrap_or(placeholder_item.in_library);

        let last_read = self
            .db
            .get_last_read_online_chapter(&resolved_source_id, &manga_id)
            .ok()
            .flatten();

        self.active_remote_source_id = resolved_source_id;
        self.load_generation = self.load_generation.wrapping_add(1);
        let gen = self.load_generation;

        self.nav.enter_detail(origin);
        self.shell_state.current_tab = origin.nav_tab();
        self.view = AppView::Detail(
            DetailView::new(
                MangaDetail {
                    item: placeholder_item,
                    chapters: Vec::new(),
                },
                cached_cover.clone(),
            )
            .with_loading_chapters(true)
            .with_last_read(last_read)
            .with_back_label(origin.back_button_label()),
        );

        Task::perform(
            async move {
                let detail = source
                    .get_manga_details(&manga_id)
                    .await
                    .map_err(|e| e.to_string())?;
                Ok((detail, cached_cover))
            },
            move |result| AppMessage::MangaDetailLoaded {
                generation: gen,
                origin,
                result,
            },
        )
    }

    fn handle_browse_message(&mut self, browse_msg: BrowseMessage) -> Task<AppMessage> {
        match browse_msg {
            BrowseMessage::GoDiscoveryHome => {
                let continue_reading = self.db.list_continue_reading(15).unwrap_or_default();
                let active_shelves = self
                    .cached_source_browse
                    .get(&self.active_source_id)
                    .map(|c| c.shelves.clone())
                    .unwrap_or_default();
                if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::GoDiscoveryHome);
                    browse.continue_reading = continue_reading;
                    for (section, items) in active_shelves {
                        browse.shelves.entry(section).or_insert(items);
                    }
                }
                self.fetch_missing_discovery_shelves(false)
            }
            BrowseMessage::RefreshDiscovery => {
                // Keep active `in_flight_covers` intact so in-progress downloads aren't duplicated.
                let continue_reading = self.db.list_continue_reading(15).unwrap_or_default();
                let in_catalog = if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::RefreshDiscovery);
                    browse.continue_reading = continue_reading;
                    match &browse.mode {
                        types::BrowseMode::CatalogGrid { filter, .. } => Some(filter.clone()),
                        types::BrowseMode::DiscoveryHome => None,
                    }
                } else {
                    None
                };

                if let Some(filter) = in_catalog {
                    if let Some(entry) = self.cached_source_browse.get_mut(&self.active_source_id) {
                        entry.catalog_items.clear();
                        entry.catalog_total = 0;
                    }
                    self.fetch_catalog_page(filter, 0)
                } else {
                    if let Some(entry) = self.cached_source_browse.get_mut(&self.active_source_id) {
                        entry.shelves.clear();
                    }
                    self.fetch_missing_discovery_shelves(true)
                }
            }
            BrowseMessage::ToggleLatestHot(hot) => {
                let section = if hot {
                    types::DiscoverySectionKind::LatestUpdatesHot
                } else {
                    types::DiscoverySectionKind::LatestUpdatesNew
                };
                let cached = self
                    .cached_source_browse
                    .get(&self.active_source_id)
                    .and_then(|c| c.shelves.get(&section))
                    .cloned();
                if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::ToggleLatestHot(hot));
                    if let Some(items) = cached {
                        let _ = browse.update(BrowseMessage::DiscoveryShelfLoaded {
                            section,
                            items,
                        });
                        return Task::none();
                    }
                    browse.loading_shelves.insert(section);
                }
                self.fetch_single_discovery_shelf(section)
            }
            BrowseMessage::SelectSource(source_id) => {
                if let Err(e) = self.resolve_source(&source_id) {
                    self.shell_state.error_banner = Some(e);
                    if let AppView::Browse(ref mut browse) = self.view {
                        browse.source_dropdown_open = false;
                    }
                    return Task::none();
                }
                self.active_source_id = source_id.clone();
                let _ = self.db.set_setting("active_source_id", &source_id);
                self.discovery_generation = self.discovery_generation.wrapping_add(1);
                self.catalog_generation = self.catalog_generation.wrapping_add(1);
                self.view = AppView::Browse(self.build_browse_view(false));
                self.push_sources_window_state();
                self.load_active_browse_content()
            }
            BrowseMessage::OpenManageSources => {
                if let AppView::Browse(ref mut browse) = self.view {
                    browse.source_dropdown_open = false;
                }
                self.open_sources_window_or_fallback()
            }
            BrowseMessage::SelectOriginFilter(origin) => {
                let catalog_filter = if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::SelectOriginFilter(origin));
                    match &browse.mode {
                        types::BrowseMode::CatalogGrid { filter, .. } => Some(filter.clone()),
                        types::BrowseMode::DiscoveryHome => None,
                    }
                } else {
                    None
                };
                if let Some(filter) = catalog_filter {
                    self.fetch_catalog_page(filter, 0)
                } else {
                    self.fetch_missing_discovery_shelves(false)
                }
            }
            BrowseMessage::OpenViewAll { title, filter } => {
                if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::OpenViewAll {
                        title,
                        filter: filter.clone(),
                    });
                }
                self.fetch_catalog_page(filter, 0)
            }
            BrowseMessage::SearchSubmit => {
                let catalog_filter = if let AppView::Browse(ref mut browse) = self.view {
                    let _ = browse.update(BrowseMessage::SearchSubmit);
                    match &browse.mode {
                        types::BrowseMode::CatalogGrid { filter, .. } => Some(filter.clone()),
                        types::BrowseMode::DiscoveryHome => None,
                    }
                } else {
                    None
                };

                if let Some(filter) = catalog_filter {
                    self.fetch_catalog_page(filter, 0)
                } else {
                    self.fetch_missing_discovery_shelves(false)
                }
            }
            BrowseMessage::CatalogScrolled(viewport) => {
                let should_load = if let AppView::Browse(ref browse) = self.view {
                    browse.should_auto_load_more(viewport.relative_offset().y)
                } else {
                    false
                };
                if should_load {
                    self.handle_browse_message(BrowseMessage::LoadMoreCatalog)
                } else {
                    Task::none()
                }
            }
            BrowseMessage::LoadMoreCatalog => {
                let next_req = if let AppView::Browse(ref mut browse) = self.view {
                    browse.begin_load_more()
                } else {
                    None
                };
                if let Some((filter, offset)) = next_req {
                    self.fetch_catalog_page(filter, offset)
                } else {
                    Task::none()
                }
            }
            BrowseMessage::ContinueReadingSelected(item) => {
                if let Some(series_id) = item.local_series_id {
                    if let Ok(Some(swc)) = self.db.get_series_by_id(series_id) {
                        if is_standalone_local_book(&swc.chapters) {
                            self.nav.enter_reader_direct(RootOrigin::Browse);
                            return self.open_local_chapter(
                                swc.chapters[0].clone(),
                                swc.chapters.clone(),
                                0,
                                swc.series.title.clone(),
                                None,
                            );
                        }
                    }
                    self.nav.enter_detail(RootOrigin::Browse);
                    self.shell_state.current_tab = NavTab::Browse;
                    self.view = AppView::Library(
                        self.build_library_view(Some(series_id), RootOrigin::Browse),
                    );
                    return Task::none();
                }
                if let Some(manga_id) = item.remote_manga_id {
                    let src_id = if item.source_id.trim().is_empty() {
                        PRIMARY_SOURCE_ID.to_string()
                    } else {
                        item.source_id
                    };
                    return self.open_remote_manga_detail(&src_id, manga_id, RootOrigin::Browse);
                }
                Task::none()
            }
            BrowseMessage::CategorySelected(cat) => {
                let filter = types::CatalogFilter {
                    sort: match cat {
                        BrowseCategory::Popular => types::CatalogSort::Popular,
                        BrowseCategory::Latest => types::CatalogSort::Latest,
                    },
                    origin_lang: types::OriginLangFilter::All,
                    query: None,
                };
                let title = match cat {
                    BrowseCategory::Popular => "Most Popular".to_string(),
                    BrowseCategory::Latest => "Latest Updates".to_string(),
                };
                self.handle_browse_message(BrowseMessage::OpenViewAll { title, filter })
            }
            BrowseMessage::MangaSelected(manga_id) => {
                let src_id = self.active_source_id.clone();
                self.open_remote_manga_detail(&src_id, manga_id, RootOrigin::Browse)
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

    fn queue_cover_downloads(&mut self, source_id: &str, items: &[MangaItem]) -> Task<AppMessage> {
        let source = self
            .source_registry
            .read()
            .ok()
            .and_then(|reg| reg.get(source_id));

        let client = self.cover_http_client.clone();
        let semaphore = self.cover_semaphore.clone();
        let mut cover_tasks = Vec::new();
        let covers_dir = self.covers_dir.clone();
        let src_id_owned = source_id.to_string();
        for item in items {
            if item.cover_url.is_empty()
                || self.cached_covers.contains_key(&item.id)
                || !self.in_flight_covers.insert(item.id.clone())
            {
                continue;
            }
            let c = client.clone();
            let sem = semaphore.clone();
            let h = source
                .as_ref()
                .map(|s| s.image_headers_for_url(&item.cover_url))
                .unwrap_or_default();
            let s_id = src_id_owned.clone();
            let m_id = item.id.clone();
            let m_id_msg = item.id.clone();
            let m_id_skip = item.id.clone();
            let c_url = item.cover_url.clone();
            let c_dir = covers_dir.clone();
            cover_tasks.push(Task::perform(
                async move {
                    let _permit = sem.acquire_owned().await.ok();
                    download_cover_for_source(&c, &s_id, &m_id, &c_url, &h, &c_dir).await
                },
                move |res| match res {
                    Ok(path) => AppMessage::CoverCached {
                        manga_id: m_id_msg.clone(),
                        path,
                    },
                    Err(_) => AppMessage::CoverCacheSkipped(m_id_skip.clone()),
                },
            ));
        }
        Task::batch(cover_tasks)
    }

    fn fetch_missing_discovery_shelves(&mut self, force_refresh: bool) -> Task<AppMessage> {
        if force_refresh {
            self.discovery_generation = self.discovery_generation.wrapping_add(1);
        }
        let active_latest = if let AppView::Browse(ref browse) = self.view {
            browse.active_latest_section()
        } else {
            types::DiscoverySectionKind::LatestUpdatesHot
        };

        let sections = [
            types::DiscoverySectionKind::MostFollowsNew,
            active_latest,
            types::DiscoverySectionKind::MostPopular,
            types::DiscoverySectionKind::ManhwaSpotlight,
            types::DiscoverySectionKind::TopRated,
        ];

        let mut tasks = Vec::new();
        for section in sections {
            let has_cached = self
                .cached_source_browse
                .get(&self.active_source_id)
                .is_some_and(|c| c.shelves.contains_key(&section));
            if force_refresh || !has_cached {
                if let AppView::Browse(ref mut browse) = self.view {
                    browse.loading_shelves.insert(section);
                }
                tasks.push(self.fetch_single_discovery_shelf(section));
            }
        }
        Task::batch(tasks)
    }

    fn fetch_single_discovery_shelf(
        &self,
        section: types::DiscoverySectionKind,
    ) -> Task<AppMessage> {
        let gen = self.discovery_generation;
        let source_id = self.active_source_id.clone();
        let source_id_async = source_id.clone();
        let mangadex = self.mangadex.clone();
        let resolved = self.resolve_source(&source_id);
        Task::perform(
            async move {
                if source_id_async == PRIMARY_SOURCE_ID {
                    let res = match section {
                        types::DiscoverySectionKind::MostFollowsNew => {
                            mangadex.fetch_most_follows_new(15, 0).await
                        }
                        types::DiscoverySectionKind::MostPopular => {
                            mangadex.fetch_most_popular(15, 0).await
                        }
                        types::DiscoverySectionKind::LatestUpdatesHot => {
                            mangadex.fetch_latest_updates(true, 15, 0).await
                        }
                        types::DiscoverySectionKind::LatestUpdatesNew => {
                            mangadex.fetch_latest_updates(false, 15, 0).await
                        }
                        types::DiscoverySectionKind::TopRated => {
                            mangadex.fetch_top_rated(15, 0).await
                        }
                        types::DiscoverySectionKind::ManhwaSpotlight => {
                            mangadex.fetch_manhwa_spotlight(15, 0).await
                        }
                        types::DiscoverySectionKind::ContinueReading => Ok((Vec::new(), 0)),
                    };
                    res.map(|(items, _total)| items).map_err(|e| e.to_string())
                } else {
                    let source = resolved?;
                    source
                        .fetch_discovery(section, 15)
                        .await
                        .map_err(|e| e.to_string())
                }
            },
            move |result| AppMessage::DiscoveryShelfLoaded {
                generation: gen,
                source_id: source_id.clone(),
                section,
                result,
            },
        )
    }

    fn fetch_catalog_page(&mut self, filter: types::CatalogFilter, offset: usize) -> Task<AppMessage> {
        if offset == 0 {
            self.catalog_generation = self.catalog_generation.wrapping_add(1);
        }
        let gen = self.catalog_generation;
        let source_id = self.active_source_id.clone();
        let source_id_async = source_id.clone();
        let mangadex = self.mangadex.clone();
        let resolved = self.resolve_source(&source_id);
        Task::perform(
            async move {
                if source_id_async == PRIMARY_SOURCE_ID {
                    mangadex
                        .fetch_catalog(&filter, 24, offset)
                        .await
                        .map_err(|e| e.to_string())
                } else {
                    let source = resolved?;
                    MangaSource::fetch_catalog(&*source, &filter, 24, offset)
                        .await
                        .map_err(|e| e.to_string())
                }
            },
            move |result| AppMessage::CatalogPageLoaded {
                generation: gen,
                source_id: source_id.clone(),
                offset,
                result,
            },
        )
    }

    // ========================================================================
    // DETAIL ACTIONS
    // ========================================================================
    fn handle_detail_message(&mut self, detail_msg: DetailMessage) -> Task<AppMessage> {
        match detail_msg {
            DetailMessage::BackToBrowse => {
                self.load_generation = self.load_generation.wrapping_add(1);
                let origin = self.nav.exit_detail(RootOrigin::Browse);
                self.navigate_to_root(origin)
            }
            DetailMessage::ToggleLibrary => {
                if let AppView::Detail(ref mut detail_view) = self.view {
                    let target_state = !detail_view.in_library;
                    let remote_manga_id = detail_view.detail.item.id.clone();
                    let remote_source_id = if !detail_view.detail.item.source.trim().is_empty() {
                        detail_view.detail.item.source.clone()
                    } else {
                        self.active_remote_source_id.clone()
                    };
                    match self.db.set_series_in_library(
                        &remote_manga_id,
                        &remote_source_id,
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
                    match open_url_in_browser(url) {
                        Ok(()) => {
                            self.shell_state.error_banner = Some(format!(
                                "Chapter {} is externally hosted ({}) and cannot be downloaded from MangaDex — opened in your browser.",
                                ch.chapter_number, url
                            ));
                        }
                        Err(err) => {
                            self.shell_state.error_banner = Some(format!(
                                "Chapter {} is externally hosted, but the link could not be opened: {}",
                                ch.chapter_number, err
                            ));
                        }
                    }
                    return Task::none();
                }
                let (manga_id, manga_title) = if let AppView::Detail(ref detail_view) = self.view {
                    (detail_view.detail.item.id.clone(), detail_view.detail.item.title.clone())
                } else {
                    return Task::none();
                };

                let src_id = if !ch.source_id.trim().is_empty() {
                    ch.source_id.clone()
                } else {
                    self.active_remote_source_id.clone()
                };
                match self.resolve_source(&src_id) {
                    Ok(provider) => {
                        if let Err(e) = self.downloader.enqueue(&manga_id, &manga_title, ch, provider) {
                            self.shell_state.error_banner = Some(format!("Failed to enqueue download: {}", e));
                        }
                    }
                    Err(e) => {
                        self.shell_state.error_banner = Some(e);
                    }
                }
                self.shell_state.downloads_count = self.downloader.active_downloads_count();
                Task::none()
            }
            DetailMessage::DownloadSelected => {
                let mut to_enqueue = Vec::new();
                let mut skipped_external = 0usize;
                if let AppView::Detail(ref detail_view) = self.view {
                    let manga_id = detail_view.detail.item.id.clone();
                    let manga_title = detail_view.detail.item.title.clone();
                    for ch in &detail_view.detail.chapters {
                        if detail_view.selected_chapters.contains(&ch.id) {
                            if ch.external_url.as_deref().is_some_and(|u| !u.trim().is_empty()) {
                                skipped_external += 1;
                                continue;
                            }
                            to_enqueue.push((manga_id.clone(), manga_title.clone(), ch.clone()));
                        }
                    }
                }
                for (manga_id, manga_title, ch) in to_enqueue {
                    let src_id = if !ch.source_id.trim().is_empty() {
                        ch.source_id.clone()
                    } else {
                        self.active_remote_source_id.clone()
                    };
                    match self.resolve_source(&src_id) {
                        Ok(provider) => {
                            if let Err(e) = self.downloader.enqueue(&manga_id, &manga_title, &ch, provider) {
                                self.shell_state.error_banner =
                                    Some(format!("Failed to enqueue download: {}", e));
                                break;
                            }
                        }
                        Err(e) => {
                            self.shell_state.error_banner = Some(e);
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
                Task::none()
            }
            DetailMessage::ReadChapter(ch) => {
                if let Some(url) = ch.external_url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
                    match open_url_in_browser(url) {
                        Ok(()) => {
                            self.shell_state.error_banner = Some(format!(
                                "Chapter {} is hosted externally ({}) — opened in your default browser.",
                                ch.chapter_number, url
                            ));
                        }
                        Err(err) => {
                            self.shell_state.error_banner = Some(format!(
                                "Chapter {} is hosted externally, but the link could not be opened: {}",
                                ch.chapter_number, err
                            ));
                        }
                    }
                    return Task::none();
                }
                let chapter_index = if let AppView::Detail(ref detail_view) = self.view {
                    detail_view
                        .detail
                        .chapters
                        .iter()
                        .position(|c| c.id == ch.id)
                        .unwrap_or(0)
                } else {
                    0
                };
                self.open_detail_chapter(chapter_index, None)
            }
            DetailMessage::ResumeOrRead {
                chapter_index,
                start_page,
            } => self.open_detail_chapter(chapter_index, Some(start_page)),
            other => {
                if let AppView::Detail(ref mut detail_view) = self.view {
                    detail_view.update(other).map(AppMessage::Detail)
                } else {
                    Task::none()
                }
            }
        }
    }

    fn open_detail_chapter(
        &mut self,
        chapter_index: usize,
        initial_page: Option<usize>,
    ) -> Task<AppMessage> {
        let snapshot = if let AppView::Detail(ref mut detail_view) = self.view {
            let loading_id = detail_view
                .detail
                .chapters
                .get(chapter_index)
                .filter(|c| {
                    c.external_url
                        .as_deref()
                        .map(str::trim)
                        .is_none_or(|u| u.is_empty())
                })
                .map(|c| c.id.clone());
            detail_view.set_loading_chapter(loading_id);

            let manga_id = detail_view.detail.item.id.clone();
            let manga_title = detail_view.detail.item.title.clone();
            let cover_url = detail_view.detail.item.cover_url.clone();
            let all_chapters = detail_view.detail.chapters.clone();
            let source_id = if !detail_view.detail.item.source.trim().is_empty() {
                detail_view.detail.item.source.clone()
            } else {
                self.active_remote_source_id.clone()
            };
            Some((
                detail_view.detail.clone(),
                detail_view.cached_cover.clone(),
                source_id,
                manga_id,
                manga_title,
                cover_url,
                all_chapters,
            ))
        } else {
            None
        };

        if let Some((detail, cached_cover, source_id, manga_id, manga_title, cover_url, all_chapters)) =
            snapshot
        {
            self.nav
                .enter_reader_from_online_detail(detail, cached_cover, source_id);
            self.stream_remote_chapter(
                manga_id,
                manga_title,
                cover_url,
                all_chapters,
                chapter_index,
                initial_page,
            )
        } else {
            Task::none()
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
                self.shell_state.downloads_count = self.downloader.active_downloads_count();
                Task::none()
            }
            DownloadsMessage::ResumeTask(ref id) => {
                self.downloader.resume(id);
                if let AppView::Downloads(ref mut view) = self.view {
                    let _ = view.update(dl_msg);
                }
                self.shell_state.downloads_count = self.downloader.active_downloads_count();
                Task::none()
            }
            DownloadsMessage::CancelTask(ref id) => {
                self.downloader.cancel(id);
                if let AppView::Downloads(ref mut view) = self.view {
                    let _ = view.update(dl_msg);
                }
                self.shell_state.downloads_count = self.downloader.active_downloads_count();
                Task::none()
            }
            DownloadsMessage::ClearCompleted => {
                self.downloader.clear_completed();
                if let AppView::Downloads(ref mut view) = self.view {
                    let _ = view.update(dl_msg);
                }
                self.shell_state.downloads_count = self.downloader.active_downloads_count();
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
                                let provider_id = self
                                    .db
                                    .get_series_provider_id(series_id)
                                    .unwrap_or_else(|_| PRIMARY_SOURCE_ID.to_string());
                                return self.open_remote_manga_detail(
                                    &provider_id,
                                    source_id,
                                    RootOrigin::Favorites,
                                );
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

                self.nav.enter_detail(RootOrigin::Favorites);
                self.shell_state.current_tab = NavTab::Favorites;
                self.view = AppView::Library(
                    self.build_library_view(Some(series_id), RootOrigin::Favorites),
                );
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
            SettingsMessage::OpenSourcesWindow => self.open_sources_window_or_fallback(),
            SettingsMessage::TestFormSource => {
                let built = if let AppView::Settings(ref mut view) = self.view {
                    let res = view.source_form.build_config(&view.custom_sources);
                    let _ = view.update(SettingsMessage::TestFormSource);
                    Some(res)
                } else {
                    None
                };
                if let Some(Ok(cfg)) = built {
                    return Task::perform(
                        async move {
                            let src = build_source_from_config(&cfg).map_err(|e| e.to_string())?;
                            src.test_connection().await.map_err(|e| e.to_string())
                        },
                        |result| AppMessage::SourceTestFinished {
                            source_id: None,
                            result,
                        },
                    );
                }
                Task::none()
            }
            SettingsMessage::TestSavedSource(ref id) => {
                let target_id = id.clone();
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg.clone());
                }
                let cfg_opt = self
                    .db
                    .list_custom_sources()
                    .ok()
                    .and_then(|list| list.into_iter().find(|s| s.id == target_id));
                match cfg_opt {
                    Some(cfg) => Task::perform(
                        async move {
                            let src = build_source_from_config(&cfg).map_err(|e| e.to_string())?;
                            src.test_connection().await.map_err(|e| e.to_string())
                        },
                        move |result| AppMessage::SourceTestFinished {
                            source_id: Some(target_id.clone()),
                            result,
                        },
                    ),
                    None => Task::done(AppMessage::SourceTestFinished {
                        source_id: Some(target_id),
                        result: Err("Custom source not found in database".to_string()),
                    }),
                }
            }
            SettingsMessage::SaveFormSource => {
                let built = if let AppView::Settings(ref mut view) = self.view {
                    let res = view.source_form.build_config(&view.custom_sources);
                    let _ = view.update(SettingsMessage::SaveFormSource);
                    Some(res)
                } else {
                    None
                };
                if let Some(Ok(cfg)) = built {
                    if let Err(e) = self.db.upsert_custom_source(&cfg) {
                        self.shell_state.error_banner =
                            Some(format!("Failed to save custom source: {e}"));
                    } else {
                        self.cached_source_browse.remove(&cfg.id);
                        self.reload_sources_from_db();
                        if let AppView::Settings(ref mut view) = self.view {
                            view.custom_sources = self.db.list_custom_sources().unwrap_or_default();
                        }
                        self.push_sources_window_state();
                    }
                }
                Task::none()
            }
            SettingsMessage::ToggleCustomSourceEnabled { ref id, enabled } => {
                let src_id = id.clone();
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                if let Err(e) = self.db.set_custom_source_enabled(&src_id, enabled) {
                    self.shell_state.error_banner =
                        Some(format!("Failed to update source state: {e}"));
                } else {
                    self.reload_sources_from_db();
                    if !enabled && self.active_source_id == src_id {
                        self.active_source_id = PRIMARY_SOURCE_ID.to_string();
                        let _ = self
                            .db
                            .set_setting("active_source_id", &self.active_source_id);
                    }
                    self.push_sources_window_state();
                }
                Task::none()
            }
            SettingsMessage::DeleteCustomSource(ref id) => {
                let src_id = id.clone();
                if let AppView::Settings(ref mut view) = self.view {
                    let _ = view.update(set_msg);
                }
                if let Err(e) = self.db.delete_custom_source(&src_id) {
                    self.shell_state.error_banner =
                        Some(format!("Failed to delete custom source: {e}"));
                } else {
                    self.cached_source_browse.remove(&src_id);
                    self.source_test_results.remove(&src_id);
                    self.reload_sources_from_db();
                    if self.active_source_id == src_id {
                        self.active_source_id = PRIMARY_SOURCE_ID.to_string();
                        let _ = self
                            .db
                            .set_setting("active_source_id", &self.active_source_id);
                    }
                    self.push_sources_window_state();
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

    fn reload_sources_from_db(&mut self) {
        let custom_sources = self.db.list_custom_sources().unwrap_or_default();
        if let Ok(mut reg) = self.source_registry.write() {
            let errs = reg.reload_custom_sources(&custom_sources);
            if !errs.is_empty() {
                self.shell_state.error_banner = Some(errs.join(" | "));
            }
        }
    }

    fn build_sources_window_state(&self) -> SourcesWindowStateDto {
        let installed_sources = self
            .db
            .list_custom_sources()
            .unwrap_or_default()
            .iter()
            .map(InstalledSourceDto::from_config)
            .collect();

        SourcesWindowStateDto {
            active_source_id: self.active_source_id.clone(),
            installed_sources,
            catalog: self.catalog_index.clone(),
            catalog_repo_url: self.catalog_repo_url.clone(),
            is_syncing_catalog: self.is_syncing_catalog,
            sync_status: self.catalog_sync_status.clone(),
            sync_error: self.catalog_sync_error.clone(),
            test_results: self.source_test_results.clone(),
            status_banner: self.sources_status_banner.clone(),
            error_banner: self.sources_error_banner.clone(),
        }
    }

    fn push_sources_window_state(&mut self) {
        let dto = self.build_sources_window_state();
        self.sources_window.push_state(dto);
    }

    fn sync_active_views_after_source_change(&mut self) {
        let summaries = self.available_source_summaries();
        if let AppView::Browse(ref mut browse) = self.view {
            browse.available_sources = summaries;
            browse.active_source_id = self.active_source_id.clone();
        } else if let AppView::Settings(ref mut view) = self.view {
            view.custom_sources = self.db.list_custom_sources().unwrap_or_default();
        }
    }

    fn open_sources_window_or_fallback(&mut self) -> Task<AppMessage> {
        self.push_sources_window_state();
        if let Err(err) = self.sources_window.open_or_focus() {
            self.shell_state.error_banner = Some(format!(
                "Pop-out WebView2 Sources window unavailable ({err}) — opened built-in Sources settings."
            ));
            return self.handle_shell_message(ShellMessage::TabSelected(NavTab::Settings));
        }
        Task::none()
    }

    fn activate_browse_source(
        &mut self,
        source_id: String,
        close_window: bool,
    ) -> Task<AppMessage> {
        if let Err(err) = self.resolve_source(&source_id) {
            self.sources_error_banner = Some(err);
            self.push_sources_window_state();
            return Task::none();
        }

        self.active_source_id = source_id.clone();
        let _ = self.db.set_setting("active_source_id", &source_id);
        self.discovery_generation = self.discovery_generation.wrapping_add(1);
        self.catalog_generation = self.catalog_generation.wrapping_add(1);

        if close_window {
            self.sources_window.hide();
        }

        self.shell_state.current_tab = NavTab::Browse;
        self.view = AppView::Browse(self.build_browse_view(false));
        self.push_sources_window_state();
        self.load_active_browse_content()
    }

    fn handle_sources_window_event(&mut self, ev: SourcesWindowEvent) -> Task<AppMessage> {
        match ev {
            SourcesWindowEvent::RequestRefresh => {
                self.push_sources_window_state();
                Task::none()
            }
            SourcesWindowEvent::SelectSource {
                source_id,
                close_window,
            } => {
                self.sources_error_banner = None;
                self.sources_status_banner = None;
                self.activate_browse_source(source_id, close_window)
            }
            SourcesWindowEvent::InstallCatalogSource { entry_id } => {
                self.sources_error_banner = None;
                self.sources_status_banner = None;

                let Some(entry) = self
                    .catalog_index
                    .sources
                    .iter()
                    .find(|e| e.id == entry_id)
                    .cloned()
                else {
                    self.sources_error_banner =
                        Some(format!("Catalog connector '{entry_id}' was not found."));
                    self.push_sources_window_state();
                    return Task::none();
                };

                let existing = self.db.list_custom_sources().unwrap_or_default();
                let cfg = match sources::catalog::entry_to_custom_config(&entry, &existing) {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        self.sources_error_banner = Some(e.to_string());
                        self.push_sources_window_state();
                        return Task::none();
                    }
                };

                if let Err(e) = self.db.upsert_custom_source(&cfg) {
                    self.sources_error_banner = Some(format!("Failed to save connector: {e}"));
                } else {
                    self.cached_source_browse.remove(&cfg.id);
                    self.reload_sources_from_db();
                    self.sync_active_views_after_source_change();
                    self.sources_status_banner =
                        Some(format!("Added '{}' to your installed sources.", cfg.name));
                }
                self.push_sources_window_state();
                Task::none()
            }
            SourcesWindowEvent::ToggleSourceEnabled { source_id, enabled } => {
                self.sources_error_banner = None;
                self.sources_status_banner = None;
                if source_id == PRIMARY_SOURCE_ID {
                    self.sources_error_banner =
                        Some("MangaDex is the primary built-in source and remains enabled.".to_string());
                    self.push_sources_window_state();
                    return Task::none();
                }

                if let Err(e) = self.db.set_custom_source_enabled(&source_id, enabled) {
                    self.sources_error_banner = Some(format!("Failed to update source: {e}"));
                    self.push_sources_window_state();
                    return Task::none();
                }

                self.reload_sources_from_db();
                let mut reset_task = Task::none();
                if !enabled && self.active_source_id == source_id {
                    reset_task = self.activate_browse_source(PRIMARY_SOURCE_ID.to_string(), false);
                } else {
                    self.sync_active_views_after_source_change();
                    self.push_sources_window_state();
                }
                reset_task
            }
            SourcesWindowEvent::DeleteSource { source_id } => {
                self.sources_error_banner = None;
                self.sources_status_banner = None;
                if source_id == PRIMARY_SOURCE_ID {
                    self.sources_error_banner =
                        Some("MangaDex cannot be removed.".to_string());
                    self.push_sources_window_state();
                    return Task::none();
                }

                if let Err(e) = self.db.delete_custom_source(&source_id) {
                    self.sources_error_banner = Some(format!("Failed to delete source: {e}"));
                    self.push_sources_window_state();
                    return Task::none();
                }

                self.cached_source_browse.remove(&source_id);
                self.source_test_results.remove(&source_id);
                self.reload_sources_from_db();

                let mut reset_task = Task::none();
                if self.active_source_id == source_id {
                    self.sources_status_banner = Some(format!(
                        "Removed '{source_id}' and switched back to MangaDex."
                    ));
                    reset_task = self.activate_browse_source(PRIMARY_SOURCE_ID.to_string(), false);
                } else {
                    self.sources_status_banner = Some(format!("Removed '{source_id}'."));
                    self.sync_active_views_after_source_change();
                    self.push_sources_window_state();
                }
                reset_task
            }
            SourcesWindowEvent::TestSource {
                source_id_or_entry_id,
                is_catalog,
            } => {
                let target_id = source_id_or_entry_id;
                let existing = self.db.list_custom_sources().unwrap_or_default();
                let cfg_res = if !is_catalog {
                    existing
                        .iter()
                        .find(|s| s.id == target_id)
                        .cloned()
                        .ok_or_else(|| "Custom source not found in database".to_string())
                } else if let Some(saved) = existing.iter().find(|s| s.id == target_id) {
                    Ok(saved.clone())
                } else if let Some(entry) = self
                    .catalog_index
                    .sources
                    .iter()
                    .find(|e| e.id == target_id)
                {
                    sources::catalog::entry_to_custom_config(entry, &existing)
                        .map_err(|e| e.to_string())
                } else {
                    Err(format!("Catalog connector '{target_id}' was not found"))
                };

                match cfg_res {
                    Ok(cfg) => {
                        self.source_test_results.insert(
                            target_id.clone(),
                            SourceTestResultDto {
                                is_testing: true,
                                ok: None,
                                message: "Testing connection...".to_string(),
                            },
                        );
                        self.push_sources_window_state();

                        let id_for_msg = target_id;
                        Task::perform(
                            async move {
                                let src =
                                    build_source_from_config(&cfg).map_err(|e| e.to_string())?;
                                src.test_connection().await.map_err(|e| e.to_string())
                            },
                            move |result| AppMessage::SourceTestFinished {
                                source_id: Some(id_for_msg.clone()),
                                result,
                            },
                        )
                    }
                    Err(err) => {
                        self.source_test_results.insert(
                            target_id,
                            SourceTestResultDto {
                                is_testing: false,
                                ok: Some(false),
                                message: err,
                            },
                        );
                        self.push_sources_window_state();
                        Task::none()
                    }
                }
            }
            SourcesWindowEvent::SaveCustomSource {
                id,
                name,
                kind,
                base_url,
                auth,
                manifest_json,
                activate,
                close_window,
            } => {
                self.sources_error_banner = None;
                self.sources_status_banner = None;

                let existing = self.db.list_custom_sources().unwrap_or_default();
                let editing_existing = id
                    .as_deref()
                    .and_then(|eid| existing.iter().find(|s| s.id == eid));

                match build_validated_custom_config(
                    id.as_deref(),
                    &name,
                    kind,
                    &base_url,
                    auth,
                    manifest_json.as_deref(),
                    editing_existing,
                    &existing,
                ) {
                    Ok(cfg) => {
                        if let Err(e) = self.db.upsert_custom_source(&cfg) {
                            self.sources_error_banner =
                                Some(format!("Failed to save custom source: {e}"));
                            self.push_sources_window_state();
                            Task::none()
                        } else {
                            let saved_id = cfg.id.clone();
                            self.cached_source_browse.remove(&saved_id);
                            self.reload_sources_from_db();
                            if activate {
                                self.activate_browse_source(saved_id, close_window)
                            } else {
                                self.sync_active_views_after_source_change();
                                self.sources_status_banner =
                                    Some(format!("Saved connector '{}'.", cfg.name));
                                self.push_sources_window_state();
                                Task::none()
                            }
                        }
                    }
                    Err(err) => {
                        self.sources_error_banner = Some(err);
                        self.push_sources_window_state();
                        Task::none()
                    }
                }
            }
            SourcesWindowEvent::SyncCatalogRepo { repo_url } => {
                self.sources_error_banner = None;
                self.sources_status_banner = None;

                let validated = match validate_source_url(&repo_url) {
                    Ok(u) => u,
                    Err(e) => {
                        self.catalog_sync_error = Some(e.to_string());
                        self.push_sources_window_state();
                        return Task::none();
                    }
                };

                self.catalog_repo_url = validated.clone();
                let _ = self.db.set_setting("catalog_repo_url", &validated);
                self.is_syncing_catalog = true;
                self.catalog_sync_error = None;
                self.catalog_sync_status = None;
                self.push_sources_window_state();

                let cache_dir = self.cache_dir.clone();
                Task::perform(
                    async move {
                        sources::catalog::sync_catalog_repo(&validated, &cache_dir)
                            .await
                            .map_err(|e| e.to_string())
                    },
                    AppMessage::CatalogSyncFinished,
                )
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
            BookFormat::Epub if !container.is_image_based() => {
                let total_spines = container.page_count();
                let initial_spine = book.last_page.min(total_spines.saturating_sub(1));
                let toc = container.toc();
                let mut reader = EpubReader::new(book_id, total_spines, initial_spine, toc);
                reader.is_fullscreen = self.fullscreen;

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
            BookFormat::Cbz | BookFormat::Cbr | BookFormat::Pdf | BookFormat::Epub => {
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

                let load_task = self.ensure_pages_loaded();
                let scroll_task = self.sync_long_strip_scroll();
                Task::batch([load_task, scroll_task])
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
            self.pending_reader_prefs = None;
            match open_url_in_browser(url) {
                Ok(()) => {
                    self.shell_state.error_banner = Some(format!(
                        "Chapter {} is hosted externally ({}) — opened in your default browser.",
                        ch.chapter_number, url
                    ));
                }
                Err(err) => {
                    self.shell_state.error_banner = Some(format!(
                        "Chapter {} is hosted externally, but the link could not be opened: {}",
                        ch.chapter_number, err
                    ));
                }
            }
            return Task::none();
        }

        let chapter_id = ch.id.clone();
        let chapter_number = ch.chapter_number.clone();
        let src_id = if !ch.source_id.trim().is_empty() {
            ch.source_id.clone()
        } else {
            self.active_remote_source_id.clone()
        };

        // Promote matching pre-fetched next-chapter staging cache immediately if available
        if let Some(staged) = self.next_chapter_staging.take() {
            if staged.chapter_id == chapter_id {
                let prefs = self.pending_reader_prefs.take();
                self.release_active_reader_handles();
                self.active_remote_cover_url = cover_url.clone();
                self.active_remote_source_id = src_id.clone();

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
                    source_id: src_id,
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

                let load_task = self.ensure_pages_loaded();
                let scroll_task = self.sync_long_strip_scroll();
                return Task::batch([load_task, scroll_task]);
            }
        }

        let source = match self.resolve_source(&src_id) {
            Ok(s) => s,
            Err(e) => {
                self.pending_reader_prefs = None;
                self.shell_state.error_banner = Some(e);
                return Task::none();
            }
        };

        self.load_generation = self.load_generation.wrapping_add(1);
        let gen = self.load_generation;

        Task::perform(
            async move {
                formats::RemoteChapterContainer::open_from_source(source, &chapter_id)
                    .await
                    .map_err(|e| e.to_string())
            },
            move |res| match res {
                Ok(container) => AppMessage::RemoteChapterOpened {
                    generation: gen,
                    source_id: src_id.clone(),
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

                let load_task = self.ensure_pages_loaded();
                let scroll_task = self.sync_long_strip_scroll();
                return Task::batch([load_task, scroll_task]);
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
            MangaMessage::BackToLibrary => self.exit_reader_to_previous_view(),
            MangaMessage::ToggleFullscreen => {
                self.update(AppMessage::ToggleFullscreen)
            }
            MangaMessage::JumpToChapter(target_idx) => {
                enum JumpTarget {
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

                let captured = if let AppView::Manga { reader, .. } = &mut self.view {
                    reader.active_popover = None;
                    let prefs = capture_reader_prefs(reader);
                    if let Some(ref info) = reader.chapter_info {
                        if target_idx < info.all_chapters.len() && target_idx != info.chapter_index {
                            Some((
                                prefs,
                                JumpTarget::Remote {
                                    manga_id: info.manga_id.clone(),
                                    manga_title: info.manga_title.clone(),
                                    all_chapters: info.all_chapters.clone(),
                                    target_index: target_idx,
                                },
                            ))
                        } else {
                            None
                        }
                    } else if let Some(ref local) = reader.local_chapter_info {
                        if target_idx < local.all_chapters.len() && target_idx != local.chapter_index {
                            Some((
                                prefs,
                                JumpTarget::Local {
                                    chapter: local.all_chapters[target_idx].clone(),
                                    all_chapters: local.all_chapters.clone(),
                                    chapter_index: target_idx,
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
                        JumpTarget::Remote {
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
                        JumpTarget::Local {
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

                let mut only_external_remaining = false;
                let captured = if let AppView::Manga { reader, .. } = &self.view {
                    let prefs = capture_reader_prefs(reader);
                    if let Some(ref info) = reader.chapter_info {
                        if let Some(next_idx) =
                            find_next_readable_chapter_index(&info.all_chapters, info.chapter_index)
                        {
                            Some((
                                prefs,
                                NextTarget::Remote {
                                    manga_id: info.manga_id.clone(),
                                    manga_title: info.manga_title.clone(),
                                    all_chapters: info.all_chapters.clone(),
                                    target_index: next_idx,
                                },
                            ))
                        } else {
                            if info.chapter_index + 1 < info.all_chapters.len() {
                                only_external_remaining = true;
                            }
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
                    if only_external_remaining {
                        self.shell_state.error_banner = Some(
                            "No more readable chapters ahead — remaining chapters are hosted externally."
                                .to_string(),
                        );
                    }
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

                let mut only_external_remaining = false;
                let captured = if let AppView::Manga { reader, .. } = &self.view {
                    let prefs = capture_reader_prefs(reader);
                    if let Some(ref info) = reader.chapter_info {
                        if let Some(prev_idx) =
                            find_prev_readable_chapter_index(&info.all_chapters, info.chapter_index)
                        {
                            Some((
                                prefs,
                                PrevTarget::Remote {
                                    manga_id: info.manga_id.clone(),
                                    manga_title: info.manga_title.clone(),
                                    all_chapters: info.all_chapters.clone(),
                                    target_index: prev_idx,
                                },
                            ))
                        } else {
                            if info.chapter_index > 0 {
                                only_external_remaining = true;
                            }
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
                    if only_external_remaining {
                        self.shell_state.error_banner = Some(
                            "No earlier readable chapters — previous chapters are hosted externally."
                                .to_string(),
                        );
                    }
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
                let scroll_task = self.sync_long_strip_scroll();
                self.persist_active_manga_progress();
                Task::batch([self.ensure_pages_loaded(), scroll_task])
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
                let scroll_task = self.sync_long_strip_scroll();
                self.persist_active_manga_progress();
                Task::batch([self.ensure_pages_loaded(), scroll_task])
            }
            MangaMessage::RetryPage(page_index) => {
                if let AppView::Manga { reader, .. } = &mut self.view {
                    let auto_crop = reader.auto_crop_margins;
                    let _ = reader.update(MangaMessage::RetryPage(page_index));
                    release_inflight_page(&mut self.in_flight_pages, (page_index, auto_crop));
                    self.ensure_pages_loaded()
                } else {
                    Task::none()
                }
            }
            MangaMessage::ToggleOsd
            | MangaMessage::TogglePopover(_)
            | MangaMessage::ClosePopover
            | MangaMessage::PageFailed { .. } => {
                if let AppView::Manga { reader, .. } = &mut self.view {
                    let _ = reader.update(manga_msg);
                }
                Task::none()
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
                    self.in_flight_pages.clear();
                    self.next_chapter_staging = None;
                    self.next_chapter_prefetch_inflight = None;
                }

                self.persist_active_manga_progress();
                let load_task = self.ensure_pages_loaded();
                let scroll_task = self.sync_long_strip_scroll();
                Task::batch([load_task, scroll_task])
            }
        }
    }

    fn sync_long_strip_scroll(&mut self) -> Task<AppMessage> {
        let mut tasks = Vec::new();
        if let AppView::Manga { reader, .. } = &mut self.view {
            if let Some(rel_y) = reader.take_pending_scroll_restore() {
                tasks.push(iced::widget::scrollable::snap_to(
                    ui::manga::long_strip_scrollable_id(),
                    iced::widget::scrollable::RelativeOffset { x: 0.0, y: rel_y },
                ));
            }
            if let Some(delta_y) = reader.take_pending_scroll_delta_y() {
                tasks.push(iced::widget::scrollable::scroll_by(
                    ui::manga::long_strip_scrollable_id(),
                    iced::widget::scrollable::AbsoluteOffset { x: 0.0, y: delta_y },
                ));
            }
        }
        Task::batch(tasks)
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
            let auto_crop = reader.auto_crop_margins;

            let needed = reader.pages_to_display();
            for idx in needed {
                let has_matching = reader
                    .page_data_for(idx)
                    .is_some_and(|p| p.auto_cropped == auto_crop);
                if !has_matching {
                    if let Some(cached) = pipeline.get_cached_page_with_crop(idx, auto_crop) {
                        let _ = reader.update(MangaMessage::PageLoaded(cached));
                    } else if claim_inflight_page(&mut self.in_flight_pages, (idx, auto_crop)) {
                        all_visible_loaded = false;
                        let pipe = pipeline.clone();
                        tasks.push(Task::perform(
                            async move { pipe.load_page_with_crop(idx, auto_crop).await },
                            move |res| match res {
                                Ok(data) => AppMessage::PageDataLoaded {
                                    generation: gen,
                                    page: data,
                                },
                                Err(e) => AppMessage::PageLoadFailed {
                                    generation: gen,
                                    page_index: idx,
                                    auto_crop,
                                    error: Some(format!(
                                        "Failed to load page {}: {}",
                                        idx + 1,
                                        e
                                    )),
                                },
                            },
                        ));
                    } else {
                        all_visible_loaded = false;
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
        const MAX_CONCURRENT_PREFETCH: usize = 2;
        let gen = self.load_generation;
        let mut tasks = Vec::new();

        if let AppView::Manga {
            reader,
            pipeline,
            ..
        } = &mut self.view
        {
            let auto_crop = reader.auto_crop_margins;
            let visible: std::collections::HashSet<usize> =
                reader.pages_to_display().into_iter().collect();
            let mut in_flight_bg = self
                .in_flight_pages
                .iter()
                .filter(|&&(idx, crop)| crop == auto_crop && !visible.contains(&idx))
                .count();
            let prefetch_indices = reader.prefetch_page_indices();

            for idx in prefetch_indices {
                if reader.failed_pages.contains_key(&idx) {
                    continue;
                }
                let has_matching = reader
                    .page_data_for(idx)
                    .is_some_and(|p| p.auto_cropped == auto_crop);
                if has_matching {
                    continue;
                }
                if let Some(cached) = pipeline.get_cached_page_with_crop(idx, auto_crop) {
                    let _ = reader.update(MangaMessage::PageLoaded(cached));
                } else {
                    if in_flight_bg >= MAX_CONCURRENT_PREFETCH {
                        break;
                    }
                    if claim_inflight_page(&mut self.in_flight_pages, (idx, auto_crop)) {
                        in_flight_bg += 1;
                        let pipe = pipeline.clone();
                        tasks.push(Task::perform(
                            async move { pipe.load_page_with_crop(idx, auto_crop).await },
                            move |res| match res {
                                Ok(data) => AppMessage::PageDataLoaded {
                                    generation: gen,
                                    page: data,
                                },
                                Err(_) => AppMessage::PageLoadFailed {
                                    generation: gen,
                                    page_index: idx,
                                    auto_crop,
                                    error: None,
                                },
                            },
                        ));
                    }
                }
            }
        }

        tasks.push(self.maybe_stage_next_chapter());
        Task::batch(tasks)
    }

    /// When within the last 2-3 pages of the current chapter, silently pre-fetch and pre-decode
    /// the first 2-3 pages of the next readable chapter into the bounded staging cache.
    fn maybe_stage_next_chapter(&mut self) -> Task<AppMessage> {
        let gen = self.load_generation;
        let (is_near_end, auto_crop, remote_next, local_next) =
            if let AppView::Manga { reader, .. } = &self.view {
                let remote_next = reader.chapter_info.as_ref().and_then(|info| {
                    find_next_readable_chapter_index(&info.all_chapters, info.chapter_index)
                        .map(|idx| {
                            let ch = &info.all_chapters[idx];
                            let sid = if !ch.source_id.trim().is_empty() {
                                ch.source_id.clone()
                            } else {
                                self.active_remote_source_id.clone()
                            };
                            (ch.id.clone(), sid)
                        })
                });
                let local_next = reader.local_chapter_info.as_ref().and_then(|local| {
                    local
                        .all_chapters
                        .get(local.chapter_index + 1)
                        .and_then(|ch| {
                            if matches!(
                                BookFormat::from_path(&ch.file_path),
                                Some(BookFormat::Cbz | BookFormat::Cbr | BookFormat::Pdf)
                            ) {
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

        if let Some((next_chapter_id, next_source_id)) = remote_next {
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

            let Ok(next_source) = self.resolve_source(&next_source_id) else {
                return Task::none();
            };

            self.next_chapter_prefetch_inflight = Some((next_chapter_id.clone(), gen));
            let ch_id_task = next_chapter_id.clone();

            return Task::perform(
                async move {
                    let container =
                        formats::RemoteChapterContainer::open_from_source(next_source, &ch_id_task)
                            .await?;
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
                    Err(_) => AppMessage::NextChapterPrefetchFailed { generation: gen },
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
                    Err(_) => AppMessage::NextChapterPrefetchFailed { generation: gen },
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
            EpubMessage::BackToLibrary => self.exit_reader_to_previous_view(),
            EpubMessage::ToggleFullscreen => self.update(AppMessage::ToggleFullscreen),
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

                    if prev_spine != new_spine {
                        if b_id > 0 {
                            let _ = self.db.update_progress(b_id, new_spine, total);
                        }
                        if let Some(ch_id) = ch_id {
                            let _ = self.db.update_chapter_progress(ch_id, new_spine, total);
                        }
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
        self.in_flight_pages.clear();
        self.last_persisted_manga_progress = None;
        self.next_chapter_staging = None;
        self.next_chapter_prefetch_inflight = None;
        self.active_remote_cover_url.clear();
        match &mut self.view {
            AppView::Manga { pipeline, reader, .. } => {
                pipeline.clear_cache();
                reader.clear_cached_handles();
            }
            AppView::Epub { reader, .. } => {
                reader.clear_cached_handles();
            }
            _ => {}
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

/// Claim an in-flight page load key `(page_index, auto_crop)`.
/// Returns `true` if newly claimed, or `false` if already in flight.
fn claim_inflight_page(
    in_flight: &mut std::collections::HashSet<(usize, bool)>,
    key: (usize, bool),
) -> bool {
    in_flight.insert(key)
}

/// Release an in-flight page load key upon completion or error so retries are permitted.
fn release_inflight_page(
    in_flight: &mut std::collections::HashSet<(usize, bool)>,
    key: (usize, bool),
) {
    in_flight.remove(&key);
}

fn is_external_chapter(ch: &types::ChapterItem) -> bool {
    ch.external_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty())
}

/// Find the nearest readable (non-external) chapter index after `current_index`.
fn find_next_readable_chapter_index(
    chapters: &[types::ChapterItem],
    current_index: usize,
) -> Option<usize> {
    if current_index + 1 >= chapters.len() {
        return None;
    }
    ((current_index + 1)..chapters.len()).find(|&idx| !is_external_chapter(&chapters[idx]))
}

/// Find the nearest readable (non-external) chapter index before `current_index`.
fn find_prev_readable_chapter_index(
    chapters: &[types::ChapterItem],
    current_index: usize,
) -> Option<usize> {
    if current_index == 0 || chapters.is_empty() {
        return None;
    }
    let upper = current_index.min(chapters.len());
    (0..upper).rev().find(|&idx| !is_external_chapter(&chapters[idx]))
}

/// Strictly validate an external URL before passing it to the OS launcher.
/// Allows ONLY `http` and `https` schemes with a host, and rejects control characters/newlines.
fn validate_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".to_string());
    }
    if trimmed.chars().any(char::is_control) {
        return Err("URL contains forbidden control characters".to_string());
    }
    let parsed = url::Url::parse(trimmed).map_err(|e| format!("Invalid URL: {}", e))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            return Err(format!(
                "Unsupported URL scheme '{}': only http and https are allowed",
                other
            ));
        }
    }
    if !parsed.has_host() {
        return Err("URL is missing a host".to_string());
    }
    Ok(parsed.as_str().to_string())
}

/// Launch a strictly validated HTTP/HTTPS URL using a shell-free OS API (`open::that_detached`).
/// Never invokes `cmd.exe`, PowerShell, or `sh -c`.
fn open_url_in_browser(raw_url: &str) -> Result<(), String> {
    let validated = validate_external_url(raw_url)?;
    open::that_detached(&validated).map_err(|e| format!("Failed to open browser: {}", e))
}

/// Locks `active_window_id` to the first/primary window ID so fullscreen/window operations
/// never drift or spawn duplicate windows. Returns `true` if `id` is the primary window.
fn register_primary_window_id(slot: &mut Option<window::Id>, id: window::Id) -> bool {
    match slot {
        None => {
            *slot = Some(id);
            true
        }
        Some(existing) => *existing == id,
    }
}

/// RAII single-instance guard preventing double-launching `solstice.exe` from opening 2 windows.
struct SingleInstanceGuard {
    #[cfg(target_os = "windows")]
    handle: *mut core::ffi::c_void,
}

#[cfg(target_os = "windows")]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                win_single_instance::CloseHandle(self.handle);
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod win_single_instance {
    use core::ffi::c_void;
    pub const ERROR_ALREADY_EXISTS: u32 = 183;
    pub const SW_RESTORE: i32 = 9;

    #[link(name = "kernel32")]
    extern "system" {
        pub fn CreateMutexW(
            lp_mutex_attributes: *mut c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> *mut c_void;
        pub fn GetLastError() -> u32;
        pub fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        pub fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> *mut c_void;
        pub fn ShowWindow(h_wnd: *mut c_void, n_cmd_show: i32) -> i32;
        pub fn SetForegroundWindow(h_wnd: *mut c_void) -> i32;
    }

    pub fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

fn acquire_single_instance_guard() -> Option<SingleInstanceGuard> {
    #[cfg(target_os = "windows")]
    {
        let mutex_name = win_single_instance::to_wide("Local\\SolsticeDesktopReaderSingleInstance");
        unsafe {
            let handle = win_single_instance::CreateMutexW(
                std::ptr::null_mut(),
                0,
                mutex_name.as_ptr(),
            );
            if handle.is_null() {
                // If mutex creation unexpectedly fails, allow launch rather than blocking the user.
                return Some(SingleInstanceGuard {
                    handle: std::ptr::null_mut(),
                });
            }
            if win_single_instance::GetLastError() == win_single_instance::ERROR_ALREADY_EXISTS {
                win_single_instance::CloseHandle(handle);
                let title = win_single_instance::to_wide("✦ SOLSTICE ✦");
                let hwnd = win_single_instance::FindWindowW(std::ptr::null(), title.as_ptr());
                if !hwnd.is_null() {
                    win_single_instance::ShowWindow(hwnd, win_single_instance::SW_RESTORE);
                    win_single_instance::SetForegroundWindow(hwnd);
                }
                return None;
            }
            Some(SingleInstanceGuard { handle })
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        Some(SingleInstanceGuard {})
    }
}

fn task_matches_chapter_file(task: &types::DownloadTask, file_path: &std::path::Path) -> bool {
    let expected_file = downloader::cbz_filename_for_chapter(&task.chapter_number, &task.chapter_id);
    let Some(actual_file) = file_path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !actual_file.eq_ignore_ascii_case(&expected_file) {
        return false;
    }
    let Some(parent_name) = file_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
    else {
        return true;
    };
    let expected_dir = downloader::sanitize_filename(&task.manga_title);
    parent_name.eq_ignore_ascii_case(&expected_dir)
        || db::normalize_series_title(parent_name)
            .eq_ignore_ascii_case(&db::normalize_series_title(&task.manga_title))
}

fn is_mutating_library_message(msg: &LibraryMessage) -> bool {
    matches!(
        msg,
        LibraryMessage::ToggleSeriesFavorite(_)
            | LibraryMessage::ConfirmDelete
            | LibraryMessage::RefreshLibrary
            | LibraryMessage::DirectoryScanned(_)
            | LibraryMessage::FolderSelected(_)
            | LibraryMessage::FileSelected(_)
            | LibraryMessage::CardAction(_)
            | LibraryMessage::ContextMenuAction(_)
    )
}

fn should_forward_key_event(key: &Key, status: event::Status) -> bool {
    status == event::Status::Ignored || matches!(key.as_ref(), Key::Named(Named::Escape))
}

fn filter_app_events(
    event: Event,
    status: event::Status,
    _id: window::Id,
) -> Option<AppMessage> {
    match &event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => {
            if should_forward_key_event(key, status) {
                Some(AppMessage::Event(event))
            } else {
                None
            }
        }
        Event::Window(
            window::Event::Resized(_) | window::Event::CloseRequested | window::Event::Closed,
        ) => Some(AppMessage::Event(event)),
        _ => None,
    }
}

fn filter_library_events(
    event: Event,
    status: event::Status,
    _id: window::Id,
) -> Option<AppMessage> {
    match &event {
        Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) => {
            if should_forward_key_event(key, status) {
                Some(AppMessage::Event(event))
            } else {
                None
            }
        }
        Event::Window(
            window::Event::Resized(_) | window::Event::CloseRequested | window::Event::Closed,
        )
        | Event::Mouse(iced::mouse::Event::CursorMoved { .. }) => Some(AppMessage::Event(event)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_single_window_guard_tracks_primary_only() {
        let mut slot: Option<window::Id> = None;
        let primary = window::Id::unique();
        let duplicate = window::Id::unique();

        assert!(register_primary_window_id(&mut slot, primary));
        assert_eq!(slot, Some(primary));
        // Repeated registration of the primary window stays valid
        assert!(register_primary_window_id(&mut slot, primary));
        // A second distinct window ID is rejected and does not overwrite the primary ID
        assert!(!register_primary_window_id(&mut slot, duplicate));
        assert_eq!(slot, Some(primary));
    }

    fn make_chapter(id: &str, ext: Option<&str>) -> types::ChapterItem {
        types::ChapterItem {
            id: id.to_string(),
            source_id: PRIMARY_SOURCE_ID.to_string(),
            manga_id: "m1".to_string(),
            chapter_number: id.to_string(),
            title: format!("Ch {id}"),
            language: "en".to_string(),
            publish_date: "2026-01-01".to_string(),
            downloaded: false,
            read: false,
            external_url: ext.map(|s| s.to_string()),
        }
    }

    #[test]
    fn test_validate_external_url_security() {
        assert!(validate_external_url("https://mangaplus.shueisha.co.jp/viewer/123").is_ok());
        assert!(validate_external_url("http://example.com/ch1?a=1&b=2").is_ok());

        // Reject dangerous schemes, empty strings, and control chars/newlines
        assert!(validate_external_url("").is_err());
        assert!(validate_external_url("   ").is_err());
        assert!(validate_external_url("file:///C:/Windows/System32/calc.exe").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("https://example.com/ok\ncalc.exe").is_err());
        assert!(validate_external_url("https://example.com/ok\r\n& calc").is_err());
        assert!(validate_external_url("https://example.com/\0null").is_err());
    }

    #[test]
    fn test_inflight_page_deduplication_and_release() {
        let mut in_flight = std::collections::HashSet::new();
        assert!(claim_inflight_page(&mut in_flight, (0, false)));
        // Duplicate request for same (page, auto_crop) is skipped
        assert!(!claim_inflight_page(&mut in_flight, (0, false)));
        // Different crop mode is distinct
        assert!(claim_inflight_page(&mut in_flight, (0, true)));

        // Releasing allows retry/reload
        release_inflight_page(&mut in_flight, (0, false));
        assert!(claim_inflight_page(&mut in_flight, (0, false)));
    }

    #[test]
    fn test_skip_consecutive_external_chapters_both_directions() {
        let chapters = vec![
            make_chapter("1", None),
            make_chapter("2", Some("https://tapas.io/2")),
            make_chapter("3", Some("https://tapas.io/3")),
            make_chapter("4", None),
            make_chapter("5", Some("https://tapas.io/5")),
        ];

        assert_eq!(find_next_readable_chapter_index(&chapters, 0), Some(3));
        assert_eq!(find_next_readable_chapter_index(&chapters, 3), None);
        assert_eq!(find_prev_readable_chapter_index(&chapters, 3), Some(0));
        assert_eq!(find_prev_readable_chapter_index(&chapters, 0), None);
    }

    #[test]
    fn test_subscription_event_filters() {
        let win_id = window::Id::unique();
        let cursor_ev = Event::Mouse(iced::mouse::Event::CursorMoved {
            position: iced::Point::new(10.0, 20.0),
        });
        let resize_ev = Event::Window(window::Event::Resized(iced::Size::new(1280.0, 720.0)));
        let esc_ev = Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(Named::Escape),
            modified_key: keyboard::Key::Named(Named::Escape),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Escape),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
        });
        let arrow_ev = Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(Named::ArrowRight),
            modified_key: keyboard::Key::Named(Named::ArrowRight),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::ArrowRight),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
        });

        assert!(filter_app_events(cursor_ev.clone(), event::Status::Ignored, win_id).is_none());
        assert!(filter_app_events(resize_ev.clone(), event::Status::Ignored, win_id).is_some());
        assert!(filter_app_events(esc_ev.clone(), event::Status::Ignored, win_id).is_some());
        assert!(filter_app_events(esc_ev.clone(), event::Status::Captured, win_id).is_some());
        assert!(filter_app_events(arrow_ev.clone(), event::Status::Ignored, win_id).is_some());
        assert!(filter_app_events(arrow_ev.clone(), event::Status::Captured, win_id).is_none());

        assert!(filter_library_events(cursor_ev, event::Status::Ignored, win_id).is_some());
        assert!(filter_library_events(resize_ev, event::Status::Ignored, win_id).is_some());
        assert!(filter_library_events(esc_ev.clone(), event::Status::Captured, win_id).is_some());
        assert!(filter_library_events(arrow_ev.clone(), event::Status::Ignored, win_id).is_some());
        assert!(filter_library_events(arrow_ev, event::Status::Captured, win_id).is_none());
    }

    #[test]
    fn test_task_matches_chapter_file_is_scoped_to_single_chapter() {
        let make_task = |chapter_id: &str, chapter_number: &str| types::DownloadTask {
            id: chapter_id.to_string(),
            source_id: PRIMARY_SOURCE_ID.to_string(),
            manga_id: "m1".to_string(),
            manga_title: "Frieren".to_string(),
            chapter_id: chapter_id.to_string(),
            chapter_number: chapter_number.to_string(),
            total_pages: 20,
            downloaded_pages: 5,
            status: types::DownloadStatus::Downloading {
                current_page: 5,
                total_pages: 20,
            },
        };

        let ch1 = make_task("11111111-aaaa", "1");
        let ch2 = make_task("22222222-bbbb", "2");
        let ch1_path = PathBuf::from("/downloads/Frieren")
            .join(downloader::cbz_filename_for_chapter("1", "11111111-aaaa"));

        assert!(task_matches_chapter_file(&ch1, &ch1_path));
        assert!(
            !task_matches_chapter_file(&ch2, &ch1_path),
            "Deleting chapter 1 must not cancel sibling chapter 2 in the same series folder"
        );
    }

    #[test]
    fn test_is_mutating_library_message_skips_search_and_paging() {
        assert!(!is_mutating_library_message(&LibraryMessage::SearchChanged(
            "berserk".to_string()
        )));
        assert!(!is_mutating_library_message(&LibraryMessage::NextPage));
        assert!(!is_mutating_library_message(&LibraryMessage::PrevPage));
        assert!(is_mutating_library_message(&LibraryMessage::ToggleSeriesFavorite(1)));
        assert!(is_mutating_library_message(&LibraryMessage::ConfirmDelete));
        assert!(is_mutating_library_message(&LibraryMessage::RefreshLibrary));
    }

    fn make_db_chapter(id: i64, file_name: &str) -> db::DbChapter {
        db::DbChapter {
            id: Some(id),
            series_id: 42,
            title: file_name.to_string(),
            chapter_number: 1.0,
            file_path: PathBuf::from(file_name),
            page_count: 10,
            current_page: 2,
            is_read: false,
        }
    }

    #[test]
    fn test_nav_browse_local_series_detail_back_returns_to_browse() {
        let mut nav = NavigationHistory::default();
        nav.enter_detail(RootOrigin::Browse);
        assert_eq!(nav.exit_detail(RootOrigin::Library), RootOrigin::Browse);
        assert_eq!(RootOrigin::Browse.nav_tab(), NavTab::Browse);
        assert_eq!(RootOrigin::Browse.back_button_label(), "Back to Discover");
    }

    #[test]
    fn test_nav_browse_local_series_reader_exit_then_back_returns_to_browse() {
        let mut nav = NavigationHistory::default();
        nav.enter_detail(RootOrigin::Browse);
        nav.enter_reader_from_local_detail(77);

        let ret = nav.exit_reader(false);
        assert!(matches!(
            ret,
            ReturnTarget::LocalSeriesDetail {
                series_id: 77,
                return_to: RootOrigin::Browse
            }
        ));
        assert_eq!(nav.exit_detail(RootOrigin::Library), RootOrigin::Browse);
    }

    #[test]
    fn test_nav_browse_online_series_detail_back_returns_to_browse() {
        let mut nav = NavigationHistory::default();
        nav.enter_detail(RootOrigin::Browse);
        let detail = MangaDetail {
            item: MangaItem {
                id: "m1".to_string(),
                source: PRIMARY_SOURCE_ID.to_string(),
                title: "Test".to_string(),
                cover_url: String::new(),
                description: String::new(),
                status: "Ongoing".to_string(),
                tags: Vec::new(),
                author: None,
                latest_chapter: None,
                updated_at: None,
                in_library: false,
            },
            chapters: vec![make_chapter("1", None)],
        };
        nav.enter_reader_from_online_detail(detail, None, PRIMARY_SOURCE_ID.to_string());

        let ret = nav.exit_reader(true);
        assert!(matches!(
            ret,
            ReturnTarget::OnlineSeriesDetail {
                return_to: RootOrigin::Browse,
                ..
            }
        ));
        assert_eq!(nav.exit_detail(RootOrigin::Library), RootOrigin::Browse);
    }

    #[test]
    fn test_nav_library_local_series_detail_back_returns_to_library() {
        let mut nav = NavigationHistory::default();
        nav.enter_detail(RootOrigin::Library);
        nav.enter_reader_from_local_detail(12);

        let ret = nav.exit_reader(false);
        assert!(matches!(
            ret,
            ReturnTarget::LocalSeriesDetail {
                series_id: 12,
                return_to: RootOrigin::Library
            }
        ));
        assert_eq!(nav.exit_detail(RootOrigin::Browse), RootOrigin::Library);
        assert_eq!(RootOrigin::Library.nav_tab(), NavTab::Library);
        assert_eq!(RootOrigin::Library.back_button_label(), "Back to Library");
    }

    #[test]
    fn test_nav_standalone_local_book_from_browse_reader_exit_returns_to_browse() {
        let single_epub = vec![make_db_chapter(1, "Novel Vol 1.epub")];
        let single_cbz = vec![make_db_chapter(2, "Ch. 1.cbz")];
        let multi_epub = vec![
            make_db_chapter(3, "Vol 1.epub"),
            make_db_chapter(4, "Vol 2.epub"),
        ];
        assert!(is_standalone_local_book(&single_epub));
        assert!(!is_standalone_local_book(&single_cbz));
        assert!(!is_standalone_local_book(&multi_epub));

        let mut nav = NavigationHistory::default();
        nav.enter_reader_direct(RootOrigin::Browse);
        let ret = nav.exit_reader(false);
        assert!(matches!(ret, ReturnTarget::Root(RootOrigin::Browse)));
    }

    #[test]
    fn test_source_registry_reload_after_catalog_install_and_delete() {
        let catalog = sources::catalog::bundled_catalog();
        let entry = catalog
            .sources
            .iter()
            .find(|e| e.kind == types::SourceKind::HtmlTemplate)
            .expect("bundled catalog should include an HTML template entry");

        let db = Database::open_in_memory().expect("in-memory db");
        let existing = db.list_custom_sources().unwrap_or_default();
        let cfg = sources::catalog::entry_to_custom_config(entry, &existing)
            .expect("valid catalog config");
        let installed_id = cfg.id.clone();

        db.upsert_custom_source(&cfg).expect("persist installed source");

        let mut registry = SourceRegistry::new();
        let saved = db.list_custom_sources().expect("list custom sources");
        let warnings = registry.reload_custom_sources(&saved);
        assert!(warnings.is_empty(), "warnings={warnings:?}");
        assert!(registry.get(&installed_id).is_some());
        assert_eq!(registry.default_source_id(), PRIMARY_SOURCE_ID);

        db.delete_custom_source(&installed_id).expect("delete source");
        let after_delete = db.list_custom_sources().expect("list after delete");
        registry.reload_custom_sources(&after_delete);
        assert!(registry.get(&installed_id).is_none());
        assert_eq!(registry.list_sources(), vec![PRIMARY_SOURCE_ID.to_string()]);
    }
}
