use iced::alignment;
use iced::border;
use iced::widget::{
    button, column, container, image, mouse_area, row, scrollable, slider, stack, text, Space,
};
use iced::{Color, Element, Length, Shadow, Task, Vector};

use crate::types::{PageData, ReadingDirection, SpreadMode, ZoomMode};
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
    pub spread_mode: SpreadMode,
    pub direction: ReadingDirection,
    pub invert_arrow_keys: bool,
    pub zoom_mode: ZoomMode,
    pub show_osd: bool,
    pub current_pages_data: Vec<PageData>,
    cached_handles: std::collections::HashMap<usize, image::Handle>,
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
    ToggleDirection,
    SetZoom(ZoomMode),
    ToggleOsd,
    ToggleFullscreen,
    NextChapter,
    PrevChapter,
    BackToLibrary,
    PageLoaded(PageData),
}

impl MangaReader {
    /// Create a new MangaReader instance.
    pub fn new(book_id: i64, total_pages: usize, current_page: usize) -> Self {
        let safe_current_page = if total_pages > 0 {
            current_page.min(total_pages - 1)
        } else {
            0
        };

        Self {
            book_id,
            total_pages,
            current_page: safe_current_page,
            spread_mode: SpreadMode::Single,
            direction: ReadingDirection::RightToLeft, // RTL default for manga!
            invert_arrow_keys: false,
            zoom_mode: ZoomMode::FitPage,
            show_osd: true,
            current_pages_data: Vec::new(),
            cached_handles: std::collections::HashMap::new(),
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

    /// Check whether the reader is currently displaying the final page or spread of the chapter.
    pub fn is_at_end(&self) -> bool {
        if self.total_pages == 0 {
            return false;
        }
        let displayed = self.pages_to_display();
        displayed.contains(&(self.total_pages.saturating_sub(1))) || self.current_page + 1 >= self.total_pages
    }

    /// Check whether the reader is at the start (page 0).
    pub fn is_at_start(&self) -> bool {
        self.total_pages > 0 && self.current_page == 0
    }

    /// Update manga reader state given a MangaMessage.
    pub fn update(&mut self, message: MangaMessage) -> Task<MangaMessage> {
        match message {
            MangaMessage::NextPage => {
                let step = self.step_size_forward();
                if self.total_pages > 0 {
                    self.current_page = (self.current_page + step).min(self.total_pages - 1);
                    self.prune_cached_pages();
                }
            }
            MangaMessage::PrevPage => {
                let step = self.step_size_backward();
                self.current_page = self.current_page.saturating_sub(step);
                self.prune_cached_pages();
            }
            MangaMessage::GoToPage(target) => {
                if self.total_pages > 0 {
                    self.current_page = target.min(self.total_pages - 1);
                    self.prune_cached_pages();
                }
            }
            MangaMessage::ToggleSpreadMode => {
                self.spread_mode = match self.spread_mode {
                    SpreadMode::Single => SpreadMode::Double,
                    SpreadMode::Double => SpreadMode::AutoSpread,
                    SpreadMode::AutoSpread => SpreadMode::Single,
                };
            }
            MangaMessage::ToggleDirection => {
                self.direction = match self.direction {
                    ReadingDirection::RightToLeft => ReadingDirection::LeftToRight,
                    ReadingDirection::LeftToRight => ReadingDirection::RightToLeft,
                };
            }
            MangaMessage::SetZoom(zoom) => {
                self.zoom_mode = zoom;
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
                let handle = image::Handle::from_bytes(page.raw_bytes.to_vec());
                self.cached_handles.insert(page.page_index, handle);
                self.current_pages_data
                    .retain(|p| p.page_index != page.page_index);
                self.current_pages_data.push(page);
                self.current_pages_data.sort_by_key(|p| p.page_index);
                self.prune_cached_pages();
            }
        }
        Task::none()
    }

    /// Retrieve PageData for a given page index if already loaded.
    pub fn page_data_for(&self, index: usize) -> Option<&PageData> {
        self.current_pages_data
            .iter()
            .find(|p| p.page_index == index)
    }

    /// Calculate the list of page indices to display in the current viewport.
    /// In RTL double spread: right side is current_page, left side is current_page + 1.
    /// If current page is a wide spread (`is_spread`), render as a single wide view.
    pub fn pages_to_display(&self) -> Vec<usize> {
        if self.total_pages == 0 {
            return Vec::new();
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
        let displayed = self.pages_to_display();
        if displayed.len() >= 2 {
            2
        } else {
            1
        }
    }

    /// Number of pages to retreat on PrevPage.
    pub fn step_size_backward(&self) -> usize {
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

    /// List of page indices currently required for rendering and pipeline preloading.
    pub fn needed_page_indices(&self) -> Vec<usize> {
        let mut indices = self.pages_to_display();
        // Add prefetch page ahead
        if let Some(&last) = indices.last() {
            if last + 1 < self.total_pages {
                indices.push(last + 1);
            }
        }
        indices
    }

    /// Clean up cached pages distant from current view to conserve memory.
    fn prune_cached_pages(&mut self) {
        let min_idx = self.current_page.saturating_sub(4);
        let max_idx = self.current_page + 6;
        self.current_pages_data
            .retain(|p| p.page_index >= min_idx && p.page_index <= max_idx);
        self.cached_handles
            .retain(|idx, _| *idx >= min_idx && *idx <= max_idx);
    }

    /// Render a single page image or celestial placeholder.
    fn render_page_image(&self, page_index: usize) -> Element<'_, MangaMessage> {
        let is_scrollable = matches!(self.zoom_mode, ZoomMode::FitWidth | ZoomMode::Original);

        if let Some(data) = self.page_data_for(page_index) {
            let handle = self
                .cached_handles
                .get(&page_index)
                .cloned()
                .unwrap_or_else(|| image::Handle::from_bytes(data.raw_bytes.to_vec()));
            let img = image(handle);

            let img_widget: Element<'_, MangaMessage> = match self.zoom_mode {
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
            };

            let c = container(img_widget).center_x(Length::Fill);
            if is_scrollable {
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
                    text("Streaming frame from MangaDex")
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
            ReadingDirection::RightToLeft => "RTL (Manga)",
            ReadingDirection::LeftToRight => "LTR (Comic)",
        };
        let dir_btn = button(
            row![
                icons::icon_arrow_left_right_colored(13.0, TEXT_LAVENDER),
                text(dir_label).size(12),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 12])
        .style(celestial_button_style(false))
        .on_press(MangaMessage::ToggleDirection);

        // Spread mode button
        let spread_label = match self.spread_mode {
            SpreadMode::Single => "1-Page",
            SpreadMode::Double => "2-Page",
            SpreadMode::AutoSpread => "Auto Spread",
        };
        let spread_btn = button(
            row![
                icons::icon_book_colored(13.0, TEXT_LAVENDER),
                text(spread_label).size(12),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 12])
        .style(celestial_button_style(
            self.spread_mode != SpreadMode::Single,
        ))
        .on_press(MangaMessage::ToggleSpreadMode);

        // Zoom selector buttons
        let fit_page_btn = button(text("Fit Page").size(12))
            .padding([6, 10])
            .style(celestial_button_style(self.zoom_mode == ZoomMode::FitPage))
            .on_press(MangaMessage::SetZoom(ZoomMode::FitPage));

        let fit_width_btn = button(text("Fit Width").size(12))
            .padding([6, 10])
            .style(celestial_button_style(self.zoom_mode == ZoomMode::FitWidth))
            .on_press(MangaMessage::SetZoom(ZoomMode::FitWidth));

        let fit_height_btn = button(text("Fit Height").size(12))
            .padding([6, 10])
            .style(celestial_button_style(
                self.zoom_mode == ZoomMode::FitHeight,
            ))
            .on_press(MangaMessage::SetZoom(ZoomMode::FitHeight));

        let original_btn = button(text("100%").size(12))
            .padding([6, 10])
            .style(celestial_button_style(self.zoom_mode == ZoomMode::Original))
            .on_press(MangaMessage::SetZoom(ZoomMode::Original));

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

        let mut controls_row = row![
            dir_btn,
            spread_btn,
            Space::with_width(Length::Fixed(8.0)),
            fit_page_btn,
            fit_width_btn,
            fit_height_btn,
            original_btn,
            Space::with_width(Length::Fill),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center)
        .width(Length::Fill);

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
        let pages = self.pages_to_display();
        let is_scrollable = matches!(self.zoom_mode, ZoomMode::FitWidth | ZoomMode::Original);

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
                let item = container(self.render_page_image(p))
                    .width(Length::FillPortion(1));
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

        // Scrollable wrapper for FitWidth / Original mode
        let page_area: Element<'_, MangaMessage> = match self.zoom_mode {
            ZoomMode::FitWidth | ZoomMode::Original => scrollable(
                container(canvas_content)
                    .width(Length::Fill)
                    .height(Length::Shrink)
                    .center_x(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
            ZoomMode::FitPage | ZoomMode::FitHeight => container(canvas_content)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into(),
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

    fn sample_page(index: usize, is_spread: bool) -> PageData {
        let (w, h) = if is_spread { (2000, 1200) } else { (800, 1200) };
        PageData::new(index, w, h, vec![0x89, 0x50, 0x4E, 0x47])
    }

    #[test]
    fn cached_handles_populated_and_pruned() {
        let mut reader = MangaReader::new(1, 20, 0);
        for idx in 0..=6 {
            let _ = reader.update(MangaMessage::PageLoaded(sample_page(idx, false)));
            assert!(reader.cached_handles.contains_key(&idx));
        }
        assert_eq!(reader.cached_handles.len(), 7);

        // Jump to page 10 -> retains [6..=16], pruning 0..=5
        let _ = reader.update(MangaMessage::GoToPage(10));
        for idx in 0..=5 {
            assert!(!reader.cached_handles.contains_key(&idx));
            assert!(reader.page_data_for(idx).is_none());
        }
        assert!(reader.cached_handles.contains_key(&6));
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

        let _ = reader.update(MangaMessage::NextPage);
        assert_eq!(reader.current_page, 4);
        assert!(reader.is_at_end());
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
