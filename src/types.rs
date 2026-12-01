use std::path::PathBuf;
use std::sync::Arc;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BookFormat {
    Cbz,
    Cbr,
    Epub,
    Pdf,
}

impl BookFormat {
    pub fn from_path(path: &std::path::Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_lowercase().as_str() {
            "cbz" | "zip" => Some(BookFormat::Cbz),
            "cbr" | "rar" => Some(BookFormat::Cbr),
            "epub" => Some(BookFormat::Epub),
            "pdf" => Some(BookFormat::Pdf),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            BookFormat::Cbz => "CBZ",
            BookFormat::Cbr => "CBR",
            BookFormat::Epub => "EPUB",
            BookFormat::Pdf => "PDF",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookMetadata {
    pub id: Option<i64>,
    pub path: PathBuf,
    pub title: String,
    pub format: BookFormat,
    pub total_pages: usize,
    pub last_page: usize,
    pub progress_percent: f32,
    pub cover_path: Option<PathBuf>,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub is_favorite: bool,
    #[serde(default)]
    pub unread_count: usize,
}

impl BookMetadata {
    pub fn new(path: PathBuf, format: BookFormat) -> Self {
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled")
            .to_string();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);

        Self {
            id: None,
            path,
            title,
            format,
            total_pages: 0,
            last_page: 0,
            progress_percent: 0.0,
            cover_path: None,
            created_at: now,
            updated_at: now,
            is_favorite: false,
            unread_count: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PageTile {
    pub width: u32,
    pub height: u32,
    pub raw_bytes: Arc<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct PageData {
    pub page_index: usize,
    pub width: u32,
    pub height: u32,
    pub is_spread: bool,
    pub raw_bytes: Arc<Vec<u8>>,
    pub auto_cropped: bool,
    pub tiles: Vec<PageTile>,
}

impl PageData {
    pub fn new(page_index: usize, width: u32, height: u32, raw_bytes: Vec<u8>) -> Self {
        let is_spread = width > height;
        Self {
            page_index,
            width,
            height,
            is_spread,
            raw_bytes: Arc::new(raw_bytes),
            auto_cropped: false,
            tiles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PageLayout {
    #[default]
    Single,
    Double,
    AutoSpread,
    LongStrip,
}

impl PageLayout {
    pub fn as_setting_str(&self) -> &'static str {
        match self {
            PageLayout::Single => "single",
            PageLayout::Double => "double",
            PageLayout::AutoSpread => "auto_spread",
            PageLayout::LongStrip => "long_strip",
        }
    }

    pub fn from_setting_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "double" => PageLayout::Double,
            "auto_spread" | "autospread" => PageLayout::AutoSpread,
            "long_strip" | "longstrip" | "webtoon" => PageLayout::LongStrip,
            _ => PageLayout::Single,
        }
    }
}

impl From<SpreadMode> for PageLayout {
    fn from(mode: SpreadMode) -> Self {
        match mode {
            SpreadMode::Single => PageLayout::Single,
            SpreadMode::Double => PageLayout::Double,
            SpreadMode::AutoSpread => PageLayout::AutoSpread,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpreadMode {
    Single,
    Double,
    AutoSpread, // Automatically show double page if current or next is not wide spread
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadingDirection {
    RightToLeft, // Manga (default)
    LeftToRight, // Western comics
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FitMode {
    #[default]
    FitPage,
    FitWidth,
    FitHeight,
    OriginalSize,
}

impl FitMode {
    pub fn as_setting_str(&self) -> &'static str {
        match self {
            FitMode::FitPage => "fit_page",
            FitMode::FitWidth => "fit_width",
            FitMode::FitHeight => "fit_height",
            FitMode::OriginalSize => "original_size",
        }
    }

    pub fn from_setting_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "fit_width" | "fitwidth" => FitMode::FitWidth,
            "fit_height" | "fitheight" => FitMode::FitHeight,
            "original_size" | "original" | "100%" => FitMode::OriginalSize,
            _ => FitMode::FitPage,
        }
    }
}

impl From<ZoomMode> for FitMode {
    fn from(mode: ZoomMode) -> Self {
        match mode {
            ZoomMode::FitPage => FitMode::FitPage,
            ZoomMode::FitWidth => FitMode::FitWidth,
            ZoomMode::FitHeight => FitMode::FitHeight,
            ZoomMode::Original => FitMode::OriginalSize,
        }
    }
}

impl From<FitMode> for ZoomMode {
    fn from(mode: FitMode) -> Self {
        match mode {
            FitMode::FitPage => ZoomMode::FitPage,
            FitMode::FitWidth => ZoomMode::FitWidth,
            FitMode::FitHeight => ZoomMode::FitHeight,
            FitMode::OriginalSize => ZoomMode::Original,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomMode {
    FitWidth,
    FitHeight,
    FitPage,
    Original,
}

#[derive(Debug, Clone)]
pub struct TocItem {
    pub title: String,
    pub target_index: usize,
    pub level: usize,
}

#[derive(Debug, Clone)]
pub enum EpubContentBlock {
    Paragraph(String),
    Heading { level: u8, text: String },
    Image { key: String, alt: String, bytes: Arc<Vec<u8>> },
}

#[derive(Debug, Clone)]
pub struct EpubSpineItem {
    pub index: usize,
    pub title: String,
    pub content_html: String,
    pub text_plain: String,
    pub blocks: Vec<EpubContentBlock>,
}

// ============================================================================
// NAVIGATION TABS & ONLINE SOURCE TYPES
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavTab {
    #[default]
    Home,
    Library,
    Favorites,
    Downloads,
    Browse,
    Search,
    History,
    Settings,
}

pub fn default_source_id() -> String {
    "mangadex".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaItem {
    pub id: String,
    pub source: String,
    pub title: String,
    pub cover_url: String,
    pub description: String,
    pub status: String,
    pub tags: Vec<String>,
    #[serde(default)]
    pub author: Option<String>,
    pub latest_chapter: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    pub in_library: bool,
}

pub type RemoteManga = MangaItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceKind {
    MangaDex,
    Suwayomi,
    Opds,
    JsonManifest,
}

impl SourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceKind::MangaDex => "mangadex",
            SourceKind::Suwayomi => "suwayomi",
            SourceKind::Opds => "opds",
            SourceKind::JsonManifest => "json_manifest",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "suwayomi" => SourceKind::Suwayomi,
            "opds" => SourceKind::Opds,
            "json_manifest" | "json" => SourceKind::JsonManifest,
            _ => SourceKind::MangaDex,
        }
    }

    pub fn display_label(&self) -> &'static str {
        match self {
            SourceKind::MangaDex => "MangaDex",
            SourceKind::Suwayomi => "Suwayomi",
            SourceKind::Opds => "OPDS",
            SourceKind::JsonManifest => "JSON",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCapabilities {
    pub supports_discovery_shelves: bool,
    pub supports_hot_toggle: bool,
    pub supports_language_filter: bool,
    pub supports_origin_filter: bool,
    pub supports_search: bool,
    pub supports_pagination: bool,
}

impl SourceCapabilities {
    pub const fn full() -> Self {
        Self {
            supports_discovery_shelves: true,
            supports_hot_toggle: true,
            supports_language_filter: true,
            supports_origin_filter: true,
            supports_search: true,
            supports_pagination: true,
        }
    }

    pub const fn basic_catalog() -> Self {
        Self {
            supports_discovery_shelves: false,
            supports_hot_toggle: false,
            supports_language_filter: false,
            supports_origin_filter: false,
            supports_search: true,
            supports_pagination: true,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SourceAuth {
    #[default]
    None,
    Basic {
        username: String,
        password: String,
    },
    Bearer {
        token: String,
    },
    ApiKey {
        header_name: String,
        value: String,
    },
}

impl std::fmt::Debug for SourceAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SourceAuth::None => write!(f, "SourceAuth::None"),
            SourceAuth::Basic { username, .. } => f
                .debug_struct("SourceAuth::Basic")
                .field("username", username)
                .field("password", &"***")
                .finish(),
            SourceAuth::Bearer { .. } => f
                .debug_struct("SourceAuth::Bearer")
                .field("token", &"***")
                .finish(),
            SourceAuth::ApiKey { header_name, .. } => f
                .debug_struct("SourceAuth::ApiKey")
                .field("header_name", header_name)
                .field("value", &"***")
                .finish(),
        }
    }
}

impl SourceAuth {
    pub fn auth_headers(&self) -> Vec<(String, String)> {
        use base64::Engine;
        match self {
            SourceAuth::None => Vec::new(),
            SourceAuth::Basic { username, password } => {
                let encoded =
                    base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
                vec![("Authorization".to_string(), format!("Basic {encoded}"))]
            }
            SourceAuth::Bearer { token } => {
                let trimmed = token.trim();
                if trimmed.is_empty() {
                    Vec::new()
                } else {
                    vec![("Authorization".to_string(), format!("Bearer {trimmed}"))]
                }
            }
            SourceAuth::ApiKey { header_name, value } => {
                let name = header_name.trim();
                let val = value.trim();
                if name.is_empty() || val.is_empty() {
                    Vec::new()
                } else {
                    vec![(name.to_string(), val.to_string())]
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSourceConfig {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    pub base_url: String,
    pub auth: SourceAuth,
    pub manifest_json: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageSource {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

impl PageSource {
    pub fn simple(url: String) -> Self {
        Self {
            url,
            headers: Vec::new(),
        }
    }

    pub fn with_headers(url: String, headers: Vec<(String, String)>) -> Self {
        Self { url, headers }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSummary {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    pub is_primary: bool,
    pub capabilities: SourceCapabilities,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiscoverySectionKind {
    ContinueReading,
    MostFollowsNew,
    MostPopular,
    LatestUpdatesHot,
    LatestUpdatesNew,
    TopRated,
    ManhwaSpotlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CatalogSort {
    #[default]
    Popular,
    Latest,
    TopRated,
    NewFollows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OriginLangFilter {
    #[default]
    All,
    Manga,  // ja
    Manhwa, // ko
    Manhua, // zh
}

impl OriginLangFilter {
    pub fn lang_code(&self) -> Option<&'static str> {
        match self {
            OriginLangFilter::All => None,
            OriginLangFilter::Manga => Some("ja"),
            OriginLangFilter::Manhwa => Some("ko"),
            OriginLangFilter::Manhua => Some("zh"),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            OriginLangFilter::All => "All",
            OriginLangFilter::Manga => "Manga",
            OriginLangFilter::Manhwa => "Manhwa",
            OriginLangFilter::Manhua => "Manhua",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CatalogFilter {
    pub sort: CatalogSort,
    pub origin_lang: OriginLangFilter,
    pub query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum BrowseMode {
    #[default]
    DiscoveryHome,
    CatalogGrid {
        title: String,
        filter: CatalogFilter,
        offset: usize,
        has_more: bool,
        is_loading_more: bool,
    },
}

#[derive(Debug, Clone)]
pub struct ContinueReadingItem {
    pub title: String,
    pub cover_path: Option<PathBuf>,
    pub cover_url: Option<String>,
    pub last_chapter_label: String,
    pub progress_ratio: f32,
    pub updated_at: i64,
    pub local_series_id: Option<i64>,
    pub remote_manga_id: Option<String>,
    pub source_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterItem {
    pub id: String,
    pub manga_id: String,
    #[serde(default = "default_source_id")]
    pub source_id: String,
    pub chapter_number: String,
    pub title: String,
    pub language: String,
    pub publish_date: String,
    pub downloaded: bool,
    pub read: bool,
    #[serde(default)]
    pub external_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MangaDetail {
    pub item: MangaItem,
    pub chapters: Vec<ChapterItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadStatus {
    Pending,
    Downloading { current_page: usize, total_pages: usize },
    Completed,
    Failed(String),
    Paused,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadTask {
    pub id: String,
    #[serde(default = "default_source_id")]
    pub source_id: String,
    pub manga_id: String,
    pub manga_title: String,
    pub chapter_id: String,
    pub chapter_number: String,
    pub total_pages: usize,
    pub downloaded_pages: usize,
    pub status: DownloadStatus,
}
