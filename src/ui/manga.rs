use iced::alignment;
use iced::border;
use iced::widget::{
    button, column, container, image, mouse_area, row, scrollable, slider, stack, text, Space,
};
use iced::{Color, Element, Length, Shadow, Task, Vector};

use crate::types::{FitMode, PageData, PageLayout, ReadingDirection, SpreadMode, ZoomMode};
use crate::ui::icons;

// ---------------------------------------------------------------------------
// Stable Scroll Container ID
// ---------------------------------------------------------------------------
/// Returns the stable `scrollable::Id` for the Long-Strip vertical scroll container
/// so the application shell can programmatically restore scroll position or apply
/// height-delta adjustments via `scrollable::snap_to` / `scrollable::scroll_by`.
pub fn long_strip_scrollable_id() -> scrollable::Id {
    scrollable::Id::new("solstice_long_strip_scroll")
}

// ---------------------------------------------------------------------------
// Matte Dark Reader Palette & Legacy Celestial Constants
// ---------------------------------------------------------------------------
/// #1B1F22 - Dark matte canvas for distraction-free reading
pub const BG_MATTE_CANVAS: Color = Color::from_rgb(
    0x1B as f32 / 255.0,
    0x1F as f32 / 255.0,
    0x22 as f32 / 255.0,
);
/// #15181B @ 92% - Dark minimal slightly translucent floating panel surface
pub const BG_PANEL_GLASS: Color = Color::from_rgba(
    0x15 as f32 / 255.0,
    0x18 as f32 / 255.0,
    0x1B as f32 / 255.0,
    0.92,
);
/// Elevated subtle button surface inside floating panels
pub const BG_PANEL_BTN: Color = Color::from_rgba(
    0x24 as f32 / 255.0,
    0x29 as f32 / 255.0,
    0x2E as f32 / 255.0,
    0.72,
);
/// High-contrast hover surface for rail/popover buttons
pub const BG_PANEL_HOVER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.14);
/// Pressed surface for rail/popover buttons
pub const BG_PANEL_PRESSED: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.22);
/// Subtle 1px hairline border for floating panels
pub const BORDER_SUBTLE: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.10);
/// High-contrast border on hover/focus
pub const BORDER_HOVER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.28);

// Legacy public constants retained for backwards compatibility
pub const BG_OBSIDIAN: Color = BG_MATTE_CANVAS;
pub const BG_CELESTIAL_GLASS: Color = BG_PANEL_GLASS;
pub const BG_CARD_SURFACE: Color = BG_PANEL_BTN;
pub const BG_CARD_ACTIVE: Color = Color::from_rgba(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
    0.28,
);
pub const BORDER_VIOLET: Color = Color::from_rgba(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
    0.35,
);
pub const BORDER_VIOLET_BRIGHT: Color = Color::from_rgba(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
    0.78,
);
pub const ACCENT_PURPLE: Color = Color::from_rgb(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
);
pub const TEXT_LAVENDER: Color = Color::from_rgb(
    0xE8 as f32 / 255.0,
    0xEA as f32 / 255.0,
    0xED as f32 / 255.0,
);
pub const TEXT_MUTED: Color = Color::from_rgb(
    0x9A as f32 / 255.0,
    0xA1 as f32 / 255.0,
    0xA9 as f32 / 255.0,
);
pub const TEXT_FAINT: Color = Color::from_rgb(
    0x5D as f32 / 255.0,
    0x64 as f32 / 255.0,
    0x6C as f32 / 255.0,
);

// ---------------------------------------------------------------------------
// Floating Panel & Control Style Helpers
// ---------------------------------------------------------------------------
fn floating_panel_style(radius: f32) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(iced::Background::Color(BG_PANEL_GLASS)),
        border: border::Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: radius.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.55),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        },
        text_color: Some(TEXT_LAVENDER),
    }
}

fn rail_icon_button_style(
    is_active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = match status {
            button::Status::Active => (
                if is_active {
                    BG_CARD_ACTIVE
                } else {
                    Color::TRANSPARENT
                },
                if is_active {
                    BORDER_VIOLET_BRIGHT
                } else {
                    Color::TRANSPARENT
                },
            ),
            button::Status::Hovered => (BG_PANEL_HOVER, BORDER_HOVER),
            button::Status::Pressed => (BG_PANEL_PRESSED, Color::WHITE),
            button::Status::Disabled => (Color::TRANSPARENT, Color::TRANSPARENT),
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

fn popover_option_button_style(
    is_active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = match status {
            button::Status::Active => (
                if is_active {
                    BG_CARD_ACTIVE
                } else {
                    BG_PANEL_BTN
                },
                if is_active {
                    BORDER_VIOLET_BRIGHT
                } else {
                    BORDER_SUBTLE
                },
            ),
            button::Status::Hovered => (BG_PANEL_HOVER, BORDER_HOVER),
            button::Status::Pressed => (BG_PANEL_PRESSED, ACCENT_PURPLE),
            button::Status::Disabled => (
                Color::from_rgba8(0x18, 0x1B, 0x1F, 0.45),
                Color::from_rgba(1.0, 1.0, 1.0, 0.04),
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
                radius: 6.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

fn pill_segment_button_style(
    is_active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = match status {
            button::Status::Active => {
                if is_active {
                    BG_CARD_ACTIVE
                } else {
                    Color::TRANSPARENT
                }
            }
            button::Status::Hovered => BG_PANEL_HOVER,
            button::Status::Pressed => BG_PANEL_PRESSED,
            button::Status::Disabled => Color::TRANSPARENT,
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
                color: if is_active {
                    BORDER_VIOLET_BRIGHT
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: 14.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

fn chapter_row_button_style(
    is_current: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = match status {
            button::Status::Active => (
                if is_current {
                    BG_CARD_ACTIVE
                } else {
                    Color::TRANSPARENT
                },
                if is_current {
                    BORDER_VIOLET_BRIGHT
                } else {
                    Color::TRANSPARENT
                },
            ),
            button::Status::Hovered => (BG_PANEL_HOVER, BORDER_HOVER),
            button::Status::Pressed => (BG_PANEL_PRESSED, ACCENT_PURPLE),
            button::Status::Disabled => (Color::TRANSPARENT, Color::TRANSPARENT),
        };

        button::Style {
            background: Some(iced::Background::Color(bg)),
            text_color: if is_current { Color::WHITE } else { TEXT_LAVENDER },
            border: border::Border {
                color: border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// Manga Reader State & Messages
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderPopover {
    ChapterList,
    Settings,
    Shortcuts,
}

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
    pub zoom_scale: f32,
    pub long_strip_padding: f32,
    pub auto_crop_margins: bool,
    long_strip_scroll_ratio: f32,
    pub show_osd: bool,
    pub active_popover: Option<ReaderPopover>,
    pub current_pages_data: Vec<PageData>,
    cached_handles: std::collections::HashMap<(usize, bool), Vec<image::Handle>>,
    page_dimensions: std::collections::HashMap<usize, (u32, u32)>,
    pub failed_pages: std::collections::HashMap<usize, String>,
    pub chapter_info: Option<StreamChapterInfo>,
    pub local_chapter_info: Option<LocalChapterInfo>,
    pub is_fullscreen: bool,
    // Long-Strip scroll restoration & jump-prevention state
    pending_scroll_restore_page: Option<usize>,
    suppress_initial_zero_scroll: bool,
    viewport_width: f32,
    pending_scroll_delta_y: f32,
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
    SetZoomScale(f32),
    ResetZoomScale,
    SetLongStripPadding(f32),
    ToggleAutoCropMargins,
    LongStripScrolled(scrollable::Viewport),
    ToggleOsd,
    ToggleFullscreen,
    TogglePopover(ReaderPopover),
    ClosePopover,
    NextChapter,
    PrevChapter,
    JumpToChapter(usize),
    BackToLibrary,
    PageLoaded(PageData),
    PageFailed { page_index: usize, error: String },
    RetryPage(usize),
}

impl MangaReader {
    const CACHE_WINDOW_BEHIND: usize = 4;
    const CACHE_WINDOW_AHEAD: usize = 6;
    const DEFAULT_VIEWPORT_WIDTH: f32 = 900.0;
    const DEFAULT_ASPECT_RATIO: f32 = 1.45;

    /// Returns the stable `scrollable::Id` for the Long-Strip scroll container.
    pub fn long_strip_scrollable_id() -> scrollable::Id {
        long_strip_scrollable_id()
    }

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
            direction: ReadingDirection::RightToLeft, // RTL default for manga
            invert_arrow_keys: false,
            fit_mode: FitMode::FitPage,
            zoom_mode: ZoomMode::FitPage,
            zoom_scale: 1.0,
            long_strip_padding: 0.0,
            auto_crop_margins: false,
            long_strip_scroll_ratio: initial_scroll_ratio,
            show_osd: true,
            active_popover: None,
            current_pages_data: Vec::new(),
            cached_handles: std::collections::HashMap::new(),
            page_dimensions: std::collections::HashMap::new(),
            failed_pages: std::collections::HashMap::new(),
            chapter_info: None,
            local_chapter_info: None,
            is_fullscreen: false,
            pending_scroll_restore_page: (safe_current_page > 0).then_some(safe_current_page),
            suppress_initial_zero_scroll: safe_current_page > 0,
            viewport_width: Self::DEFAULT_VIEWPORT_WIDTH,
            pending_scroll_delta_y: 0.0,
        }
    }

    /// Returns `true` when it is safe for the application shell to persist
    /// reading progress to SQLite (i.e. not awaiting an initial Long-Strip scroll restore).
    pub fn can_persist_progress(&self) -> bool {
        self.pending_scroll_restore_page.is_none()
    }

    /// Consumes any pending Long-Strip scroll restoration target and returns the
    /// target relative Y offset (`0.0..=1.0`) suitable for `scrollable::snap_to`,
    /// while keeping `suppress_initial_zero_scroll` armed until the scroll settles.
    pub fn take_pending_scroll_restore(&mut self) -> Option<f32> {
        let target_page = self.pending_scroll_restore_page.take()?;
        self.suppress_initial_zero_scroll = target_page > 0;
        if self.total_pages <= 1 {
            return Some(0.0);
        }

        let ref_w = self.viewport_width.max(320.0);
        let mut y_before = 0.0_f32;
        let mut total_h = 0.0_f32;
        for idx in 0..self.total_pages {
            let h = self.estimated_page_height(idx, ref_w);
            if idx < target_page {
                y_before += h + self.long_strip_padding;
            }
            total_h += h;
            if idx + 1 < self.total_pages {
                total_h += self.long_strip_padding;
            }
        }

        let relative = if total_h > 1.0 {
            (y_before / total_h).clamp(0.0, 1.0)
        } else {
            (target_page as f32 / (self.total_pages - 1) as f32).clamp(0.0, 1.0)
        };
        Some(relative)
    }

    /// Returns the estimated absolute pixel Y offset for the start of `target_page`
    /// in Long-Strip mode (useful if the shell uses `scrollable::scroll_to` with `AbsoluteOffset`).
    pub fn estimated_page_offset_y(&self, target_page: usize) -> f32 {
        if self.total_pages == 0 {
            return 0.0;
        }
        let clamped = target_page.min(self.total_pages - 1);
        let ref_w = self.viewport_width.max(320.0);
        let mut y = 0.0_f32;
        for idx in 0..clamped {
            y += self.estimated_page_height(idx, ref_w) + self.long_strip_padding;
        }
        y
    }

    /// Consumes any accumulated height delta (in pixels) caused by pages above
    /// `current_page` finishing decoding in Long-Strip mode, so the shell can
    /// smoothly compensate via `scrollable::scroll_by` without jumping.
    pub fn take_pending_scroll_delta_y(&mut self) -> Option<f32> {
        if self.pending_scroll_delta_y.abs() > 0.5 {
            let delta = self.pending_scroll_delta_y;
            self.pending_scroll_delta_y = 0.0;
            Some(delta)
        } else {
            self.pending_scroll_delta_y = 0.0;
            None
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
        self.failed_pages.clear();
    }

    fn set_layout_internal(&mut self, layout: PageLayout, default_fit_on_long_strip: bool) {
        self.layout = layout;
        self.pending_scroll_delta_y = 0.0;
        match layout {
            PageLayout::Single => {
                self.spread_mode = SpreadMode::Single;
                self.pending_scroll_restore_page = None;
                self.suppress_initial_zero_scroll = false;
            }
            PageLayout::Double => {
                self.spread_mode = SpreadMode::Double;
                self.pending_scroll_restore_page = None;
                self.suppress_initial_zero_scroll = false;
            }
            PageLayout::AutoSpread => {
                self.spread_mode = SpreadMode::AutoSpread;
                self.pending_scroll_restore_page = None;
                self.suppress_initial_zero_scroll = false;
            }
            PageLayout::LongStrip => {
                if default_fit_on_long_strip {
                    self.fit_mode = FitMode::FitWidth;
                    self.zoom_mode = ZoomMode::FitWidth;
                }
                if self.current_page > 0 {
                    self.pending_scroll_restore_page = Some(self.current_page);
                    self.suppress_initial_zero_scroll = true;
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
        self.failed_pages.clear();
        self.cached_handles
            .retain(|&(_, cropped), _| cropped == target_crop);
    }

    /// Update manga reader state given a MangaMessage.
    pub fn update(&mut self, message: MangaMessage) -> Task<MangaMessage> {
        match message {
            MangaMessage::NextPage => {
                let step = self.step_size_forward();
                if self.total_pages > 0 {
                    let next = (self.current_page + step).min(self.total_pages - 1);
                    let changed = next != self.current_page;
                    self.current_page = next;
                    self.pending_scroll_delta_y = 0.0;
                    if self.layout == PageLayout::LongStrip && changed {
                        self.pending_scroll_restore_page = Some(self.current_page);
                        self.suppress_initial_zero_scroll = self.current_page > 0;
                    } else {
                        self.pending_scroll_restore_page = None;
                        self.suppress_initial_zero_scroll = false;
                    }
                    self.sync_scroll_ratio_from_page();
                    self.prune_cached_pages();
                }
            }
            MangaMessage::PrevPage => {
                let step = self.step_size_backward();
                let prev = self.current_page.saturating_sub(step);
                let changed = prev != self.current_page;
                self.current_page = prev;
                self.pending_scroll_delta_y = 0.0;
                if self.layout == PageLayout::LongStrip && changed {
                    self.pending_scroll_restore_page = Some(self.current_page);
                    self.suppress_initial_zero_scroll = self.current_page > 0;
                } else {
                    self.pending_scroll_restore_page = None;
                    self.suppress_initial_zero_scroll = false;
                }
                self.sync_scroll_ratio_from_page();
                self.prune_cached_pages();
            }
            MangaMessage::GoToPage(target) => {
                if self.total_pages > 0 {
                    self.current_page = target.min(self.total_pages - 1);
                    self.pending_scroll_delta_y = 0.0;
                    if self.layout == PageLayout::LongStrip {
                        self.pending_scroll_restore_page = Some(self.current_page);
                        self.suppress_initial_zero_scroll = self.current_page > 0;
                    } else {
                        self.pending_scroll_restore_page = None;
                        self.suppress_initial_zero_scroll = false;
                    }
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
                self.set_layout_internal(PageLayout::from(next_spread), false);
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
            MangaMessage::SetZoomScale(scale) => {
                self.zoom_scale = scale.clamp(0.5, 3.0);
            }
            MangaMessage::ResetZoomScale => {
                self.zoom_scale = 1.0;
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
                if !self.show_osd {
                    self.active_popover = None;
                }
            }
            MangaMessage::ToggleFullscreen => {
                self.is_fullscreen = !self.is_fullscreen;
            }
            MangaMessage::TogglePopover(popover) => {
                if self.active_popover == Some(popover) {
                    self.active_popover = None;
                } else {
                    self.active_popover = Some(popover);
                    self.show_osd = true;
                }
            }
            MangaMessage::ClosePopover => {
                self.active_popover = None;
            }
            MangaMessage::NextChapter
            | MangaMessage::PrevChapter
            | MangaMessage::JumpToChapter(_) => {
                self.active_popover = None;
                // Actual chapter navigation handled by application container/router
            }
            MangaMessage::BackToLibrary => {
                self.active_popover = None;
                // Handled by application container/router
            }
            MangaMessage::PageLoaded(page) => {
                let effective_height = if !page.tiles.is_empty() {
                    let tile_sum: u32 = page.tiles.iter().map(|t| t.height).sum();
                    page.height.max(tile_sum)
                } else {
                    page.height
                };

                let prior_estimated_h =
                    self.estimated_page_height(page.page_index, self.viewport_width);

                if page.width > 0 && effective_height > 0 {
                    self.page_dimensions
                        .insert(page.page_index, (page.width, effective_height));
                }

                if self.layout == PageLayout::LongStrip && page.page_index < self.current_page {
                    let actual_h =
                        self.estimated_page_height(page.page_index, self.viewport_width);
                    let delta = actual_h - prior_estimated_h;
                    if delta.abs() > 0.5 {
                        self.pending_scroll_delta_y += delta;
                    }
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

                self.failed_pages.remove(&page.page_index);
                self.current_pages_data
                    .retain(|p| p.page_index != page.page_index);
                self.current_pages_data.push(page);
                self.current_pages_data.sort_by_key(|p| p.page_index);
                self.prune_cached_pages();
            }
            MangaMessage::PageFailed { page_index, error } => {
                self.failed_pages.insert(page_index, error);
            }
            MangaMessage::RetryPage(page_index) => {
                self.failed_pages.remove(&page_index);
            }
        }
        Task::none()
    }

    fn handle_long_strip_scroll(&mut self, viewport: scrollable::Viewport) {
        let bounds = viewport.bounds();
        let content = viewport.content_bounds();
        let abs_y = viewport.absolute_offset().y.max(0.0);
        self.handle_long_strip_scroll_values(abs_y, bounds.width, bounds.height, content.height);
    }

    /// Core Long-Strip scroll tracking logic, factored out for direct unit testing.
    fn handle_long_strip_scroll_values(
        &mut self,
        abs_y: f32,
        bounds_width: f32,
        bounds_height: f32,
        content_height: f32,
    ) {
        if bounds_width > 100.0 {
            self.viewport_width = bounds_width;
        }

        if self.total_pages == 0 {
            self.long_strip_scroll_ratio = 0.0;
            return;
        }

        // Guard against initial mount/layout zero-scroll events overwriting a restored page.
        if self.pending_scroll_restore_page.is_some()
            || (self.suppress_initial_zero_scroll && abs_y <= 1.0)
        {
            return;
        }
        if self.suppress_initial_zero_scroll && abs_y > 1.0 {
            self.suppress_initial_zero_scroll = false;
        }

        let max_scroll = (content_height - bounds_height).max(0.0);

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
            let ref_width = self.viewport_width.max(320.0);
            let mut total_est = 0.0_f32;
            for idx in 0..self.total_pages {
                total_est += self.estimated_page_height(idx, ref_width);
                if idx + 1 < self.total_pages {
                    total_est += self.long_strip_padding;
                }
            }

            let scale = if total_est > 1.0 && content_height > 1.0 {
                content_height / total_est
            } else {
                1.0
            };

            let focal_y = abs_y + bounds_height * 0.35;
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

    fn average_known_aspect_ratio(&self) -> f32 {
        let mut sum = 0.0_f32;
        let mut count = 0usize;
        for &(w, h) in self.page_dimensions.values() {
            if w > 0 && h > 0 {
                sum += (h as f32 / w as f32).clamp(0.4, 8.0);
                count += 1;
            }
        }
        if count > 0 {
            sum / count as f32
        } else {
            Self::DEFAULT_ASPECT_RATIO
        }
    }

    fn estimated_page_height(&self, page_index: usize, reference_width: f32) -> f32 {
        let display_w = (reference_width.max(320.0) * self.zoom_scale).max(200.0);
        if let Some(&(w, h)) = self.page_dimensions.get(&page_index) {
            if w > 0 && h > 0 {
                return match self.zoom_mode {
                    ZoomMode::Original => (h as f32 * self.zoom_scale).max(120.0),
                    ZoomMode::FitHeight => ((h as f32).min(900.0) * self.zoom_scale).max(120.0),
                    ZoomMode::FitWidth | ZoomMode::FitPage => {
                        let target_w = if (self.zoom_scale - 1.0).abs() > 0.01 {
                            display_w
                        } else {
                            display_w.min(w as f32).max(200.0)
                        };
                        ((h as f32) * (target_w / w as f32)).max(120.0)
                    }
                };
            }
        }
        let aspect = self.average_known_aspect_ratio();
        (display_w * aspect).max(200.0)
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

                    // In RTL double spread: right side is current_page, left side is current_page + 1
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
        self.failed_pages
            .retain(|&idx, _| idx >= min_idx && idx <= max_idx);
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
        let zoomed = (self.zoom_scale - 1.0).abs() > 0.01;

        if !data.tiles.is_empty() && handles.len() == data.tiles.len() {
            let mut tile_col = column![]
                .spacing(0)
                .align_x(alignment::Horizontal::Center)
                .width(Length::Fill);

            for (tile, handle) in data.tiles.iter().zip(handles) {
                let tile_img: Element<'a, MangaMessage> = match self.zoom_mode {
                    ZoomMode::Original => image(handle)
                        .content_fit(iced::ContentFit::Contain)
                        .width(Length::Fixed((tile.width as f32 * self.zoom_scale).max(1.0)))
                        .height(Length::Fixed((tile.height as f32 * self.zoom_scale).max(1.0)))
                        .into(),
                    ZoomMode::FitWidth | ZoomMode::FitPage | ZoomMode::FitHeight => {
                        if zoomed {
                            let target_w = (self.viewport_width * self.zoom_scale).max(200.0);
                            image(handle)
                                .content_fit(iced::ContentFit::Contain)
                                .width(Length::Fixed(target_w))
                                .into()
                        } else {
                            image(handle)
                                .content_fit(iced::ContentFit::ScaleDown)
                                .width(Length::Fill)
                                .into()
                        }
                    }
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
                ZoomMode::FitWidth | ZoomMode::FitPage => {
                    if zoomed {
                        let target_w = (self.viewport_width * self.zoom_scale).max(200.0);
                        img.content_fit(iced::ContentFit::Contain)
                            .width(Length::Fixed(target_w))
                            .into()
                    } else {
                        img.content_fit(iced::ContentFit::ScaleDown)
                            .width(Length::Fill)
                            .into()
                    }
                }
                ZoomMode::FitHeight => img
                    .content_fit(iced::ContentFit::Contain)
                    .height(Length::Fixed(
                        ((data.height as f32).clamp(200.0, 900.0) * self.zoom_scale).max(160.0),
                    ))
                    .width(Length::Shrink)
                    .into(),
                ZoomMode::Original => img
                    .content_fit(iced::ContentFit::Contain)
                    .width(Length::Fixed((data.width as f32 * self.zoom_scale).max(1.0)))
                    .height(Length::Fixed((data.height as f32 * self.zoom_scale).max(1.0)))
                    .into(),
            }
        } else {
            match self.zoom_mode {
                ZoomMode::FitPage => {
                    if zoomed {
                        let target_w = (self.viewport_width * self.zoom_scale).max(200.0);
                        img.content_fit(iced::ContentFit::Contain)
                            .width(Length::Fixed(target_w))
                            .into()
                    } else {
                        img.content_fit(iced::ContentFit::Contain)
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .into()
                    }
                }
                ZoomMode::FitWidth => {
                    if zoomed {
                        let target_w = (self.viewport_width * self.zoom_scale).max(200.0);
                        img.content_fit(iced::ContentFit::Contain)
                            .width(Length::Fixed(target_w))
                            .into()
                    } else {
                        img.content_fit(iced::ContentFit::ScaleDown)
                            .width(Length::Fill)
                            .into()
                    }
                }
                ZoomMode::FitHeight => {
                    if zoomed {
                        img.content_fit(iced::ContentFit::Contain)
                            .height(Length::Fixed(
                                ((data.height as f32).clamp(200.0, 900.0) * self.zoom_scale)
                                    .max(160.0),
                            ))
                            .width(Length::Shrink)
                            .into()
                    } else {
                        img.content_fit(iced::ContentFit::Contain)
                            .height(Length::Fill)
                            .width(Length::Shrink)
                            .into()
                    }
                }
                ZoomMode::Original => img
                    .content_fit(iced::ContentFit::Contain)
                    .width(Length::Fixed((data.width as f32 * self.zoom_scale).max(1.0)))
                    .height(Length::Fixed((data.height as f32 * self.zoom_scale).max(1.0)))
                    .into(),
            }
        }
    }

    /// Renders the inline error + retry body for a page that failed to load.
    fn render_page_error_content<'a>(
        &self,
        page_index: usize,
        err: &'a str,
    ) -> Element<'a, MangaMessage> {
        let retry_btn = button(text("Retry").size(12).color(Color::WHITE))
            .padding([6, 16])
            .style(popover_option_button_style(true))
            .on_press(MangaMessage::RetryPage(page_index));

        column![
            icons::icon_info_colored(24.0, Color::from_rgb8(0xFC, 0xA5, 0xA5)),
            text(format!("Failed to load Page {}", page_index + 1))
                .size(15)
                .color(TEXT_LAVENDER),
            text(err).size(12).color(TEXT_MUTED),
            retry_btn,
        ]
        .spacing(10)
        .align_x(alignment::Horizontal::Center)
        .into()
    }

    /// Render a single page image or matte dark placeholder (paged/spread modes).
    fn render_page_image(&self, page_index: usize) -> Element<'_, MangaMessage> {
        let zoomed = self.zoom_scale > 1.01;
        let is_scrollable =
            matches!(self.zoom_mode, ZoomMode::FitWidth | ZoomMode::Original) || zoomed;

        if let Some(data) = self.page_data_for(page_index) {
            let img_widget = self.render_loaded_page_widget(data, false);
            let is_tiled = !data.tiles.is_empty();

            let c = container(img_widget).center_x(Length::Fill);
            if is_scrollable || is_tiled {
                c.height(Length::Shrink).into()
            } else {
                c.center_y(Length::Fill).height(Length::Fill).into()
            }
        } else if let Some(err) = self.failed_pages.get(&page_index) {
            let card = container(self.render_page_error_content(page_index, err.as_str()))
                .padding(28)
                .center_x(Length::Fill)
                .style(floating_panel_style(10.0));

            if is_scrollable {
                card.height(Length::Shrink).into()
            } else {
                card.center_y(Length::Fill).height(Length::Fill).into()
            }
        } else {
            let card = container(
                column![
                    icons::icon_refresh_colored(26.0, TEXT_MUTED),
                    text(format!("Loading Page {}...", page_index + 1))
                        .size(15)
                        .color(TEXT_LAVENDER),
                    text("Decoding page frame...")
                        .size(12)
                        .color(TEXT_MUTED),
                ]
                .spacing(8)
                .align_x(alignment::Horizontal::Center),
            )
            .padding(28)
            .center_x(Length::Fill)
            .style(floating_panel_style(10.0));

            if is_scrollable {
                card.height(Length::Shrink).into()
            } else {
                card.center_y(Length::Fill).height(Length::Fill).into()
            }
        }
    }

    /// Render a single slot in LongStrip vertical scroll mode.
    /// Pages inside the virtualized cache window render GPU textures (or a loading card);
    /// distant pages render lightweight height-preserving placeholders scaled by aspect ratio.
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
                .estimated_page_height(page_index, self.viewport_width)
                .clamp(200.0, 12000.0);

            if let Some(err) = self.failed_pages.get(&page_index) {
                return container(self.render_page_error_content(page_index, err.as_str()))
                    .width(Length::Fill)
                    .height(Length::Fixed(placeholder_h))
                    .center_x(Length::Fill)
                    .center_y(Length::Fixed(placeholder_h))
                    .style(|_theme| container::Style {
                        background: Some(iced::Background::Color(Color::from_rgba8(
                            0x16, 0x1A, 0x1D, 0.55,
                        ))),
                        ..container::Style::default()
                    })
                    .into();
            }

            return container(
                column![
                    icons::icon_refresh_colored(22.0, TEXT_MUTED),
                    text(format!("Loading Page {}...", page_index + 1))
                        .size(13)
                        .color(TEXT_MUTED),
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
                    0x16, 0x1A, 0x1D, 0.55,
                ))),
                ..container::Style::default()
            })
            .into();
        }

        // Distant page outside virtualized window: lightweight height-preserving spacer
        let placeholder_h = self
            .estimated_page_height(page_index, self.viewport_width)
            .clamp(200.0, 12000.0);
        container(Space::new(Length::Fill, Length::Fixed(placeholder_h)))
            .width(Length::Fill)
            .height(Length::Fixed(placeholder_h))
            .style(|_theme| container::Style {
                background: Some(iced::Background::Color(BG_MATTE_CANVAS)),
                ..container::Style::default()
            })
            .into()
    }

    /// Top-right floating chapter pill: `<  Ch. X / Y  >` (or `<  Single Volume  >`).
    fn render_top_right_chapter_pill(&self) -> Element<'_, MangaMessage> {
        let has_prev = self.has_prev_chapter();
        let has_next = self.has_next_chapter();

        let chapter_label = if let Some(ref info) = self.chapter_info {
            let total = info.all_chapters.len().max(1);
            format!("Ch. {} / {}", info.chapter_index + 1, total)
        } else if let Some(ref local) = self.local_chapter_info {
            let total = local.all_chapters.len().max(1);
            format!("Ch. {} / {}", local.chapter_index + 1, total)
        } else {
            "Single Volume".to_string()
        };

        let prev_btn = button(icons::icon_chevron_left_colored(
            14.0,
            if has_prev { TEXT_LAVENDER } else { TEXT_FAINT },
        ))
        .padding([5, 7])
        .style(pill_segment_button_style(false))
        .on_press_maybe(has_prev.then_some(MangaMessage::PrevChapter));

        let is_chapters_open = self.active_popover == Some(ReaderPopover::ChapterList);
        let label_btn = button(
            text(chapter_label)
                .size(12)
                .color(if is_chapters_open {
                    Color::WHITE
                } else {
                    TEXT_LAVENDER
                }),
        )
        .padding([5, 10])
        .style(pill_segment_button_style(is_chapters_open))
        .on_press(MangaMessage::TogglePopover(ReaderPopover::ChapterList));

        let next_btn = button(icons::icon_chevron_right_colored(
            14.0,
            if has_next { TEXT_LAVENDER } else { TEXT_FAINT },
        ))
        .padding([5, 7])
        .style(pill_segment_button_style(false))
        .on_press_maybe(has_next.then_some(MangaMessage::NextChapter));

        container(
            row![prev_btn, label_btn, next_btn]
                .spacing(2)
                .align_y(alignment::Vertical::Center),
        )
        .padding([3, 5])
        .style(floating_panel_style(18.0))
        .into()
    }

    /// Right-edge vertical floating action rail (~42px wide) with 6 monochrome SVG icons.
    fn render_right_action_rail(&self) -> Element<'_, MangaMessage> {
        let next_layout = match self.layout {
            PageLayout::Single => PageLayout::Double,
            PageLayout::Double | PageLayout::AutoSpread => PageLayout::LongStrip,
            PageLayout::LongStrip => PageLayout::Single,
        };

        let home_btn = button(
            container(icons::icon_home_colored(16.0, TEXT_LAVENDER))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(false))
        .on_press(MangaMessage::BackToLibrary);

        let layout_active = self.layout != PageLayout::Single;
        let layout_btn = button(
            container(icons::icon_book_colored(
                16.0,
                if layout_active {
                    Color::WHITE
                } else {
                    TEXT_LAVENDER
                },
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(layout_active))
        .on_press(MangaMessage::SetLayout(next_layout));

        let chapters_open = self.active_popover == Some(ReaderPopover::ChapterList);
        let chapters_btn = button(
            container(icons::icon_library_colored(
                16.0,
                if chapters_open {
                    Color::WHITE
                } else {
                    TEXT_LAVENDER
                },
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(chapters_open))
        .on_press(MangaMessage::TogglePopover(ReaderPopover::ChapterList));

        let fs_icon = if self.is_fullscreen {
            icons::icon_minimize_colored(16.0, Color::WHITE)
        } else {
            icons::icon_maximize_colored(16.0, TEXT_LAVENDER)
        };
        let fs_btn = button(
            container(fs_icon)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(self.is_fullscreen))
        .on_press(MangaMessage::ToggleFullscreen);

        let settings_open = self.active_popover == Some(ReaderPopover::Settings);
        let settings_btn = button(
            container(icons::icon_sliders_colored(
                16.0,
                if settings_open {
                    Color::WHITE
                } else {
                    TEXT_LAVENDER
                },
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(settings_open))
        .on_press(MangaMessage::TogglePopover(ReaderPopover::Settings));

        let shortcuts_open = self.active_popover == Some(ReaderPopover::Shortcuts);
        let shortcuts_btn = button(
            container(icons::icon_info_colored(
                16.0,
                if shortcuts_open {
                    Color::WHITE
                } else {
                    TEXT_LAVENDER
                },
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(shortcuts_open))
        .on_press(MangaMessage::TogglePopover(ReaderPopover::Shortcuts));

        container(
            column![
                home_btn,
                layout_btn,
                chapters_btn,
                fs_btn,
                settings_btn,
                shortcuts_btn,
            ]
            .spacing(4)
            .align_x(alignment::Horizontal::Center),
        )
        .width(Length::Fixed(42.0))
        .padding(4)
        .style(floating_panel_style(12.0))
        .into()
    }

    /// Floating popover card anchored to the left of the right-edge action rail.
    fn render_active_popover(&self, popover: ReaderPopover) -> Element<'_, MangaMessage> {
        match popover {
            ReaderPopover::ChapterList => self.render_chapter_list_popover(),
            ReaderPopover::Settings => self.render_settings_popover(),
            ReaderPopover::Shortcuts => self.render_shortcuts_popover(),
        }
    }

    fn render_popover_header<'a>(&self, title: &'a str) -> Element<'a, MangaMessage> {
        let close_btn = button(icons::icon_x_colored(13.0, TEXT_MUTED))
            .padding([4, 6])
            .style(rail_icon_button_style(false))
            .on_press(MangaMessage::ClosePopover);

        row![
            text(title).size(13).color(Color::WHITE),
            Space::with_width(Length::Fill),
            close_btn,
        ]
        .align_y(alignment::Vertical::Center)
        .width(Length::Fill)
        .into()
    }

    fn render_chapter_list_popover(&self) -> Element<'_, MangaMessage> {
        let header = self.render_popover_header("Chapters");

        let body: Element<'_, MangaMessage> = if let Some(ref info) = self.chapter_info {
            if info.all_chapters.is_empty() {
                text("No chapters available").size(12).color(TEXT_MUTED).into()
            } else {
                let mut list = column![].spacing(4).width(Length::Fill);
                for (idx, ch) in info.all_chapters.iter().enumerate() {
                    let is_current = idx == info.chapter_index;
                    let label = if ch.title.trim().is_empty() {
                        format!("Chapter {}", ch.chapter_number)
                    } else {
                        format!("Ch. {} — {}", ch.chapter_number, ch.title)
                    };
                    let mut row_content = row![text(label).size(12).color(if is_current {
                        Color::WHITE
                    } else {
                        TEXT_LAVENDER
                    })]
                    .spacing(6)
                    .align_y(alignment::Vertical::Center)
                    .width(Length::Fill);
                    if is_current {
                        row_content = row_content
                            .push(Space::with_width(Length::Fill))
                            .push(icons::icon_check_colored(12.0, ACCENT_PURPLE));
                    }
                    list = list.push(
                        button(row_content)
                            .width(Length::Fill)
                            .padding([7, 10])
                            .style(chapter_row_button_style(is_current))
                            .on_press(MangaMessage::JumpToChapter(idx)),
                    );
                }
                scrollable(list)
                    .height(Length::Fixed(300.0))
                    .width(Length::Fill)
                    .into()
            }
        } else if let Some(ref local) = self.local_chapter_info {
            if local.all_chapters.is_empty() {
                text("No chapters available").size(12).color(TEXT_MUTED).into()
            } else {
                let mut list = column![].spacing(4).width(Length::Fill);
                for (idx, ch) in local.all_chapters.iter().enumerate() {
                    let is_current = idx == local.chapter_index;
                    let label = if ch.title.trim().is_empty() {
                        format!("Chapter {}", ch.chapter_number)
                    } else {
                        ch.title.clone()
                    };
                    let mut row_content = row![text(label).size(12).color(if is_current {
                        Color::WHITE
                    } else {
                        TEXT_LAVENDER
                    })]
                    .spacing(6)
                    .align_y(alignment::Vertical::Center)
                    .width(Length::Fill);
                    if is_current {
                        row_content = row_content
                            .push(Space::with_width(Length::Fill))
                            .push(icons::icon_check_colored(12.0, ACCENT_PURPLE));
                    }
                    list = list.push(
                        button(row_content)
                            .width(Length::Fill)
                            .padding([7, 10])
                            .style(chapter_row_button_style(is_current))
                            .on_press(MangaMessage::JumpToChapter(idx)),
                    );
                }
                scrollable(list)
                    .height(Length::Fixed(300.0))
                    .width(Length::Fill)
                    .into()
            }
        } else {
            text("Single volume — no chapter list")
                .size(12)
                .color(TEXT_MUTED)
                .into()
        };

        container(column![header, body].spacing(10).width(Length::Fill))
            .width(Length::Fixed(272.0))
            .padding(14)
            .style(floating_panel_style(12.0))
            .into()
    }

    fn render_settings_popover(&self) -> Element<'_, MangaMessage> {
        let header = self.render_popover_header("Reader Settings");

        // Layout: [Single | Double | Long-Strip]
        let layout_row = row![
            button(text("Single").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(
                    self.layout == PageLayout::Single
                ))
                .on_press(MangaMessage::SetLayout(PageLayout::Single)),
            button(text("Double").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(matches!(
                    self.layout,
                    PageLayout::Double | PageLayout::AutoSpread
                )))
                .on_press(MangaMessage::SetLayout(PageLayout::Double)),
            button(text("Long-Strip").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(
                    self.layout == PageLayout::LongStrip
                ))
                .on_press(MangaMessage::SetLayout(PageLayout::LongStrip)),
        ]
        .spacing(6)
        .width(Length::Fill);

        // Fit Mode: [Fit Width | Fit Height | Fit Page | Original]
        let fit_row_1 = row![
            button(text("Fit Width").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(
                    self.fit_mode == FitMode::FitWidth
                ))
                .on_press(MangaMessage::SetFitMode(FitMode::FitWidth)),
            button(text("Fit Height").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(
                    self.fit_mode == FitMode::FitHeight
                ))
                .on_press(MangaMessage::SetFitMode(FitMode::FitHeight)),
        ]
        .spacing(6)
        .width(Length::Fill);

        let fit_row_2 = row![
            button(text("Fit Page").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(
                    self.fit_mode == FitMode::FitPage
                ))
                .on_press(MangaMessage::SetFitMode(FitMode::FitPage)),
            button(text("Original").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(
                    self.fit_mode == FitMode::OriginalSize
                ))
                .on_press(MangaMessage::SetFitMode(FitMode::OriginalSize)),
        ]
        .spacing(6)
        .width(Length::Fill);

        // Direction: [RTL | LTR]
        let is_rtl = self.direction == ReadingDirection::RightToLeft;
        let dir_row = row![
            button(
                row![
                    icons::icon_arrow_left_right_colored(12.0, TEXT_LAVENDER),
                    text("RTL").size(11),
                ]
                .spacing(5)
                .align_y(alignment::Vertical::Center),
            )
            .width(Length::FillPortion(1))
            .padding([6, 8])
            .style(popover_option_button_style(is_rtl))
            .on_press_maybe((!is_rtl).then_some(MangaMessage::ToggleDirection)),
            button(
                row![
                    icons::icon_arrow_left_right_colored(12.0, TEXT_LAVENDER),
                    text("LTR").size(11),
                ]
                .spacing(5)
                .align_y(alignment::Vertical::Center),
            )
            .width(Length::FillPortion(1))
            .padding([6, 8])
            .style(popover_option_button_style(!is_rtl))
            .on_press_maybe(is_rtl.then_some(MangaMessage::ToggleDirection)),
        ]
        .spacing(6)
        .width(Length::Fill);

        // Auto-Margin Crop toggle
        let crop_row = row![
            text("Auto-Margin Crop").size(12).color(TEXT_LAVENDER),
            Space::with_width(Length::Fill),
            button(text(if self.auto_crop_margins { "On" } else { "Off" }).size(11))
                .padding([5, 12])
                .style(popover_option_button_style(self.auto_crop_margins))
                .on_press(MangaMessage::ToggleAutoCropMargins),
        ]
        .align_y(alignment::Vertical::Center)
        .width(Length::Fill);

        // Long-Strip Padding: [0px | 8px | 16px]
        let pad_row = row![
            button(text("0px").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(self.long_strip_padding < 4.0))
                .on_press(MangaMessage::SetLongStripPadding(0.0)),
            button(text("8px").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(
                    (self.long_strip_padding - 8.0).abs() < 4.0
                ))
                .on_press(MangaMessage::SetLongStripPadding(8.0)),
            button(text("16px").size(11))
                .width(Length::FillPortion(1))
                .padding([6, 6])
                .style(popover_option_button_style(self.long_strip_padding >= 12.0))
                .on_press(MangaMessage::SetLongStripPadding(16.0)),
        ]
        .spacing(6)
        .width(Length::Fill);

        // Zoom slider 50% - 300% + Reset
        let zoom_pct = (self.zoom_scale * 100.0).round() as u32;
        let zoom_header = row![
            text(format!("Zoom: {}%", zoom_pct))
                .size(12)
                .color(TEXT_LAVENDER),
            Space::with_width(Length::Fill),
            button(text("Reset").size(11))
                .padding([4, 8])
                .style(popover_option_button_style(false))
                .on_press(MangaMessage::ResetZoomScale),
        ]
        .align_y(alignment::Vertical::Center)
        .width(Length::Fill);

        let zoom_slider = slider(0.5..=3.0, self.zoom_scale, MangaMessage::SetZoomScale)
            .step(0.05_f32)
            .width(Length::Fill)
            .style(|_theme, status| {
                let handle_bg = match status {
                    slider::Status::Active => ACCENT_PURPLE,
                    slider::Status::Hovered => Color::from_rgb8(0xBA, 0x94, 0xFF),
                    slider::Status::Dragged => Color::from_rgb8(0xCF, 0xB2, 0xFF),
                };
                slider::Style {
                    rail: slider::Rail {
                        backgrounds: (
                            iced::Background::Color(ACCENT_PURPLE),
                            iced::Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.16)),
                        ),
                        width: 4.0,
                        border: border::Border {
                            radius: 2.0.into(),
                            ..border::Border::default()
                        },
                    },
                    handle: slider::Handle {
                        shape: slider::HandleShape::Circle { radius: 6.5 },
                        background: iced::Background::Color(handle_bg),
                        border_width: 1.5,
                        border_color: Color::WHITE,
                    },
                }
            });

        container(
            column![
                header,
                column![text("Layout").size(11).color(TEXT_MUTED), layout_row].spacing(5),
                column![
                    text("Fit Mode").size(11).color(TEXT_MUTED),
                    fit_row_1,
                    fit_row_2,
                ]
                .spacing(5),
                column![text("Direction").size(11).color(TEXT_MUTED), dir_row].spacing(5),
                crop_row,
                column![
                    text("Long-Strip Padding").size(11).color(TEXT_MUTED),
                    pad_row,
                ]
                .spacing(5),
                column![zoom_header, zoom_slider].spacing(6),
            ]
            .spacing(12)
            .width(Length::Fill),
        )
        .width(Length::Fixed(292.0))
        .padding(14)
        .style(floating_panel_style(12.0))
        .into()
    }

    fn render_shortcuts_popover(&self) -> Element<'_, MangaMessage> {
        let header = self.render_popover_header("Keyboard Shortcuts");

        let items = [
            ("Arrows / WASD", "Navigate / Scroll"),
            ("1 / 2 / 3", "Single / Double / Long-Strip"),
            ("N / P", "Next / Prev Chapter"),
            ("F / F11", "Toggle Fullscreen"),
            ("H", "Toggle HUD Overlay"),
            ("Esc", "Close Popover / Exit"),
        ];

        let mut rows = column![].spacing(7).width(Length::Fill);
        for (key, desc) in items {
            let key_badge = container(text(key).size(11).color(Color::WHITE))
                .padding([3, 7])
                .style(|_theme| container::Style {
                    background: Some(iced::Background::Color(BG_PANEL_BTN)),
                    border: border::Border {
                        color: BORDER_SUBTLE,
                        width: 1.0,
                        radius: 5.0.into(),
                    },
                    ..container::Style::default()
                });
            rows = rows.push(
                row![
                    key_badge,
                    Space::with_width(Length::Fill),
                    text(desc).size(11).color(TEXT_MUTED),
                ]
                .spacing(8)
                .align_y(alignment::Vertical::Center)
                .width(Length::Fill),
            );
        }

        container(column![header, rows].spacing(10).width(Length::Fill))
            .width(Length::Fixed(276.0))
            .padding(14)
            .style(floating_panel_style(12.0))
            .into()
    }

    /// Subtle bottom-right floating page counter pill (`< 4 / 28 >`) + HUD-hide icon.
    fn render_bottom_right_page_pill(&self) -> Element<'_, MangaMessage> {
        let current_num = if self.total_pages == 0 {
            0
        } else {
            self.current_page + 1
        };

        let can_prev = !self.is_at_start() || self.has_prev_chapter();
        let can_next = !self.is_at_end() || self.has_next_chapter();

        let prev_page_btn = button(icons::icon_chevron_left_colored(
            14.0,
            if can_prev { TEXT_LAVENDER } else { TEXT_FAINT },
        ))
        .padding([3, 6])
        .style(pill_segment_button_style(false))
        .on_press_maybe(can_prev.then_some(MangaMessage::PrevPage));

        let counter = text(format!("{} / {}", current_num, self.total_pages))
            .size(12)
            .color(TEXT_LAVENDER);

        let next_page_btn = button(icons::icon_chevron_right_colored(
            14.0,
            if can_next { TEXT_LAVENDER } else { TEXT_FAINT },
        ))
        .padding([3, 6])
        .style(pill_segment_button_style(false))
        .on_press_maybe(can_next.then_some(MangaMessage::NextPage));

        let hide_btn = button(icons::icon_x_colored(12.0, TEXT_MUTED))
            .padding([3, 5])
            .style(pill_segment_button_style(false))
            .on_press(MangaMessage::ToggleOsd);

        container(
            row![prev_page_btn, counter, next_page_btn, hide_btn]
                .spacing(4)
                .align_y(alignment::Vertical::Center),
        )
        .padding([4, 8])
        .style(floating_panel_style(16.0))
        .into()
    }

    /// Render the main MangaReader view (full-height matte canvas + floating HUD overlays).
    pub fn view(&self) -> Element<'_, MangaMessage> {
        let canvas_press_msg = if self.active_popover.is_some() {
            MangaMessage::ClosePopover
        } else {
            MangaMessage::ToggleOsd
        };

        let page_area: Element<'_, MangaMessage> = if self.layout == PageLayout::LongStrip {
            if self.total_pages == 0 {
                mouse_area(
                    container(
                        text("No pages available in this volume")
                            .size(16)
                            .color(TEXT_MUTED),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
                )
                .on_press(canvas_press_msg)
                .into()
            } else {
                let mut strip = column![]
                    .spacing(self.long_strip_padding)
                    .align_x(alignment::Horizontal::Center)
                    .width(Length::Fill)
                    .height(Length::Shrink);

                for page_index in 0..self.total_pages {
                    strip = strip.push(self.render_long_strip_page(page_index));
                }

                // Place `mouse_area` INSIDE `scrollable` so mouse wheel and scrollbar drags
                // always go directly to the scrollable widget.
                let strip_content = mouse_area(
                    container(strip)
                        .width(Length::Fill)
                        .height(Length::Shrink)
                        .center_x(Length::Fill),
                )
                .on_press(canvas_press_msg);

                scrollable(strip_content)
                    .id(Self::long_strip_scrollable_id())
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
            let is_scrollable = matches!(self.zoom_mode, ZoomMode::FitWidth | ZoomMode::Original)
                || any_tiled
                || self.zoom_scale > 1.01;

            let canvas_content: Element<'_, MangaMessage> = if pages.is_empty() {
                let empty_card = container(
                    text("No pages available in this volume")
                        .size(16)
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
                let inner = mouse_area(
                    container(canvas_content)
                        .width(Length::Fill)
                        .height(Length::Shrink)
                        .center_x(Length::Fill),
                )
                .on_press(canvas_press_msg);

                scrollable(inner)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            } else {
                let has_failed_displayed = pages
                    .iter()
                    .any(|p| self.failed_pages.contains_key(p));

                let canvas_layer = container(canvas_content)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill);

                let left_msg = if self.invert_arrow_keys {
                    MangaMessage::NextPage
                } else {
                    MangaMessage::PrevPage
                };
                let right_msg = if self.invert_arrow_keys {
                    MangaMessage::PrevPage
                } else {
                    MangaMessage::NextPage
                };

                let left_zone: Element<'_, MangaMessage> = container(
                    mouse_area(Space::new(Length::Fill, Length::Fill)).on_press(left_msg),
                )
                .width(Length::FillPortion(28))
                .height(Length::Fill)
                .into();

                let center_zone: Element<'_, MangaMessage> = if has_failed_displayed {
                    Space::new(Length::FillPortion(44), Length::Fill).into()
                } else {
                    container(
                        mouse_area(Space::new(Length::Fill, Length::Fill))
                            .on_press(canvas_press_msg),
                    )
                    .width(Length::FillPortion(44))
                    .height(Length::Fill)
                    .into()
                };

                let right_zone: Element<'_, MangaMessage> = container(
                    mouse_area(Space::new(Length::Fill, Length::Fill)).on_press(right_msg),
                )
                .width(Length::FillPortion(28))
                .height(Length::Fill)
                .into();

                let click_zones = row![left_zone, center_zone, right_zone]
                    .width(Length::Fill)
                    .height(Length::Fill);

                stack![canvas_layer, click_zones]
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
        };

        let canvas_container = container(page_area)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(iced::Background::Color(BG_MATTE_CANVAS)),
                ..container::Style::default()
            });

        if !self.show_osd {
            return canvas_container.into();
        }

        let top_row = row![
            Space::with_width(Length::Fill),
            self.render_top_right_chapter_pill(),
        ]
        .width(Length::Fill);

        let mut mid_row = row![Space::with_width(Length::Fill)]
            .spacing(10)
            .align_y(alignment::Vertical::Top)
            .width(Length::Fill);

        if let Some(popover) = self.active_popover {
            mid_row = mid_row.push(self.render_active_popover(popover));
        }
        mid_row = mid_row.push(self.render_right_action_rail());

        let bottom_row = row![
            Space::with_width(Length::Fill),
            self.render_bottom_right_page_pill(),
        ]
        .width(Length::Fill);

        let hud_layer = container(
            column![
                top_row,
                mid_row,
                Space::with_height(Length::Fill),
                bottom_row,
            ]
            .spacing(10)
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill);

        if self.active_popover.is_some() {
            let dismiss_backdrop = mouse_area(
                container(Space::new(Length::Fill, Length::Fill))
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .on_press(MangaMessage::ClosePopover);

            stack![canvas_container, dismiss_backdrop, hud_layer]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            stack![canvas_container, hud_layer]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        }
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

    #[test]
    fn restored_page_not_overwritten_by_initial_zero_scroll() {
        let mut reader = MangaReader::new(1, 20, 7);
        let _ = reader.update(MangaMessage::SetLayout(PageLayout::LongStrip));
        assert!(!reader.can_persist_progress());

        // Initial mount scroll event at y=0 must NOT overwrite current_page to 0
        reader.handle_long_strip_scroll_values(0.0, 900.0, 800.0, 26_100.0);
        assert_eq!(reader.current_page, 7);

        // Shell takes pending restore target and schedules snap_to
        let restore_ratio = reader.take_pending_scroll_restore();
        assert!(restore_ratio.is_some());
        let ratio = restore_ratio.unwrap();
        assert!(ratio > 0.3 && ratio < 0.4, "unexpected ratio: {ratio}");
        assert!(reader.can_persist_progress());

        // A stray y=0 scroll event arriving before snap_to settles still must NOT reset to 0
        reader.handle_long_strip_scroll_values(0.0, 900.0, 800.0, 26_100.0);
        assert_eq!(reader.current_page, 7);

        // Once scroll moves away from 0, guard disarms and normal tracking resumes
        reader.handle_long_strip_scroll_values(9_135.0, 900.0, 800.0, 26_100.0);
        assert!(reader.current_page >= 6 && reader.current_page <= 8);
    }

    #[test]
    fn single_active_popover_exclusivity_and_close() {
        let mut reader = MangaReader::new(1, 10, 0);
        assert_eq!(reader.active_popover, None);

        let _ = reader.update(MangaMessage::TogglePopover(ReaderPopover::Settings));
        assert_eq!(reader.active_popover, Some(ReaderPopover::Settings));

        // Opening another popover replaces the previous one (only one open at a time)
        let _ = reader.update(MangaMessage::TogglePopover(ReaderPopover::ChapterList));
        assert_eq!(reader.active_popover, Some(ReaderPopover::ChapterList));

        // Toggling the same popover closes it
        let _ = reader.update(MangaMessage::TogglePopover(ReaderPopover::ChapterList));
        assert_eq!(reader.active_popover, None);

        // ClosePopover closes any open popover
        let _ = reader.update(MangaMessage::TogglePopover(ReaderPopover::Shortcuts));
        assert_eq!(reader.active_popover, Some(ReaderPopover::Shortcuts));
        let _ = reader.update(MangaMessage::ClosePopover);
        assert_eq!(reader.active_popover, None);

        // Hiding OSD also dismisses any active popover
        let _ = reader.update(MangaMessage::TogglePopover(ReaderPopover::Settings));
        let _ = reader.update(MangaMessage::ToggleOsd);
        assert!(!reader.show_osd);
        assert_eq!(reader.active_popover, None);
    }

    #[test]
    fn placeholder_aspect_ratio_scaling_and_scroll_delta() {
        let mut reader = MangaReader::new(1, 10, 5);
        let _ = reader.update(MangaMessage::SetLayout(PageLayout::LongStrip));

        // Default unloaded placeholder height uses 1.45 * viewport_width (900.0) = 1305.0
        let initial_est = reader.estimated_page_height(7, reader.viewport_width);
        assert!((initial_est - 1305.0).abs() < 1.0);

        // Load page 6 (below current_page) with 800x1600 (2.0 aspect ratio) -> no scroll delta
        let tall_page = PageData::new(6, 800, 1600, vec![0x89, 0x50, 0x4E, 0x47]);
        let _ = reader.update(MangaMessage::PageLoaded(tall_page));
        assert!(reader.take_pending_scroll_delta_y().is_none());

        // Unloaded page 7 now scales using average known aspect ratio (2.0 * 900.0 = 1800.0)
        let updated_est = reader.estimated_page_height(7, reader.viewport_width);
        assert!((updated_est - 1800.0).abs() < 1.0);

        // Load page 2 (above current_page=5) with 900x2400 -> prior est 1800.0, actual 2400.0 => +600.0 delta
        let above_page = PageData::new(2, 900, 2400, vec![0x89, 0x50, 0x4E, 0x47]);
        let _ = reader.update(MangaMessage::PageLoaded(above_page));
        let delta = reader.take_pending_scroll_delta_y();
        assert!(delta.is_some());
        assert!((delta.unwrap() - 600.0).abs() < 1.0);
        // Consumed once
        assert!(reader.take_pending_scroll_delta_y().is_none());
    }

    #[test]
    fn zoom_scale_clamping_and_reset() {
        let mut reader = MangaReader::new(1, 5, 0);
        assert_eq!(reader.zoom_scale, 1.0);

        let _ = reader.update(MangaMessage::SetZoomScale(5.0));
        assert_eq!(reader.zoom_scale, 3.0);

        let _ = reader.update(MangaMessage::SetZoomScale(0.1));
        assert_eq!(reader.zoom_scale, 0.5);

        let _ = reader.update(MangaMessage::ResetZoomScale);
        assert_eq!(reader.zoom_scale, 1.0);
    }

    #[test]
    fn long_strip_next_and_prev_page_schedule_scroll_restore() {
        let mut reader = MangaReader::new(1, 10, 0);
        let _ = reader.update(MangaMessage::SetLayout(PageLayout::LongStrip));

        let _ = reader.update(MangaMessage::NextPage);
        assert_eq!(reader.current_page, 1);
        assert_eq!(reader.pending_scroll_restore_page, Some(1));
        assert!(reader.take_pending_scroll_restore().is_some());

        let _ = reader.update(MangaMessage::PrevPage);
        assert_eq!(reader.current_page, 0);
        assert_eq!(reader.pending_scroll_restore_page, Some(0));
        assert_eq!(reader.take_pending_scroll_restore(), Some(0.0));
        assert!(!reader.suppress_initial_zero_scroll);
    }

    #[test]
    fn page_failure_and_retry_state_lifecycle() {
        let mut reader = MangaReader::new(1, 5, 0);
        assert!(reader.failed_pages.is_empty());

        let _ = reader.update(MangaMessage::PageFailed {
            page_index: 1,
            error: "HTTP 504 timeout".to_string(),
        });
        assert_eq!(
            reader.failed_pages.get(&1).map(String::as_str),
            Some("HTTP 504 timeout")
        );

        let _ = reader.update(MangaMessage::RetryPage(1));
        assert!(!reader.failed_pages.contains_key(&1));

        let _ = reader.update(MangaMessage::PageFailed {
            page_index: 2,
            error: "Network reset".to_string(),
        });
        assert!(reader.failed_pages.contains_key(&2));
        let _ = reader.update(MangaMessage::PageLoaded(sample_page(2, false)));
        assert!(!reader.failed_pages.contains_key(&2));
    }
}
