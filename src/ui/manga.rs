use iced::alignment;
use iced::border;
use iced::widget::{
    button, column, container, image, mouse_area, row, scrollable, slider, stack, text, Space,
};
use iced::{Color, Element, Length, Shadow, Task, Vector};

use crate::types::{FitMode, PageData, PageLayout, ReadingDirection, SpreadMode, ZoomMode};
use crate::ui::icons;

// ---------------------------------------------------------------------------
// Celestial Theme Color Palette (Exacting Obsidian/Purple Craft)
// ---------------------------------------------------------------------------
pub const BG_OBSIDIAN: Color = Color::from_rgb(
    0x0B as f32 / 255.0,
    0x0B as f32 / 255.0,
    0x14 as f32 / 255.0,
); // #0B0B14 - deep obsidian canvas
pub const BG_CELESTIAL_GLASS: Color = Color::from_rgba(
    0x12 as f32 / 255.0,
    0x11 as f32 / 255.0,
    0x24 as f32 / 255.0,
    0.92,
); // #121124 - semi-transparent celestial glass
pub const BG_CARD_SURFACE: Color = Color::from_rgba(
    0x1A as f32 / 255.0,
    0x18 as f32 / 255.0,
    0x30 as f32 / 255.0,
    0.85,
); // elevated button/card surface
pub const BG_CARD_ACTIVE: Color = Color::from_rgba(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
    0.28,
); // active button surface
pub const BORDER_VIOLET: Color = Color::from_rgba(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
    0.35,
); // soft violet border
pub const BORDER_VIOLET_BRIGHT: Color = Color::from_rgba(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
    0.75,
); // active/hover violet border
pub const ACCENT_PURPLE: Color = Color::from_rgb(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
); // #9C6CFF - primary brand accent
pub const TEXT_LAVENDER: Color = Color::from_rgb(
    0xE0 as f32 / 255.0,
    0xDE as f32 / 255.0,
    0xF4 as f32 / 255.0,
); // #E0DEF4 - soft lavender text
pub const TEXT_MUTED: Color = Color::from_rgb(
    0x98 as f32 / 255.0,
    0x98 as f32 / 255.0,
    0xA8 as f32 / 255.0,
); // #9898A8 - secondary muted text
pub const TEXT_FAINT: Color = Color::from_rgb(
    0x58 as f32 / 255.0,
    0x58 as f32 / 255.0,
    0x68 as f32 / 255.0,
); // #585868 - faint text

// ---------------------------------------------------------------------------
// Celestial Style Helpers
// ---------------------------------------------------------------------------
fn celestial_container_style(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(BG_CELESTIAL_GLASS)),
        border: border::Border {
            color: BORDER_VIOLET,
            width: 1.0,
            radius: 12.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.65),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 20.0,
        },
        text_color: Some(TEXT_LAVENDER),
    }
}

fn celestial_button_style(
    is_active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = match status {
            button::Status::Active => (
                if is_active {
                    BG_CARD_ACTIVE
                } else {
                    BG_CARD_SURFACE
                },
                if is_active {
                    BORDER_VIOLET_BRIGHT
                } else {
                    BORDER_VIOLET
                },
            ),
            button::Status::Hovered => (
                Color::from_rgba8(0x9C, 0x6C, 0xFF, 0.38),
                BORDER_VIOLET_BRIGHT,
            ),
            button::Status::Pressed => (
                Color::from_rgba8(0x9C, 0x6C, 0xFF, 0.55),
                ACCENT_PURPLE,
            ),
            button::Status::Disabled => (
                Color::from_rgba8(0x12, 0x11, 0x24, 0.40),
                Color::from_rgba8(0x40, 0x3B, 0x58, 0.25),
            ),
        };

        button::Style {
            background: Some(iced::Background::Color(bg)),
            text_color: if status == button::Status::Disabled {
                TEXT_FAINT
            } else if is_active {
                Color::WHITE
            } else {
                TEXT_LAVENDER
            },
            border: border::Border {
                color: border_color,
                width: 1.0,
                radius: 8.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Manga Reader State & Messages
// ---------------------------------------------------------------------------
#[derive(Debug, Clone)]
pub struct StreamChapterInfo {
    pub manga_id: String,
    pub manga_title: String,
    pub chapter_id: String,
    pub chapter_number: String,
    pub all_chapters: Vec<crate::types::ChapterItem>,
    pub chapter_index: usize,
}

#[derive(Debug, Clone)]
pub struct LocalChapterInfo {
    pub series_id: i64,
    pub series_title: String,
    pub chapter_index: usize,
    pub all_chapters: Vec<crate::db::DbChapter>,
}

#[derive(Debug, Clone)]
pub struct MangaReader {
    pub book_id: i64,
    pub total_pages: usize,
    pub current_page: usize,
    pub layout: PageLayout,
    pub spread_mode: SpreadMode,
    pub direction: ReadingDirection,
    pub invert_arrow_keys: bool,
    pub fit_mode: FitMode,
    pub zoom_mode: ZoomMode,
    pub long_strip_padding: f32,
    pub auto_crop_margins: bool,
    long_strip_scroll_ratio: f32,
    pub show_osd: bool,
    pub current_pages_data: Vec<PageData>,
    cached_handles: std::collections::HashMap<(usize, bool), Vec<image::Handle>>,
    page_dimensions: std::collections::HashMap<usize, (u32, u32)>,
    pub chapter_info: Option<StreamChapterInfo>,
    pub local_chapter_info: Option<LocalChapterInfo>,
    pub is_fullscreen: bool,
}

#[derive(Debug, Clone)]
pub enum MangaMessage {
    NextPage,
    PrevPage,
    GoToPage(usize),
    ToggleSpreadMode,
    SetLayout(PageLayout),
    ToggleLongStrip,
    ToggleDirection,
    SetZoom(ZoomMode),
    SetFitMode(FitMode),
    SetLongStripPadding(f32),
    ToggleAutoCropMargins,
    LongStripScrolled(scrollable::Viewport),
    ToggleOsd,
    ToggleFullscreen,
    NextChapter,
    PrevChapter,
    BackToLibrary,
    PageLoaded(PageData),
}

impl MangaReader {
    const CACHE_WINDOW_BEHIND: usize = 4;
    const CACHE_WINDOW_AHEAD: usize = 6;
    const DEFAULT_PLACEHOLDER_HEIGHT: f32 = 1100.0;

    /// Create a new MangaReader instance.
    pub fn new(book_id: i64, total_pages: usize, current_page: usize) -> Self {
        let safe_current_page = if total_pages > 0 {
            current_page.min(total_pages - 1)
        } else {
            0
        };
        let initial_scroll_ratio = if total_pages > 1 {
            safe_current_page as f32 / (total_pages - 1) as f32
        } else {
            0.0
        };

        Self {
            book_id,
            total_pages,
            current_page: safe_current_page,
            layout: PageLayout::Single,
            spread_mode: SpreadMode::Single,
            direction: ReadingDirection::RightToLeft, // RTL default for manga!
            invert_arrow_keys: false,
            fit_mode: FitMode::FitPage,
            zoom_mode: ZoomMode::FitPage,
            long_strip_padding: 0.0,
            auto_crop_margins: false,
            long_strip_scroll_ratio: initial_scroll_ratio,
            show_osd: true,
            current_pages_data: Vec::new(),
            cached_handles: std::collections::HashMap::new(),
            page_dimensions: std::collections::HashMap::new(),
            chapter_info: None,
            local_chapter_info: None,
            is_fullscreen: false,
        }
    }

    /// Apply user reader settings (reading direction and arrow-key inversion).
    pub fn apply_settings(&mut self, direction: ReadingDirection, invert_arrow_keys: bool) {
        self.direction = direction;
        self.invert_arrow_keys = invert_arrow_keys;
    }

    /// Apply persisted layout, fit, padding, and auto-crop preferences while keeping
    /// legacy `spread_mode` and `zoom_mode` fields synchronized.
    pub fn apply_reader_preferences(
        &mut self,
        layout: PageLayout,
        fit_mode: FitMode,
        long_strip_padding: f32,
        auto_crop_margins: bool,
    ) {
        self.set_layout_internal(layout, false);
        self.fit_mode = fit_mode;
        self.zoom_mode = ZoomMode::from(fit_mode);
        self.long_strip_padding = long_strip_padding.clamp(0.0, 64.0);
        if self.auto_crop_margins != auto_crop_margins {
            self.auto_crop_margins = auto_crop_margins;
            self.invalidate_crop_cache();
        }
    }

    /// Builder variant to attach user reader settings during construction.
    pub fn with_settings(
        mut self,
        direction: ReadingDirection,
        invert_arrow_keys: bool,
    ) -> Self {
        self.apply_settings(direction, invert_arrow_keys);
        self
    }

    /// Attaches streaming chapter information for online reading navigation.
    pub fn with_chapter_info(mut self, info: StreamChapterInfo) -> Self {
        self.chapter_info = Some(info);
        self
    }

    /// Attaches local series chapter information for sequential reading navigation.
    pub fn with_local_chapter_info(mut self, info: LocalChapterInfo) -> Self {
        self.local_chapter_info = Some(info);
        self
    }

    /// Checks if a next chapter is available (either remote stream or local series).
    pub fn has_next_chapter(&self) -> bool {
        if let Some(ref remote) = self.chapter_info {
            remote.chapter_index + 1 < remote.all_chapters.len()
        } else if let Some(ref local) = self.local_chapter_info {
            local.chapter_index + 1 < local.all_chapters.len()
        } else {
            false
        }
    }

    /// Checks if a previous chapter is available (either remote stream or local series).
    pub fn has_prev_chapter(&self) -> bool {
        if let Some(ref remote) = self.chapter_info {
            remote.chapter_index > 0
        } else if let Some(ref local) = self.local_chapter_info {
            local.chapter_index > 0
        } else {
            false
        }
    }

    /// Check whether the reader is currently displaying the final page or spread of the chapter,
    /// or has scrolled to the bottom in LongStrip mode.
    pub fn is_at_end(&self) -> bool {
        if self.total_pages == 0 {
            return false;
        }
        if self.layout == PageLayout::LongStrip {
            return self.long_strip_scroll_ratio >= 0.98
                || self.current_page + 1 >= self.total_pages;
        }
        let displayed = self.pages_to_display();
        displayed.contains(&(self.total_pages.saturating_sub(1)))
            || self.current_page + 1 >= self.total_pages
    }

    /// Check whether the reader is at the start (page 0).
    pub fn is_at_start(&self) -> bool {
        self.total_pages > 0 && self.current_page == 0
    }

    /// Returns `true` when the reader is within the last 3 pages of the chapter.
    pub fn is_near_chapter_end(&self) -> bool {
        self.total_pages > 0 && self.current_page + 3 >= self.total_pages
    }

    /// Returns the effective progress page index for persistence/completion tracking.
    /// When `is_at_end()` is true (including double-page spreads showing the final page
    /// or LongStrip scrolled to the bottom), returns `total_pages - 1`.
    pub fn effective_progress_page(&self) -> usize {
        if self.is_at_end() {
            self.total_pages.saturating_sub(1)
        } else {
            self.current_page
        }
    }

    /// Clears all cached GPU image handles (for chapter switches or memory cleanup).
    pub fn clear_cached_handles(&mut self) {
        self.cached_handles.clear();
    }

    fn set_layout_internal(&mut self, layout: PageLayout, default_fit_on_long_strip: bool) {
        self.layout = layout;
        match layout {
            PageLayout::Single => self.spread_mode = SpreadMode::Single,
            PageLayout::Double => self.spread_mode = SpreadMode::Double,
            PageLayout::AutoSpread => self.spread_mode = SpreadMode::AutoSpread,
            PageLayout::LongStrip => {
                if default_fit_on_long_strip {
                    self.fit_mode = FitMode::FitWidth;
                    self.zoom_mode = ZoomMode::FitWidth;
                }
                self.sync_scroll_ratio_from_page();
            }
        }
        self.prune_cached_pages();
    }

    fn sync_scroll_ratio_from_page(&mut self) {
        if self.total_pages <= 1 {
            self.long_strip_scroll_ratio = if self.total_pages == 1 { 1.0 } else { 0.0 };
        } else {
            self.long_strip_scroll_ratio =
                (self.current_page as f32 / (self.total_pages - 1) as f32).clamp(0.0, 1.0);
        }
    }

    fn invalidate_crop_cache(&mut self) {
        let target_crop = self.auto_crop_margins;
        self.current_pages_data.clear();
        self.cached_handles
            .retain(|&(_, cropped), _| cropped == target_crop);
    }

    /// Update manga reader state given a MangaMessage.
    pub fn update(&mut self, message: MangaMessage) -> Task<MangaMessage> {
        match message {
            MangaMessage::NextPage => {
                let step = self.step_size_forward();
                if self.total_pages > 0 {
                    self.current_page = (self.current_page + step).min(self.total_pages - 1);
                    self.sync_scroll_ratio_from_page();
                    self.prune_cached_pages();
                }
            }
            MangaMessage::PrevPage => {
                let step = self.step_size_backward();
                self.current_page = self.current_page.saturating_sub(step);
                self.sync_scroll_ratio_from_page();
                self.prune_cached_pages();
            }
            MangaMessage::GoToPage(target) => {
                if self.total_pages > 0 {
                    self.current_page = target.min(self.total_pages - 1);
                    self.sync_scroll_ratio_from_page();
                    self.prune_cached_pages();
                }
            }
            MangaMessage::ToggleSpreadMode => {
                let next_spread = if self.layout == PageLayout::LongStrip {
                    self.spread_mode
                } else {
                    match self.spread_mode {
                        SpreadMode::Single => SpreadMode::Double,
                        SpreadMode::Double => SpreadMode::AutoSpread,
                        SpreadMode::AutoSpread => SpreadMode::Single,
                    }
                };
                self.spread_mode = next_spread;
                self.layout = PageLayout::from(next_spread);
            }
            MangaMessage::SetLayout(layout) => {
                self.set_layout_internal(layout, true);
            }
            MangaMessage::ToggleLongStrip => {
                if self.layout == PageLayout::LongStrip {
                    let restored = PageLayout::from(self.spread_mode);
                    self.set_layout_internal(restored, false);
                } else {
                    self.set_layout_internal(PageLayout::LongStrip, true);
                }
            }
            MangaMessage::ToggleDirection => {
                self.direction = match self.direction {
                    ReadingDirection::RightToLeft => ReadingDirection::LeftToRight,
                    ReadingDirection::LeftToRight => ReadingDirection::RightToLeft,
                };
            }
            MangaMessage::SetZoom(zoom) => {
                self.zoom_mode = zoom;
                self.fit_mode = FitMode::from(zoom);
            }
            MangaMessage::SetFitMode(fit) => {
                self.fit_mode = fit;
                self.zoom_mode = ZoomMode::from(fit);
            }
            MangaMessage::SetLongStripPadding(padding) => {
                self.long_strip_padding = padding.clamp(0.0, 64.0);
            }
            MangaMessage::ToggleAutoCropMargins => {
                self.auto_crop_margins = !self.auto_crop_margins;
                self.invalidate_crop_cache();
            }
            MangaMessage::LongStripScrolled(viewport) => {
                self.handle_long_strip_scroll(viewport);
            }
            MangaMessage::ToggleOsd => {
                self.show_osd = !self.show_osd;
            }
            MangaMessage::ToggleFullscreen => {
                self.is_fullscreen = !self.is_fullscreen;
            }
            MangaMessage::NextChapter | MangaMessage::PrevChapter => {
                // Handled by application container/router
            }
            MangaMessage::BackToLibrary => {
                // Handled by application container/router
            }
            MangaMessage::PageLoaded(page) => {
                let effective_height = if !page.tiles.is_empty() {
                    let tile_sum: u32 = page.tiles.iter().map(|t| t.height).sum();
                    page.height.max(tile_sum)
                } else {
                    page.height
                };
                if page.width > 0 && effective_height > 0 {
                    self.page_dimensions
                        .insert(page.page_index, (page.width, effective_height));
                }

                let handles: Vec<image::Handle> = if !page.tiles.is_empty() {
                    page.tiles
                        .iter()
                        .map(|tile| image::Handle::from_bytes(tile.raw_bytes.to_vec()))
                        .collect()
                } else {
                    vec![image::Handle::from_bytes(page.raw_bytes.to_vec())]
                };
                self.cached_handles
                    .insert((page.page_index, page.auto_cropped), handles);

                self.current_pages_data
                    .retain(|p| p.page_index != page.page_index);
                self.current_pages_data.push(page);
                self.current_pages_data.sort_by_key(|p| p.page_index);
                self.prune_cached_pages();
            }
        }
        Task::none()
    }

    fn handle_long_strip_scroll(&mut self, viewport: scrollable::Viewport) {
        if self.total_pages == 0 {
            self.long_strip_scroll_ratio = 0.0;
            return;
        }

        let bounds = viewport.bounds();
        let content = viewport.content_bounds();
        let abs_y = viewport.absolute_offset().y.max(0.0);
        let max_scroll = (content.height - bounds.height).max(0.0);

        let ratio = if max_scroll > 0.5 {
            (abs_y / max_scroll).clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.long_strip_scroll_ratio = ratio;

        let new_page = if self.total_pages == 1 || abs_y <= 1.0 {
            0
        } else if ratio >= 0.99 {
            self.total_pages - 1
        } else {
            let ref_width = bounds.width.max(320.0);
            let mut total_est = 0.0_f32;
            for idx in 0..self.total_pages {
                total_est += self.estimated_page_height(idx, ref_width);
                if idx + 1 < self.total_pages {
                    total_est += self.long_strip_padding;
                }
            }

            let scale = if total_est > 1.0 && content.height > 1.0 {
                content.height / total_est
            } else {
                1.0
            };

            let focal_y = abs_y + bounds.height * 0.35;
            let mut acc_y = 0.0_f32;
            let mut found = self.total_pages - 1;
            for idx in 0..self.total_pages {
                let page_h = self.estimated_page_height(idx, ref_width) * scale;
                let step = page_h + self.long_strip_padding * scale;
                if focal_y < acc_y + step {
                    found = idx;
                    break;
                }
                acc_y += step;
            }
            found
        };

        if new_page != self.current_page {
            self.current_page = new_page;
            self.prune_cached_pages();
        }
    }

    fn estimated_page_height(&self, page_index: usize, reference_width: f32) -> f32 {
        if let Some(&(w, h)) = self.page_dimensions.get(&page_index) {
            if w > 0 && h > 0 {
                return match self.zoom_mode {
                    ZoomMode::Original => h as f32,
                    ZoomMode::FitHeight => (h as f32).min(900.0),
                    ZoomMode::FitWidth | ZoomMode::FitPage => {
                        let target_w = reference_width.min(w as f32).max(200.0);
                        ((h as f32) * (target_w / w as f32)).max(120.0)
                    }
                };
            }
        }
        Self::DEFAULT_PLACEHOLDER_HEIGHT
    }

    /// Retrieve PageData for a given page index if already loaded.
    pub fn page_data_for(&self, index: usize) -> Option<&PageData> {
        self.current_pages_data
            .iter()
            .find(|p| p.page_index == index)
    }

    /// Returns the inclusive `(start, end)` page index range for the virtualized
    /// LongStrip GPU handle cache window around `current_page`.
    fn long_strip_cache_window(&self) -> (usize, usize) {
        if self.total_pages == 0 {
            return (0, 0);
        }
        let start = self.current_page.saturating_sub(Self::CACHE_WINDOW_BEHIND);
        let end = (self.current_page + Self::CACHE_WINDOW_AHEAD).min(self.total_pages - 1);
        (start, end)
    }

    /// Calculate the list of page indices to display in the current viewport.
    /// In RTL double spread: right side is current_page, left side is current_page + 1.
    /// If current page is a wide spread (`is_spread`), render as a single wide view.
    /// In LongStrip mode, returns the immediate visible page window starting at `current_page`.
    pub fn pages_to_display(&self) -> Vec<usize> {
        if self.total_pages == 0 {
            return Vec::new();
        }

        if self.layout == PageLayout::LongStrip {
            let end = (self.current_page + 2).min(self.total_pages - 1);
            return (self.current_page..=end).collect();
        }

        match self.spread_mode {
            SpreadMode::Single => vec![self.current_page],
            SpreadMode::Double | SpreadMode::AutoSpread => {
                // If current page is detected as a wide spread, render single wide view
                if let Some(page) = self.page_data_for(self.current_page) {
                    if page.is_spread {
                        return vec![self.current_page];
                    }
                }

                if self.current_page + 1 < self.total_pages {
                    // If next page is wide spread, don't combine into double spread
                    if let Some(next_page) = self.page_data_for(self.current_page + 1) {
                        if next_page.is_spread {
                            return vec![self.current_page];
                        }
                    }

                    // In RTL double spread: right side is current_page, left side is current_page + 1!
                    // Visual row order from left to right: [current_page + 1, current_page]
                    match self.direction {
                        ReadingDirection::RightToLeft => {
                            vec![self.current_page + 1, self.current_page]
                        }
                        ReadingDirection::LeftToRight => {
                            vec![self.current_page, self.current_page + 1]
                        }
                    }
                } else {
                    vec![self.current_page]
                }
            }
        }
    }

    /// Number of pages to advance on NextPage.
    pub fn step_size_forward(&self) -> usize {
        if self.layout == PageLayout::LongStrip {
            return 1;
        }
        let displayed = self.pages_to_display();
        if displayed.len() >= 2 {
            2
        } else {
            1
        }
    }

    /// Number of pages to retreat on PrevPage.
    pub fn step_size_backward(&self) -> usize {
        if self.layout == PageLayout::LongStrip {
            return if self.current_page == 0 { 0 } else { 1 };
        }
        match self.spread_mode {
            SpreadMode::Single => 1,
            SpreadMode::Double | SpreadMode::AutoSpread => {
                if self.current_page == 0 {
                    0
                } else if self.current_page == 1 {
                    1
                } else {
                    let prev1_spread = self
                        .page_data_for(self.current_page - 1)
                        .is_some_and(|p| p.is_spread);
                    let prev2_spread = self
                        .page_data_for(self.current_page - 2)
                        .is_some_and(|p| p.is_spread);
                    if prev1_spread || prev2_spread {
                        1
                    } else {
                        2
                    }
                }
            }
        }
    }

    /// Returns the next 2-3 unloaded page indices ahead of the currently displayed page(s)
    /// (or ahead of the immediate visible window in LongStrip mode).
    pub fn prefetch_page_indices(&self) -> Vec<usize> {
        if self.total_pages == 0 {
            return Vec::new();
        }
        let max_displayed = self
            .pages_to_display()
            .into_iter()
            .max()
            .unwrap_or(self.current_page);
        let max_cache = (self.current_page + Self::CACHE_WINDOW_AHEAD).min(self.total_pages - 1);

        let mut prefetch = Vec::with_capacity(3);
        let mut candidate = max_displayed + 1;
        while candidate <= max_cache && prefetch.len() < 3 {
            if self.page_data_for(candidate).is_none() {
                prefetch.push(candidate);
            }
            candidate += 1;
        }
        prefetch
    }

    /// List of page indices currently required for rendering and pipeline preloading.
    pub fn needed_page_indices(&self) -> Vec<usize> {
        let mut indices = self.pages_to_display();
        for idx in self.prefetch_page_indices() {
            if !indices.contains(&idx) {
                indices.push(idx);
            }
        }
        indices
    }

    /// Clean up cached pages distant from current view to conserve memory.
    fn prune_cached_pages(&mut self) {
        let min_idx = self.current_page.saturating_sub(Self::CACHE_WINDOW_BEHIND);
        let max_idx = self.current_page + Self::CACHE_WINDOW_AHEAD;
        self.current_pages_data
            .retain(|p| p.page_index >= min_idx && p.page_index <= max_idx);
        self.cached_handles
            .retain(|&(idx, _), _| idx >= min_idx && idx <= max_idx);
    }

    /// Resolve cached GPU handles for a loaded page (supporting both normal and tiled pages).
    fn handles_for_page(&self, data: &PageData) -> Vec<image::Handle> {
        if let Some(handles) = self
            .cached_handles
            .get(&(data.page_index, data.auto_cropped))
        {
            return handles.clone();
        }
        if let Some(handles) = self
            .cached_handles
            .get(&(data.page_index, self.auto_crop_margins))
        {
            return handles.clone();
        }
        if !data.tiles.is_empty() {
            data.tiles
                .iter()
                .map(|tile| image::Handle::from_bytes(tile.raw_bytes.to_vec()))
                .collect()
        } else {
            vec![image::Handle::from_bytes(data.raw_bytes.to_vec())]
        }
    }

    /// Render a loaded page (either a single image or a 0-spacing vertical stack of tiles).
    fn render_loaded_page_widget<'a>(
        &self,
        data: &'a PageData,
        in_long_strip: bool,
    ) -> Element<'a, MangaMessage> {
        let handles = self.handles_for_page(data);

        if !data.tiles.is_empty() && handles.len() == data.tiles.len() {
            let mut tile_col = column![]
                .spacing(0)
                .align_x(alignment::Horizontal::Center)
                .width(Length::Fill);

            for (tile, handle) in data.tiles.iter().zip(handles) {
                let tile_img: Element<'a, MangaMessage> = match self.zoom_mode {
                    ZoomMode::Original => image(handle)
                        .content_fit(iced::ContentFit::None)
                        .width(Length::Fixed(tile.width as f32))
                        .height(Length::Fixed(tile.height as f32))
                        .into(),
                    ZoomMode::FitWidth | ZoomMode::FitPage | ZoomMode::FitHeight => image(handle)
                        .content_fit(iced::ContentFit::ScaleDown)
                        .width(Length::Fill)
                        .into(),
                };
                tile_col = tile_col.push(tile_img);
            }

            return tile_col.into();
        }

        let handle = handles
            .into_iter()
            .next()
            .unwrap_or_else(|| image::Handle::from_bytes(data.raw_bytes.to_vec()));
        let img = image(handle);

        if in_long_strip {
            match self.zoom_mode {
                ZoomMode::FitWidth | ZoomMode::FitPage => img
                    .content_fit(iced::ContentFit::ScaleDown)
                    .width(Length::Fill)
                    .into(),
                ZoomMode::FitHeight => img
                    .content_fit(iced::ContentFit::Contain)
                    .height(Length::Fixed((data.height as f32).clamp(200.0, 900.0)))
                    .width(Length::Shrink)
                    .into(),
                ZoomMode::Original => img
                    .content_fit(iced::ContentFit::None)
                    .width(Length::Fixed(data.width as f32))
                    .height(Length::Fixed(data.height as f32))
                    .into(),
            }
        } else {
            match self.zoom_mode {
                ZoomMode::FitPage => img
                    .content_fit(iced::ContentFit::Contain)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into(),
                ZoomMode::FitWidth => img
                    .content_fit(iced::ContentFit::ScaleDown)
                    .width(Length::Fill)
                    .into(),
                ZoomMode::FitHeight => img
                    .content_fit(iced::ContentFit::Contain)
                    .height(Length::Fill)
                    .width(Length::Shrink)
                    .into(),
                ZoomMode::Original => img
                    .content_fit(iced::ContentFit::None)
                    .width(Length::Fixed(data.width as f32))
                    .height(Length::Fixed(data.height as f32))
                    .into(),
            }
        }
    }

    /// Render a single page image or celestial placeholder (paged/spread modes).
    fn render_page_image(&self, page_index: usize) -> Element<'_, MangaMessage> {
        let is_scrollable = matches!(self.zoom_mode, ZoomMode::FitWidth | ZoomMode::Original);

        if let Some(data) = self.page_data_for(page_index) {
            let img_widget = self.render_loaded_page_widget(data, false);
            let is_tiled = !data.tiles.is_empty();

            let c = container(img_widget).center_x(Length::Fill);
            if is_scrollable || is_tiled {
                c.height(Length::Shrink).into()
            } else {
                c.center_y(Length::Fill).height(Length::Fill).into()
            }
        } else {
            // Celestial loading placeholder card
            let card = container(
                column![
                    icons::icon_refresh_colored(28.0, ACCENT_PURPLE),
                    text(format!("Loading Page {}...", page_index + 1))
                        .size(16)
                        .color(TEXT_LAVENDER),
                    text("Decoding page frame...")
                        .size(12)
                        .color(TEXT_MUTED),
                ]
                .spacing(8)
                .align_x(alignment::Horizontal::Center),
            )
            .padding(32)
            .center_x(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(iced::Background::Color(Color::from_rgba8(
                    0x12, 0x11, 0x24, 0.65,
                ))),
                border: border::Border {
                    color: BORDER_VIOLET,
                    width: 1.0,
                    radius: 12.0.into(),
                },
                shadow: Shadow::default(),
                text_color: Some(TEXT_LAVENDER),
            });

            if is_scrollable {
                card.height(Length::Shrink).into()
            } else {
                card.center_y(Length::Fill).height(Length::Fill).into()
            }
        }
    }

    /// Render a single slot in LongStrip vertical scroll mode.
    /// Pages inside the virtualized cache window render GPU textures (or a loading card);
    /// distant pages render lightweight height-preserving placeholders.
    fn render_long_strip_page(&self, page_index: usize) -> Element<'_, MangaMessage> {
        let (win_start, win_end) = self.long_strip_cache_window();
        let in_window = page_index >= win_start && page_index <= win_end;

        if in_window {
            if let Some(data) = self.page_data_for(page_index) {
                let img_widget = self.render_loaded_page_widget(data, true);
                return container(img_widget)
                    .width(Length::Fill)
                    .height(Length::Shrink)
                    .center_x(Length::Fill)
                    .into();
            }

            let placeholder_h = self
                .estimated_page_height(page_index, 800.0)
                .clamp(240.0, 1200.0);
            return container(
                column![
                    icons::icon_refresh_colored(24.0, ACCENT_PURPLE),
                    text(format!("Loading Page {}...", page_index + 1))
                        .size(14)
                        .color(TEXT_LAVENDER),
                ]
                .spacing(8)
                .align_x(alignment::Horizontal::Center),
            )
            .width(Length::Fill)
            .height(Length::Fixed(placeholder_h))
            .center_x(Length::Fill)
            .center_y(Length::Fixed(placeholder_h))
            .style(|_theme| container::Style {
                background: Some(iced::Background::Color(Color::from_rgba8(
                    0x12, 0x11, 0x24, 0.45,
                ))),
                ..container::Style::default()
            })
            .into();
        }

        // Distant page outside virtualized window: lightweight height-preserving spacer
        let placeholder_h = self
            .estimated_page_height(page_index, 800.0)
            .clamp(240.0, 2400.0);
        container(Space::new(Length::Fill, Length::Fixed(placeholder_h)))
            .width(Length::Fill)
            .height(Length::Fixed(placeholder_h))
            .style(|_theme| container::Style {
                background: Some(iced::Background::Color(BG_OBSIDIAN)),
                ..container::Style::default()
            })
            .into()
    }

    /// Render floating top navigation bar.
    fn render_top_osd(&self) -> Element<'_, MangaMessage> {
        let current_num = if self.total_pages == 0 {
            0
        } else {
            self.current_page + 1
        };
        let percent = if self.total_pages > 0 {
            ((current_num as f32 / self.total_pages as f32) * 100.0).round() as usize
        } else {
            0
        };

        let counter_label = if let Some(ref info) = self.chapter_info {
            let ch_str = if info.chapter_number.is_empty() {
                "".to_string()
            } else {
                format!(" • Ch. {}", info.chapter_number)
            };
            format!(
                "{}{} • Page {} / {} ({}%)",
                info.manga_title, ch_str, current_num, self.total_pages, percent
            )
        } else if let Some(ref local) = self.local_chapter_info {
            let ch_name = local
                .all_chapters
                .get(local.chapter_index)
                .map(|c| c.title.as_str())
                .unwrap_or("Chapter");
            format!(
                "{} • {} • Page {} / {} ({}%)",
                local.series_title, ch_name, current_num, self.total_pages, percent
            )
        } else {
            format!("Page {} / {} ({}%)", current_num, self.total_pages, percent)
        };

        let back_btn = button(
            row![
                icons::icon_arrow_left_colored(14.0, ACCENT_PURPLE),
                text("Back").size(14).color(TEXT_LAVENDER),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 12])
        .style(celestial_button_style(false))
        .on_press(MangaMessage::BackToLibrary);

        let title_info = text(counter_label).size(13).color(TEXT_LAVENDER);

        let fs_icon = if self.is_fullscreen {
            icons::icon_minimize_colored(14.0, TEXT_LAVENDER)
        } else {
            icons::icon_maximize_colored(14.0, TEXT_LAVENDER)
        };
        let fs_btn = button(fs_icon)
            .padding([6, 10])
            .style(celestial_button_style(false))
            .on_press(MangaMessage::ToggleFullscreen);

        let hide_btn = button(icons::icon_x_colored(14.0, TEXT_MUTED))
            .padding([6, 10])
            .style(celestial_button_style(false))
            .on_press(MangaMessage::ToggleOsd);

        container(
            row![
                back_btn,
                Space::with_width(Length::Fill),
                title_info,
                Space::with_width(Length::Fill),
                row![fs_btn, hide_btn].spacing(6),
            ]
            .spacing(12)
            .align_y(alignment::Vertical::Center)
            .width(Length::Fill),
        )
        .padding([8, 14])
        .width(Length::Fill)
        .style(celestial_container_style)
        .into()
    }

    /// Render floating bottom scrubber and mode controls dock.
    fn render_bottom_osd(&self) -> Element<'_, MangaMessage> {
        let current_num = if self.total_pages == 0 {
            0
        } else {
            self.current_page + 1
        };

        // Navigation buttons with Lucide SVG chevrons
        let has_prev = self.current_page > 0 || self.has_prev_chapter();
        let prev_btn = button(
            row![
                icons::icon_chevron_left_colored(
                    13.0,
                    if has_prev {
                        TEXT_LAVENDER
                    } else {
                        TEXT_FAINT
                    },
                ),
                text("Prev").size(13),
            ]
            .spacing(4)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 12])
        .style(celestial_button_style(false))
        .on_press_maybe(if has_prev {
            Some(MangaMessage::PrevPage)
        } else {
            None
        });

        let has_next = (self.current_page + 1 < self.total_pages) || self.has_next_chapter();
        let next_btn = button(
            row![
                text("Next").size(13),
                icons::icon_chevron_right_colored(
                    13.0,
                    if has_next {
                        TEXT_LAVENDER
                    } else {
                        TEXT_FAINT
                    },
                ),
            ]
            .spacing(4)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 12])
        .style(celestial_button_style(false))
        .on_press_maybe(if has_next {
            Some(MangaMessage::NextPage)
        } else {
            None
        });

        // Interactive scrubber slider
        let scrubber_slider = slider(
            1.0..=(self.total_pages.max(1) as f32),
            current_num as f32,
            |val| MangaMessage::GoToPage((val.round() as usize).saturating_sub(1)),
        )
        .width(Length::Fill)
        .style(|_theme, status| {
            let (handle_bg, handle_border) = match status {
                slider::Status::Active => (ACCENT_PURPLE, Color::WHITE),
                slider::Status::Hovered => (Color::from_rgb8(0xBA, 0x94, 0xFF), Color::WHITE),
                slider::Status::Dragged => (Color::from_rgb8(0xCF, 0xB2, 0xFF), Color::WHITE),
            };

            slider::Style {
                rail: slider::Rail {
                    backgrounds: (
                        iced::Background::Color(ACCENT_PURPLE),
                        iced::Background::Color(Color::from_rgba8(0x28, 0x25, 0x48, 0.8)),
                    ),
                    width: 4.0,
                    border: border::Border {
                        radius: 2.0.into(),
                        ..border::Border::default()
                    },
                },
                handle: slider::Handle {
                    shape: slider::HandleShape::Circle { radius: 7.0 },
                    background: iced::Background::Color(handle_bg),
                    border_width: 1.5,
                    border_color: handle_border,
                },
            }
        });

        let scrubber_row = row![prev_btn, scrubber_slider, next_btn,]
            .spacing(12)
            .align_y(alignment::Vertical::Center)
            .width(Length::Fill);

        // Direction button
        let dir_label = match self.direction {
            ReadingDirection::RightToLeft => "RTL",
            ReadingDirection::LeftToRight => "LTR",
        };
        let dir_btn = button(
            row![
                icons::icon_arrow_left_right_colored(13.0, TEXT_LAVENDER),
                text(dir_label).size(12),
            ]
            .spacing(5)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 10])
        .style(celestial_button_style(false))
        .on_press(MangaMessage::ToggleDirection);

        // Spread mode button
        let spread_label = match self.spread_mode {
            SpreadMode::Single => "1-Page",
            SpreadMode::Double => "2-Page",
            SpreadMode::AutoSpread => "Auto",
        };
        let is_long_strip = self.layout == PageLayout::LongStrip;
        let spread_btn = button(
            row![
                icons::icon_book_colored(13.0, TEXT_LAVENDER),
                text(spread_label).size(12),
            ]
            .spacing(5)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 10])
        .style(celestial_button_style(
            !is_long_strip && self.spread_mode != SpreadMode::Single,
        ))
        .on_press(MangaMessage::ToggleSpreadMode);

        // Long-Strip / Webtoon vertical scroll toggle
        let long_strip_btn = button(text("Long-Strip").size(12))
            .padding([6, 10])
            .style(celestial_button_style(is_long_strip))
            .on_press(MangaMessage::ToggleLongStrip);

        // Quick padding cycle (0px -> 8px -> 16px -> 0px) when in Long-Strip mode
        let padding_btn = if is_long_strip {
            let next_padding = if self.long_strip_padding < 4.0 {
                8.0
            } else if self.long_strip_padding < 12.0 {
                16.0
            } else {
                0.0
            };
            let pad_label = format!("Gap {}px", self.long_strip_padding.round() as u32);
            Some(
                button(text(pad_label).size(12))
                    .padding([6, 10])
                    .style(celestial_button_style(self.long_strip_padding > 0.0))
                    .on_press(MangaMessage::SetLongStripPadding(next_padding)),
            )
        } else {
            None
        };

        // Fit preset buttons
        let fit_page_btn = button(text("Fit Page").size(12))
            .padding([6, 9])
            .style(celestial_button_style(self.fit_mode == FitMode::FitPage))
            .on_press(MangaMessage::SetFitMode(FitMode::FitPage));

        let fit_width_btn = button(text("Fit Width").size(12))
            .padding([6, 9])
            .style(celestial_button_style(self.fit_mode == FitMode::FitWidth))
            .on_press(MangaMessage::SetFitMode(FitMode::FitWidth));

        let fit_height_btn = button(text("Fit Height").size(12))
            .padding([6, 9])
            .style(celestial_button_style(self.fit_mode == FitMode::FitHeight))
            .on_press(MangaMessage::SetFitMode(FitMode::FitHeight));

        let original_btn = button(text("100%").size(12))
            .padding([6, 9])
            .style(celestial_button_style(
                self.fit_mode == FitMode::OriginalSize,
            ))
            .on_press(MangaMessage::SetFitMode(FitMode::OriginalSize));

        // Auto-Crop margins toggle
        let auto_crop_btn = button(text("Auto-Crop").size(12))
            .padding([6, 9])
            .style(celestial_button_style(self.auto_crop_margins))
            .on_press(MangaMessage::ToggleAutoCropMargins);

        // Chapter navigation when reading streamed manga or local series
        let (prev_ch_btn, next_ch_btn) = if self.chapter_info.is_some() || self.local_chapter_info.is_some() {
            let has_prev = self.has_prev_chapter();
            let has_next = self.has_next_chapter();

            let p_btn = button(
                row![
                    icons::icon_chevron_left_colored(
                        12.0,
                        if has_prev {
                            TEXT_LAVENDER
                        } else {
                            TEXT_FAINT
                        },
                    ),
                    text("Prev Ch.").size(12),
                ]
                .spacing(4)
                .align_y(alignment::Vertical::Center),
            )
            .padding([6, 10])
            .style(celestial_button_style(false))
            .on_press_maybe(if has_prev {
                Some(MangaMessage::PrevChapter)
            } else {
                None
            });

            let is_on_final_page = self.is_at_end();
            let n_btn = button(
                row![
                    text("Next Ch.").size(12),
                    icons::icon_chevron_right_colored(
                        12.0,
                        if has_next {
                            TEXT_LAVENDER
                        } else {
                            TEXT_FAINT
                        },
                    ),
                ]
                .spacing(4)
                .align_y(alignment::Vertical::Center),
            )
            .padding([6, 10])
            .style(celestial_button_style(is_on_final_page && has_next))
            .on_press_maybe(if has_next {
                Some(MangaMessage::NextChapter)
            } else {
                None
            });

            (Some(p_btn), Some(n_btn))
        } else {
            (None, None)
        };

        let mut controls_row = row![dir_btn, spread_btn, long_strip_btn,]
            .spacing(6)
            .align_y(alignment::Vertical::Center)
            .width(Length::Fill);

        if let Some(pad_btn) = padding_btn {
            controls_row = controls_row.push(pad_btn);
        }

        controls_row = controls_row
            .push(Space::with_width(Length::Fixed(4.0)))
            .push(fit_page_btn)
            .push(fit_width_btn)
            .push(fit_height_btn)
            .push(original_btn)
            .push(auto_crop_btn)
            .push(Space::with_width(Length::Fill));

        if let Some(p) = prev_ch_btn {
            controls_row = controls_row.push(p);
        }
        if let Some(n) = next_ch_btn {
            controls_row = controls_row.push(n);
        }

        container(column![scrubber_row, controls_row,].spacing(10).width(Length::Fill))
            .padding([10, 16])
            .width(Length::Fill)
            .style(celestial_container_style)
            .into()
    }

    /// Render the main MangaReader view.
    pub fn view(&self) -> Element<'_, MangaMessage> {
        let page_area: Element<'_, MangaMessage> = if self.layout == PageLayout::LongStrip {
            if self.total_pages == 0 {
                container(
                    text("No pages available in this volume")
                        .size(18)
                        .color(TEXT_MUTED),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into()
            } else {
                let mut strip = column![]
                    .spacing(self.long_strip_padding)
                    .align_x(alignment::Horizontal::Center)
                    .width(Length::Fill);

                for page_index in 0..self.total_pages {
                    strip = strip.push(self.render_long_strip_page(page_index));
                }

                scrollable(
                    container(strip)
                        .width(Length::Fill)
                        .height(Length::Shrink)
                        .center_x(Length::Fill),
                )
                .on_scroll(MangaMessage::LongStripScrolled)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            }
        } else {
            let pages = self.pages_to_display();
            let any_tiled = pages
                .iter()
                .any(|&p| self.page_data_for(p).is_some_and(|d| !d.tiles.is_empty()));
            let is_scrollable =
                matches!(self.zoom_mode, ZoomMode::FitWidth | ZoomMode::Original) || any_tiled;

            // Main canvas view
            let canvas_content: Element<'_, MangaMessage> = if pages.is_empty() {
                let empty_card = container(
                    text("No pages available in this volume")
                        .size(18)
                        .color(TEXT_MUTED),
                )
                .center_x(Length::Fill);

                if is_scrollable {
                    empty_card.height(Length::Shrink).into()
                } else {
                    empty_card.center_y(Length::Fill).height(Length::Fill).into()
                }
            } else if pages.len() == 1 {
                self.render_page_image(pages[0])
            } else {
                let mut r = row![].spacing(6).align_y(alignment::Vertical::Center);
                for &p in &pages {
                    let item =
                        container(self.render_page_image(p)).width(Length::FillPortion(1));
                    let item = if is_scrollable {
                        item.height(Length::Shrink)
                    } else {
                        item.height(Length::Fill)
                    };
                    r = r.push(item);
                }
                let r = r.width(Length::Fill);
                let r = if is_scrollable {
                    r.height(Length::Shrink)
                } else {
                    r.height(Length::Fill)
                };
                r.into()
            };

            if is_scrollable {
                scrollable(
                    container(canvas_content)
                        .width(Length::Fill)
                        .height(Length::Shrink)
                        .center_x(Length::Fill),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            } else {
                container(canvas_content)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
                    .into()
            }
        };

        // Tapping canvas toggles floating OSD
        let interactive_canvas = mouse_area(page_area).on_press(MangaMessage::ToggleOsd);

        let canvas_container = container(interactive_canvas)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(iced::Background::Color(BG_OBSIDIAN)),
                ..container::Style::default()
            });

        if !self.show_osd {
            return canvas_container.into();
        }

        // Floating OSD layers
        let top_bar = self.render_top_osd();
        let bottom_dock = self.render_bottom_osd();

        let osd_layer = container(
            column![top_bar, Space::with_height(Length::Fill), bottom_dock,]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill);

        stack![canvas_container, osd_layer]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::PageTile;
    use std::sync::Arc;

    fn sample_page(index: usize, is_spread: bool) -> PageData {
        let (w, h) = if is_spread { (2000, 1200) } else { (800, 1200) };
        PageData::new(index, w, h, vec![0x89, 0x50, 0x4E, 0x47])
    }

    #[test]
    fn cached_handles_populated_and_pruned() {
        let mut reader = MangaReader::new(1, 20, 0);
        for idx in 0..=6 {
            let _ = reader.update(MangaMessage::PageLoaded(sample_page(idx, false)));
            assert!(reader.cached_handles.contains_key(&(idx, false)));
        }
        assert_eq!(reader.cached_handles.len(), 7);

        // Jump to page 10 -> retains [6..=16], pruning 0..=5
        let _ = reader.update(MangaMessage::GoToPage(10));
        for idx in 0..=5 {
            assert!(!reader.cached_handles.contains_key(&(idx, false)));
            assert!(reader.page_data_for(idx).is_none());
        }
        assert!(reader.cached_handles.contains_key(&(6, false)));
        assert_eq!(reader.cached_handles.len(), 1);
    }

    #[test]
    fn step_size_backward_respects_wide_spreads() {
        let mut reader = MangaReader::new(1, 10, 0);
        reader.spread_mode = SpreadMode::AutoSpread;

        // Pages: 0 (normal), 1 (normal), 2 (wide spread), 3 (normal), 4 (normal)
        for &(idx, spread) in &[(0, false), (1, false), (2, true), (3, false), (4, false)] {
            let _ = reader.update(MangaMessage::PageLoaded(sample_page(idx, spread)));
        }

        // At page 0 -> 0
        assert_eq!(reader.step_size_backward(), 0);

        // At page 1 -> 1
        let _ = reader.update(MangaMessage::GoToPage(1));
        assert_eq!(reader.step_size_backward(), 1);

        // At page 2 (wide spread; pages 0,1 normal) -> 2
        let _ = reader.update(MangaMessage::GoToPage(2));
        assert_eq!(reader.step_size_backward(), 2);

        // At page 3 (prev1 = page 2 is wide spread) -> 1 (lands cleanly on spread 2)
        let _ = reader.update(MangaMessage::GoToPage(3));
        assert_eq!(reader.step_size_backward(), 1);
        let _ = reader.update(MangaMessage::PrevPage);
        assert_eq!(reader.current_page, 2);

        // At page 4 (prev2 = page 2 is wide spread) -> 1 (steps to 3, then 2)
        let _ = reader.update(MangaMessage::GoToPage(4));
        assert_eq!(reader.step_size_backward(), 1);
        let _ = reader.update(MangaMessage::PrevPage);
        assert_eq!(reader.current_page, 3);
        let _ = reader.update(MangaMessage::PrevPage);
        assert_eq!(reader.current_page, 2);

        // Single mode always steps back by 1
        reader.spread_mode = SpreadMode::Single;
        let _ = reader.update(MangaMessage::GoToPage(4));
        assert_eq!(reader.step_size_backward(), 1);
    }

    #[test]
    fn is_at_end_handles_wide_spread_at_penultimate_page() {
        let mut reader = MangaReader::new(1, 5, 3);
        reader.spread_mode = SpreadMode::AutoSpread;
        let _ = reader.update(MangaMessage::PageLoaded(sample_page(3, true)));
        let _ = reader.update(MangaMessage::PageLoaded(sample_page(4, false)));

        // Page 3 is a wide spread, so page 4 is not shown yet
        assert!(!reader.is_at_end());
        assert_eq!(reader.effective_progress_page(), 3);

        let _ = reader.update(MangaMessage::NextPage);
        assert_eq!(reader.current_page, 4);
        assert!(reader.is_at_end());
        assert_eq!(reader.effective_progress_page(), 4);
    }

    #[test]
    fn effective_progress_page_marks_double_spread_end_complete() {
        let mut reader = MangaReader::new(1, 10, 8);
        let _ = reader.update(MangaMessage::SetLayout(PageLayout::Double));
        let _ = reader.update(MangaMessage::PageLoaded(sample_page(8, false)));
        let _ = reader.update(MangaMessage::PageLoaded(sample_page(9, false)));

        // Displaying pages [9, 8] -> at end even though current_page is 8
        assert!(reader.is_at_end());
        assert_eq!(reader.effective_progress_page(), 9);
    }

    #[test]
    fn long_strip_defaults_fit_width_and_handles_tiled_pages() {
        let mut reader = MangaReader::new(1, 12, 0);
        let _ = reader.update(MangaMessage::ToggleLongStrip);
        assert_eq!(reader.layout, PageLayout::LongStrip);
        assert_eq!(reader.fit_mode, FitMode::FitWidth);
        assert_eq!(reader.zoom_mode, ZoomMode::FitWidth);

        let _ = reader.update(MangaMessage::SetLongStripPadding(16.0));
        assert_eq!(reader.long_strip_padding, 16.0);

        let mut tiled = sample_page(0, false);
        tiled.height = 6000;
        tiled.tiles = vec![
            PageTile {
                width: 800,
                height: 3000,
                raw_bytes: Arc::new(vec![1, 2, 3, 4]),
            },
            PageTile {
                width: 800,
                height: 3000,
                raw_bytes: Arc::new(vec![5, 6, 7, 8]),
            },
        ];
        let _ = reader.update(MangaMessage::PageLoaded(tiled));
        assert_eq!(
            reader.cached_handles.get(&(0, false)).map(|v| v.len()),
            Some(2)
        );
        let _ = reader.view();

        // Toggling LongStrip off restores prior spread_mode
        let _ = reader.update(MangaMessage::ToggleLongStrip);
        assert_eq!(reader.layout, PageLayout::Single);
    }

    #[test]
    fn toggle_auto_crop_invalidates_mismatched_cache() {
        let mut reader = MangaReader::new(1, 5, 0);
        let _ = reader.update(MangaMessage::PageLoaded(sample_page(0, false)));
        assert_eq!(reader.current_pages_data.len(), 1);
        assert!(reader.cached_handles.contains_key(&(0, false)));

        let _ = reader.update(MangaMessage::ToggleAutoCropMargins);
        assert!(reader.auto_crop_margins);
        assert!(reader.current_pages_data.is_empty());
        assert!(!reader.cached_handles.contains_key(&(0, false)));

        let mut cropped_page = sample_page(0, false);
        cropped_page.auto_cropped = true;
        let _ = reader.update(MangaMessage::PageLoaded(cropped_page));
        assert!(reader.cached_handles.contains_key(&(0, true)));

        reader.clear_cached_handles();
        assert!(reader.cached_handles.is_empty());
    }

    #[test]
    fn prefetch_and_near_chapter_end_hooks() {
        let mut reader = MangaReader::new(1, 10, 0);
        assert_eq!(reader.prefetch_page_indices(), vec![1, 2, 3]);
        assert!(!reader.is_near_chapter_end());

        let _ = reader.update(MangaMessage::PageLoaded(sample_page(1, false)));
        assert_eq!(reader.prefetch_page_indices(), vec![2, 3, 4]);

        let _ = reader.update(MangaMessage::GoToPage(7));
        assert!(reader.is_near_chapter_end());
        assert_eq!(reader.prefetch_page_indices(), vec![8, 9]);

        let _ = reader.update(MangaMessage::SetLayout(PageLayout::LongStrip));
        let _ = reader.update(MangaMessage::GoToPage(0));
        // LongStrip visible window is 0..=2, so prefetch starts at 3
        assert_eq!(reader.prefetch_page_indices(), vec![3, 4, 5]);
    }

    #[test]
    fn fit_mode_and_zoom_mode_stay_synchronized() {
        let mut reader = MangaReader::new(1, 5, 0);
        let _ = reader.update(MangaMessage::SetFitMode(FitMode::OriginalSize));
        assert_eq!(reader.fit_mode, FitMode::OriginalSize);
        assert_eq!(reader.zoom_mode, ZoomMode::Original);

        let _ = reader.update(MangaMessage::SetZoom(ZoomMode::FitHeight));
        assert_eq!(reader.zoom_mode, ZoomMode::FitHeight);
        assert_eq!(reader.fit_mode, FitMode::FitHeight);
    }

    #[test]
    fn apply_and_with_settings_update_fields() {
        let mut reader = MangaReader::new(1, 5, 0)
            .with_settings(ReadingDirection::LeftToRight, true);
        assert_eq!(reader.direction, ReadingDirection::LeftToRight);
        assert!(reader.invert_arrow_keys);

        reader.apply_settings(ReadingDirection::RightToLeft, false);
        assert_eq!(reader.direction, ReadingDirection::RightToLeft);
        assert!(!reader.invert_arrow_keys);
    }
}
