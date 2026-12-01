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
pub struct EpubSpineItem {
    pub index: usize,
    pub title: String,
    pub content_html: String,
    pub text_plain: String,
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
    pub in_library: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterItem {
    pub id: String,
    pub manga_id: String,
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
    pub manga_id: String,
    pub manga_title: String,
    pub chapter_id: String,
    pub chapter_number: String,
    pub total_pages: usize,
    pub downloaded_pages: usize,
    pub status: DownloadStatus,
}
