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
    /// Reading progress percentage on a `0.0..=100.0` scale.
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

/// Computes normalized reading progress on a `0.0..=100.0` percentage scale
/// from a 0-indexed `last_page` and `total_pages`.
pub fn compute_progress_percent(last_page: usize, total_pages: usize) -> f32 {
    if total_pages == 0 {
        return 0.0;
    }
    let pages_seen = last_page.saturating_add(1).min(total_pages);
    ((pages_seen as f32 / total_pages as f32) * 100.0).clamp(0.0, 100.0)
}

/// Returns `true` when a `0.0..=100.0` `progress_percent` represents completion.
pub fn is_progress_completed(progress_percent: f32) -> bool {
    progress_percent >= 100.0
}

/// Formats a `0.0..=100.0` `progress_percent` as a whole-number percentage label (e.g. `"50%"`).
pub fn format_progress_percent(progress_percent: f32) -> String {
    format!("{}%", progress_percent.clamp(0.0, 100.0).round() as u32)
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
    #[serde(alias = "mangadex")]
    MangaDex,
    #[serde(alias = "suwayomi")]
    Suwayomi,
    #[serde(alias = "opds")]
    Opds,
    #[serde(alias = "json_manifest", alias = "json")]
    JsonManifest,
    #[serde(alias = "html_template", alias = "html")]
    HtmlTemplate,
}

impl SourceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceKind::MangaDex => "mangadex",
            SourceKind::Suwayomi => "suwayomi",
            SourceKind::Opds => "opds",
            SourceKind::JsonManifest => "json_manifest",
            SourceKind::HtmlTemplate => "html_template",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "suwayomi" => SourceKind::Suwayomi,
            "opds" => SourceKind::Opds,
            "json_manifest" | "json" => SourceKind::JsonManifest,
            "html_template" | "html" => SourceKind::HtmlTemplate,
            _ => SourceKind::MangaDex,
        }
    }

    pub fn display_label(&self) -> &'static str {
        match self {
            SourceKind::MangaDex => "MangaDex",
            SourceKind::Suwayomi => "Suwayomi",
            SourceKind::Opds => "OPDS",
            SourceKind::JsonManifest => "JSON",
            SourceKind::HtmlTemplate => "HTML",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HtmlSitePreset {
    #[default]
    #[serde(alias = "madara", alias = "wordpress_madara")]
    WordPressMadara,
    #[serde(alias = "themesia", alias = "mangastream", alias = "wordpress_mangastream")]
    WordPressMangaStream,
    #[serde(alias = "custom", alias = "custom_css")]
    CustomCss,
}

impl HtmlSitePreset {
    pub fn display_label(&self) -> &'static str {
        match self {
            HtmlSitePreset::WordPressMadara => "Madara",
            HtmlSitePreset::WordPressMangaStream => "Themesia",
            HtmlSitePreset::CustomCss => "Custom CSS",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HtmlTemplateConfig {
    #[serde(default)]
    pub preset: HtmlSitePreset,
    #[serde(default)]
    pub catalog_path: Option<String>,
    #[serde(default)]
    pub search_path: Option<String>,
    #[serde(default)]
    pub card_selector: Option<String>,
    #[serde(default)]
    pub title_selector: Option<String>,
    #[serde(default)]
    pub link_selector: Option<String>,
    #[serde(default)]
    pub cover_selector: Option<String>,
    #[serde(default)]
    pub description_selector: Option<String>,
    #[serde(default)]
    pub status_selector: Option<String>,
    #[serde(default)]
    pub author_selector: Option<String>,
    #[serde(default)]
    pub chapter_selector: Option<String>,
    #[serde(default)]
    pub chapter_title_selector: Option<String>,
    #[serde(default)]
    pub page_selector: Option<String>,
    #[serde(default)]
    pub page_attr: Option<String>,
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub use_ajax_chapters: Option<bool>,
}

fn deserialize_optional_string_or_json<'de, D>(
    deserializer: D,
) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    match val {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(s))
            }
        }
        Some(other) => serde_json::to_string(&other)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub kind: SourceKind,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon_url: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_string_or_json")]
    pub manifest_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SourceCatalogIndex {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub sources: Vec<CatalogEntry>,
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

// ============================================================================
// READ / RESUME ACTION RESOLUTION
// ============================================================================

/// Most recently read chapter progress record used to resolve the primary Read/Resume action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastReadRecord {
    pub chapter_id: String,
    pub chapter_number: String,
    pub current_page: usize,
    pub total_pages: usize,
    pub is_completed: bool,
}

/// Minimal chapter projection for deterministic Read/Resume target resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvableChapter {
    pub id: String,
    pub chapter_number: String,
    pub readable: bool,
}

/// Resolved state for the primary Read / Resume CTA button on online and local detail views.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ResumeTarget {
    ReadFirst {
        chapter_index: usize,
        label: String,
    },
    ResumePage {
        chapter_index: usize,
        page: usize,
        label: String,
    },
    ContinueNext {
        chapter_index: usize,
        label: String,
    },
    ReadAgain {
        chapter_index: usize,
        label: String,
    },
    #[default]
    Unavailable,
}

impl ResumeTarget {
    /// Human-readable label shown on the primary CTA button.
    pub fn label(&self) -> &str {
        match self {
            ResumeTarget::ReadFirst { label, .. }
            | ResumeTarget::ResumePage { label, .. }
            | ResumeTarget::ContinueNext { label, .. }
            | ResumeTarget::ReadAgain { label, .. } => label.as_str(),
            ResumeTarget::Unavailable => "No Readable Chapters",
        }
    }

    /// Returns `Some((chapter_index, start_page))` when an actionable chapter is resolved.
    pub fn target(&self) -> Option<(usize, usize)> {
        match *self {
            ResumeTarget::ReadFirst { chapter_index, .. }
            | ResumeTarget::ContinueNext { chapter_index, .. }
            | ResumeTarget::ReadAgain { chapter_index, .. } => Some((chapter_index, 0)),
            ResumeTarget::ResumePage {
                chapter_index,
                page,
                ..
            } => Some((chapter_index, page)),
            ResumeTarget::Unavailable => None,
        }
    }

    /// Returns the targeted chapter index if any.
    pub fn target_chapter_index(&self) -> Option<usize> {
        self.target().map(|(idx, _)| idx)
    }

    /// Returns `true` when continuing mid-chapter or advancing to the next unread chapter.
    pub fn is_resume(&self) -> bool {
        matches!(
            self,
            ResumeTarget::ResumePage { .. } | ResumeTarget::ContinueNext { .. }
        )
    }
}

/// Formats a chapter number string for button labels (stripping redundant `.0` suffixes).
pub fn format_chapter_number_label(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(n) = trimmed.parse::<f64>() {
        if n.is_finite() && n >= 0.0 {
            if n.fract().abs() < 1e-6 {
                return (n.round() as i64).to_string();
            }
            return n.to_string();
        }
    }
    trimmed.to_string()
}

fn parse_chapter_num(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn same_chapter_num(a: &str, b: &str) -> bool {
    match (parse_chapter_num(a), parse_chapter_num(b)) {
        (Some(na), Some(nb)) => (na - nb).abs() < 1e-6,
        _ => {
            let ta = a.trim();
            let tb = b.trim();
            !ta.is_empty() && !tb.is_empty() && ta.eq_ignore_ascii_case(tb)
        }
    }
}

fn read_first_label(ch: &ResolvableChapter) -> String {
    let num = format_chapter_number_label(&ch.chapter_number);
    if num.is_empty() {
        "Read".to_string()
    } else {
        format!("Read Ch. {num}")
    }
}

fn resume_page_label(ch: &ResolvableChapter, page: usize) -> String {
    let num = format_chapter_number_label(&ch.chapter_number);
    if num.is_empty() {
        format!("Resume · p. {}", page + 1)
    } else {
        format!("Resume Ch. {num} · p. {}", page + 1)
    }
}

fn continue_next_label(ch: &ResolvableChapter) -> String {
    let num = format_chapter_number_label(&ch.chapter_number);
    if num.is_empty() {
        "Resume Next".to_string()
    } else {
        format!("Resume Ch. {num}")
    }
}

/// Deterministically resolves the primary Read / Resume target from a chapter list
/// and the most-recently-read history record (if any).
pub fn resolve_resume_target(
    chapters: &[ResolvableChapter],
    last_read: Option<&LastReadRecord>,
) -> ResumeTarget {
    let readable: Vec<(usize, &ResolvableChapter, Option<f64>)> = chapters
        .iter()
        .enumerate()
        .filter(|(_, ch)| ch.readable)
        .map(|(idx, ch)| (idx, ch, parse_chapter_num(&ch.chapter_number)))
        .collect();

    if readable.is_empty() {
        return ResumeTarget::Unavailable;
    }

    let first_readable = readable
        .iter()
        .copied()
        .min_by(|a, b| match (a.2, b.2) {
            (Some(na), Some(nb)) => na
                .partial_cmp(&nb)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.0.cmp(&b.0),
        })
        .expect("readable is non-empty");

    let Some(rec) = last_read else {
        return ResumeTarget::ReadFirst {
            chapter_index: first_readable.0,
            label: read_first_label(first_readable.1),
        };
    };

    let matched = readable
        .iter()
        .copied()
        .find(|(_, ch, _)| !rec.chapter_id.is_empty() && ch.id == rec.chapter_id)
        .or_else(|| {
            readable
                .iter()
                .copied()
                .find(|(_, ch, _)| same_chapter_num(&ch.chapter_number, &rec.chapter_number))
        });

    let finished =
        rec.is_completed || (rec.total_pages > 0 && rec.current_page + 1 >= rec.total_pages);

    let find_next_after_num = |cur_n: f64| -> Option<(usize, &ResolvableChapter, Option<f64>)> {
        readable
            .iter()
            .copied()
            .filter(|(_, _, num)| num.is_some_and(|n| n > cur_n + 1e-6))
            .min_by(|a, b| {
                a.2.unwrap_or(f64::MAX)
                    .partial_cmp(&b.2.unwrap_or(f64::MAX))
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.0.cmp(&b.0))
            })
    };

    match matched {
        Some((matched_idx, matched_ch, matched_num)) => {
            if !finished {
                let page = if rec.total_pages > 0 {
                    rec.current_page.min(rec.total_pages - 1)
                } else {
                    rec.current_page
                };
                return ResumeTarget::ResumePage {
                    chapter_index: matched_idx,
                    page,
                    label: resume_page_label(matched_ch, page),
                };
            }

            let next_readable = if let Some(cur_n) = matched_num {
                find_next_after_num(cur_n)
            } else {
                let cur_raw = matched_ch.chapter_number.trim();
                readable
                    .iter()
                    .copied()
                    .find(|(idx, ch, _)| {
                        *idx > matched_idx
                            && (cur_raw.is_empty()
                                || !ch.chapter_number.trim().eq_ignore_ascii_case(cur_raw))
                    })
            };

            if let Some((next_idx, next_ch, _)) = next_readable {
                ResumeTarget::ContinueNext {
                    chapter_index: next_idx,
                    label: continue_next_label(next_ch),
                }
            } else {
                ResumeTarget::ReadAgain {
                    chapter_index: first_readable.0,
                    label: "Read Again".to_string(),
                }
            }
        }
        None => {
            if finished {
                if let Some(cur_n) = parse_chapter_num(&rec.chapter_number) {
                    if let Some((next_idx, next_ch, _)) = find_next_after_num(cur_n) {
                        return ResumeTarget::ContinueNext {
                            chapter_index: next_idx,
                            label: continue_next_label(next_ch),
                        };
                    }
                }
            }
            ResumeTarget::ReadFirst {
                chapter_index: first_readable.0,
                label: read_first_label(first_readable.1),
            }
        }
    }
}

/// Convenience resolver for online chapter lists (`external_url` chapters are skipped).
pub fn resolve_online_resume_target(
    chapters: &[ChapterItem],
    last_read: Option<&LastReadRecord>,
) -> ResumeTarget {
    let projected: Vec<ResolvableChapter> = chapters
        .iter()
        .map(|ch| ResolvableChapter {
            id: ch.id.clone(),
            chapter_number: ch.chapter_number.clone(),
            readable: ch
                .external_url
                .as_deref()
                .is_none_or(|u| u.trim().is_empty()),
        })
        .collect();
    resolve_resume_target(&projected, last_read)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(id: &str, num: &str, readable: bool) -> ResolvableChapter {
        ResolvableChapter {
            id: id.to_string(),
            chapter_number: num.to_string(),
            readable,
        }
    }

    #[test]
    fn test_resolve_unread_skips_leading_external_chapters() {
        let chapters = vec![
            ch("ext-1", "1", false),
            ch("ch-2", "2", true),
            ch("ch-3", "3", true),
        ];

        let target = resolve_resume_target(&chapters, None);
        assert_eq!(
            target,
            ResumeTarget::ReadFirst {
                chapter_index: 1,
                label: "Read Ch. 2".to_string(),
            }
        );
        assert_eq!(target.target(), Some((1, 0)));
    }

    #[test]
    fn test_resolve_partial_matches_exact_chapter_id_with_duplicate_numbers() {
        let chapters = vec![
            ch("grp-a-1", "1", true),
            ch("grp-b-1", "1", true),
            ch("ch-2", "2", true),
        ];
        let last = LastReadRecord {
            chapter_id: "grp-b-1".to_string(),
            chapter_number: "1".to_string(),
            current_page: 6,
            total_pages: 20,
            is_completed: false,
        };

        let target = resolve_resume_target(&chapters, Some(&last));
        assert_eq!(
            target,
            ResumeTarget::ResumePage {
                chapter_index: 1,
                page: 6,
                label: "Resume Ch. 1 · p. 7".to_string(),
            }
        );
    }

    #[test]
    fn test_resolve_completed_skips_duplicate_scanlations_and_external() {
        let chapters = vec![
            ch("grp-a-1", "1", true),
            ch("grp-b-1", "1", true),
            ch("ext-2", "2", false),
            ch("ch-3", "3", true),
        ];
        let last = LastReadRecord {
            chapter_id: "grp-a-1".to_string(),
            chapter_number: "1".to_string(),
            current_page: 19,
            total_pages: 20,
            is_completed: true,
        };

        let target = resolve_resume_target(&chapters, Some(&last));
        assert_eq!(
            target,
            ResumeTarget::ContinueNext {
                chapter_index: 3,
                label: "Resume Ch. 3".to_string(),
            }
        );
        assert_eq!(target.target(), Some((3, 0)));
    }

    #[test]
    fn test_resolve_completed_final_chapter_returns_read_again() {
        let chapters = vec![
            ch("ext-0", "0", false),
            ch("ch-1", "1", true),
            ch("ch-2", "2", true),
        ];
        let last = LastReadRecord {
            chapter_id: "ch-2".to_string(),
            chapter_number: "2".to_string(),
            current_page: 24,
            total_pages: 25,
            is_completed: true,
        };

        let target = resolve_resume_target(&chapters, Some(&last));
        assert_eq!(
            target,
            ResumeTarget::ReadAgain {
                chapter_index: 1,
                label: "Read Again".to_string(),
            }
        );
    }

    #[test]
    fn test_resolve_rereading_earlier_chapter_resumes_most_recent() {
        let chapters = vec![
            ch("ch-1", "1", true),
            ch("ch-2", "2", true),
            ch("ch-3", "3", true),
        ];
        // User finished Ch. 3 previously, then went back to re-read Ch. 1 and stopped at page 4
        let most_recent = LastReadRecord {
            chapter_id: "ch-1".to_string(),
            chapter_number: "1".to_string(),
            current_page: 4,
            total_pages: 22,
            is_completed: false,
        };

        let target = resolve_resume_target(&chapters, Some(&most_recent));
        assert_eq!(
            target,
            ResumeTarget::ResumePage {
                chapter_index: 0,
                page: 4,
                label: "Resume Ch. 1 · p. 5".to_string(),
            }
        );
    }

    #[test]
    fn test_resolve_all_external_or_empty_returns_unavailable() {
        let empty: Vec<ResolvableChapter> = Vec::new();
        assert_eq!(
            resolve_resume_target(&empty, None),
            ResumeTarget::Unavailable
        );

        let all_ext = vec![ch("ext-1", "1", false), ch("ext-2", "2", false)];
        let target = resolve_resume_target(&all_ext, None);
        assert_eq!(target, ResumeTarget::Unavailable);
        assert_eq!(target.label(), "No Readable Chapters");
        assert_eq!(target.target(), None);
    }
}
