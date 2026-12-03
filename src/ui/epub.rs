use std::collections::HashMap;

use iced::alignment;
use iced::border;
use iced::widget::{
    button, column, container, image, row, scrollable, stack, text, Space,
};
use iced::{Color, ContentFit, Element, Length, Shadow, Task, Vector};

use crate::types::{EpubContentBlock, EpubSpineItem, TocItem};
use crate::ui::icons;

// ---------------------------------------------------------------------------
// Palette Constants (Dark Matte Default + Legacy Celestial Compatibility)
// ---------------------------------------------------------------------------
pub const BG_MATTE_DARK: Color = Color::from_rgb(
    0x1B as f32 / 255.0,
    0x1F as f32 / 255.0,
    0x22 as f32 / 255.0,
); // #1B1F22 - primary dark matte reading canvas
pub const BG_OBSIDIAN: Color = Color::from_rgb(
    0x0B as f32 / 255.0,
    0x0B as f32 / 255.0,
    0x14 as f32 / 255.0,
); // #0B0B14 - deep obsidian canvas
pub const BG_SEPIA: Color = Color::from_rgb(
    0x1E as f32 / 255.0,
    0x1A as f32 / 255.0,
    0x14 as f32 / 255.0,
); // #1E1A14 - warm dark sepia canvas

pub const BG_CELESTIAL_GLASS: Color = Color::from_rgba(
    0x12 as f32 / 255.0,
    0x11 as f32 / 255.0,
    0x24 as f32 / 255.0,
    0.94,
);
pub const BG_DRAWER: Color = Color::from_rgba(
    0x0E as f32 / 255.0,
    0x0D as f32 / 255.0,
    0x1C as f32 / 255.0,
    0.96,
);
pub const BG_CARD_SURFACE: Color = Color::from_rgba(
    0x1A as f32 / 255.0,
    0x18 as f32 / 255.0,
    0x30 as f32 / 255.0,
    0.85,
);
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
    0.75,
);
pub const ACCENT_PURPLE: Color = Color::from_rgb(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
);
pub const TEXT_PRIMARY: Color = Color::from_rgb(
    0xF2 as f32 / 255.0,
    0xF2 as f32 / 255.0,
    0xF8 as f32 / 255.0,
);
pub const TEXT_LAVENDER: Color = Color::from_rgb(
    0xE0 as f32 / 255.0,
    0xDE as f32 / 255.0,
    0xF4 as f32 / 255.0,
);
pub const TEXT_MUTED: Color = Color::from_rgb(
    0x98 as f32 / 255.0,
    0x98 as f32 / 255.0,
    0xA8 as f32 / 255.0,
);
pub const TEXT_FAINT: Color = Color::from_rgb(
    0x58 as f32 / 255.0,
    0x58 as f32 / 255.0,
    0x68 as f32 / 255.0,
);

// Floating-Rail Minimal Dark Matte Chrome Tokens
const PANEL_BG: Color = Color::from_rgba(
    0x13 as f32 / 255.0,
    0x16 as f32 / 255.0,
    0x19 as f32 / 255.0,
    0.92,
);
const PANEL_BORDER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.11);
const PANEL_DIVIDER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.08);
const BTN_IDLE_BG: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.04);
const BTN_HOVER_BG: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.14);
const BTN_PRESSED_BG: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.22);
const BTN_ACTIVE_BG: Color = Color::from_rgba(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
    0.26,
);
const BTN_ACTIVE_BORDER: Color = Color::from_rgba(
    0x9C as f32 / 255.0,
    0x6C as f32 / 255.0,
    0xFF as f32 / 255.0,
    0.70,
);
const BTN_HOVER_BORDER: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.28);
const ICON_IDLE: Color = Color::from_rgb(
    0xC8 as f32 / 255.0,
    0xCD as f32 / 255.0,
    0xD4 as f32 / 255.0,
);
const ICON_DISABLED: Color = Color::from_rgb(
    0x52 as f32 / 255.0,
    0x58 as f32 / 255.0,
    0x60 as f32 / 255.0,
);
const KEYCAP_BG: Color = Color::from_rgba(1.0, 1.0, 1.0, 0.08);

// ---------------------------------------------------------------------------
// Theme Palette Resolution
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EpubTheme {
    #[default]
    MatteDark,
    Obsidian,
    Sepia,
}

#[derive(Debug, Clone, Copy)]
struct ThemePalette {
    canvas_bg: Color,
    heading: Color,
    body: Color,
    muted: Color,
    accent_bar: Color,
}

impl EpubTheme {
    fn palette(self) -> ThemePalette {
        match self {
            EpubTheme::MatteDark => ThemePalette {
                canvas_bg: BG_MATTE_DARK,
                heading: Color::from_rgb(0.95, 0.96, 0.97),
                body: Color::from_rgb(0.84, 0.86, 0.88),
                muted: Color::from_rgb(0.56, 0.60, 0.65),
                accent_bar: ACCENT_PURPLE,
            },
            EpubTheme::Obsidian => ThemePalette {
                canvas_bg: BG_OBSIDIAN,
                heading: TEXT_PRIMARY,
                body: TEXT_LAVENDER,
                muted: TEXT_MUTED,
                accent_bar: ACCENT_PURPLE,
            },
            EpubTheme::Sepia => ThemePalette {
                canvas_bg: BG_SEPIA,
                heading: Color::from_rgb(0.95, 0.91, 0.83),
                body: Color::from_rgb(0.87, 0.82, 0.74),
                muted: Color::from_rgb(0.62, 0.57, 0.49),
                accent_bar: Color::from_rgb(0.80, 0.64, 0.44),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Floating Panel & Button Style Helpers
// ---------------------------------------------------------------------------
fn floating_panel_style(radius: f32) -> impl Fn(&iced::Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(iced::Background::Color(PANEL_BG)),
        border: border::Border {
            color: PANEL_BORDER,
            width: 1.0,
            radius: radius.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.55),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        },
        text_color: Some(TEXT_PRIMARY),
    }
}

fn rail_icon_button_style(
    is_active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = match status {
            button::Status::Active => (
                if is_active {
                    BTN_ACTIVE_BG
                } else {
                    Color::TRANSPARENT
                },
                if is_active {
                    BTN_ACTIVE_BORDER
                } else {
                    Color::TRANSPARENT
                },
            ),
            button::Status::Hovered => (
                if is_active {
                    Color::from_rgba(0x9C as f32 / 255.0, 0x6C as f32 / 255.0, 1.0, 0.36)
                } else {
                    BTN_HOVER_BG
                },
                if is_active {
                    BTN_ACTIVE_BORDER
                } else {
                    BTN_HOVER_BORDER
                },
            ),
            button::Status::Pressed => (BTN_PRESSED_BG, Color::WHITE),
            button::Status::Disabled => (Color::TRANSPARENT, Color::TRANSPARENT),
        };

        button::Style {
            background: Some(iced::Background::Color(bg)),
            text_color: if status == button::Status::Disabled {
                ICON_DISABLED
            } else if is_active || status == button::Status::Hovered {
                Color::WHITE
            } else {
                ICON_IDLE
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

fn matte_control_button_style(
    is_active: bool,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border_color) = match status {
            button::Status::Active => (
                if is_active {
                    BTN_ACTIVE_BG
                } else {
                    BTN_IDLE_BG
                },
                if is_active {
                    BTN_ACTIVE_BORDER
                } else {
                    PANEL_BORDER
                },
            ),
            button::Status::Hovered => (
                if is_active {
                    Color::from_rgba(0x9C as f32 / 255.0, 0x6C as f32 / 255.0, 1.0, 0.36)
                } else {
                    BTN_HOVER_BG
                },
                if is_active {
                    BTN_ACTIVE_BORDER
                } else {
                    BTN_HOVER_BORDER
                },
            ),
            button::Status::Pressed => (BTN_PRESSED_BG, Color::WHITE),
            button::Status::Disabled => (
                Color::from_rgba(1.0, 1.0, 1.0, 0.02),
                Color::from_rgba(1.0, 1.0, 1.0, 0.05),
            ),
        };

        button::Style {
            background: Some(iced::Background::Color(bg)),
            text_color: if status == button::Status::Disabled {
                ICON_DISABLED
            } else if is_active || status == button::Status::Hovered {
                Color::WHITE
            } else {
                ICON_IDLE
            },
            border: border::Border {
                color: border_color,
                width: 1.0,
                radius: 7.0.into(),
            },
            shadow: Shadow::default(),
        }
    }
}

// ---------------------------------------------------------------------------
// EPUB Reader State & Messages
// ---------------------------------------------------------------------------
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EpubPopover {
    Toc,
    Settings,
    Shortcuts,
}

#[derive(Debug, Clone)]
pub struct EpubReader {
    pub book_id: i64,
    pub total_spines: usize,
    pub current_spine: usize,
    pub toc: Vec<TocItem>,
    pub current_content: Option<EpubSpineItem>,
    pub font_size: f32,
    pub show_toc: bool,
    pub show_hud: bool,
    pub is_fullscreen: bool,
    pub active_popover: Option<EpubPopover>,
    pub theme: EpubTheme,
    cached_image_handles: HashMap<String, image::Handle>,
}

#[derive(Debug, Clone)]
pub enum EpubMessage {
    NextChapter,
    PrevChapter,
    GoToChapter(usize),
    IncreaseFontSize,
    DecreaseFontSize,
    ToggleToc,
    BackToLibrary,
    SpineLoaded(EpubSpineItem),
    ToggleHud,
    ToggleFullscreen,
    TogglePopover(EpubPopover),
    ClosePopover,
    SetTheme(EpubTheme),
}

impl EpubReader {
    /// Create a new EpubReader with default font size (18.0) and dark matte theme.
    pub fn new(
        book_id: i64,
        total_spines: usize,
        current_spine: usize,
        toc: Vec<TocItem>,
    ) -> Self {
        let safe_current_spine = if total_spines > 0 {
            current_spine.min(total_spines - 1)
        } else {
            0
        };

        Self {
            book_id,
            total_spines,
            current_spine: safe_current_spine,
            toc,
            current_content: None,
            font_size: 18.0,
            show_toc: false,
            show_hud: true,
            is_fullscreen: false,
            active_popover: None,
            theme: EpubTheme::MatteDark,
            cached_image_handles: HashMap::new(),
        }
    }

    /// Stable scrollable ID for the EPUB chapter content viewport.
    pub fn content_scroll_id() -> scrollable::Id {
        scrollable::Id::new("epub-reader-content")
    }

    /// Release all cached inline image handles (e.g., when leaving the EPUB reader).
    pub fn clear_cached_handles(&mut self) {
        self.cached_image_handles.clear();
    }

    fn set_active_popover(&mut self, popover: Option<EpubPopover>) {
        self.active_popover = popover;
        self.show_toc = popover == Some(EpubPopover::Toc);
    }

    /// Update epub reader state given an EpubMessage.
    pub fn update(&mut self, message: EpubMessage) -> Task<EpubMessage> {
        match message {
            EpubMessage::NextChapter => {
                if self.total_spines > 0 && self.current_spine + 1 < self.total_spines {
                    self.current_spine += 1;
                    self.current_content = None;
                    self.cached_image_handles.clear();
                }
            }
            EpubMessage::PrevChapter => {
                if self.current_spine > 0 {
                    self.current_spine -= 1;
                    self.current_content = None;
                    self.cached_image_handles.clear();
                }
            }
            EpubMessage::GoToChapter(target) => {
                if self.total_spines > 0 {
                    self.current_spine = target.min(self.total_spines - 1);
                    self.current_content = None;
                    self.cached_image_handles.clear();
                    self.set_active_popover(None);
                }
            }
            EpubMessage::IncreaseFontSize => {
                self.font_size = (self.font_size + 2.0).min(36.0);
            }
            EpubMessage::DecreaseFontSize => {
                self.font_size = (self.font_size - 2.0).max(12.0);
            }
            EpubMessage::ToggleToc => {
                if self.active_popover == Some(EpubPopover::Toc) {
                    self.set_active_popover(None);
                } else {
                    self.show_hud = true;
                    self.set_active_popover(Some(EpubPopover::Toc));
                }
            }
            EpubMessage::TogglePopover(popover) => {
                if self.active_popover == Some(popover) {
                    self.set_active_popover(None);
                } else {
                    self.show_hud = true;
                    self.set_active_popover(Some(popover));
                }
            }
            EpubMessage::ClosePopover => {
                self.set_active_popover(None);
            }
            EpubMessage::ToggleHud => {
                self.show_hud = !self.show_hud;
                if !self.show_hud {
                    self.set_active_popover(None);
                }
            }
            EpubMessage::ToggleFullscreen => {
                self.is_fullscreen = !self.is_fullscreen;
            }
            EpubMessage::SetTheme(theme) => {
                self.theme = theme;
            }
            EpubMessage::BackToLibrary => {
                // Handled by parent application / router
            }
            EpubMessage::SpineLoaded(item) => {
                if item.index == self.current_spine {
                    self.cached_image_handles.clear();
                    for block in &item.blocks {
                        if let EpubContentBlock::Image { key, bytes, .. } = block {
                            if !bytes.is_empty() {
                                self.cached_image_handles
                                    .insert(key.clone(), image::Handle::from_bytes(bytes.to_vec()));
                            }
                        }
                    }
                    self.current_content = Some(item);
                }
            }
        }
        Task::none()
    }

    /// Resolve the title of the current chapter from content, TOC, or fallback.
    pub fn current_chapter_title(&self) -> String {
        if let Some(content) = &self.current_content {
            if !content.title.trim().is_empty() {
                return content.title.clone();
            }
        }

        // Try TOC match
        for item in &self.toc {
            if item.target_index == self.current_spine && !item.title.trim().is_empty() {
                return item.title.clone();
            }
        }

        format!("Chapter {}", self.current_spine + 1)
    }

    /// Parse paragraphs cleanly from plain text or HTML content without unwraps.
    pub fn parse_paragraphs(&self) -> Vec<String> {
        let Some(content) = &self.current_content else {
            return vec!["Loading chapter content from archive...".to_string()];
        };

        // Try text_plain first
        let plain = content.text_plain.trim();
        if !plain.is_empty() {
            let paras: Vec<String> = plain
                .split("\n\n")
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();

            if !paras.is_empty() {
                return paras;
            }
        }

        // Fallback: extract paragraphs from content_html
        strip_html_to_paragraphs(&content.content_html)
    }

    /// Render the reflowable reading column with inline images, headings, and paragraphs.
    fn render_reading_column(&self) -> Element<'_, EpubMessage> {
        let palette = self.theme.palette();

        let mut article_col = column![]
            .max_width(750.0)
            .spacing(16)
            .width(Length::Fill);

        // Chapter heading
        let chapter_title = self.current_chapter_title();
        let accent_bar_color = palette.accent_bar;
        let heading = column![
            text(chapter_title.clone())
                .size((self.font_size * 1.5).round())
                .color(palette.heading),
            container(Space::with_height(Length::Fixed(2.0)))
                .width(Length::Fixed(72.0))
                .style(move |_theme| container::Style {
                    background: Some(iced::Background::Color(accent_bar_color)),
                    ..container::Style::default()
                }),
        ]
        .spacing(8);

        article_col = article_col.push(heading);
        article_col = article_col.push(Space::with_height(Length::Fixed(10.0)));

        let has_structured_blocks = self
            .current_content
            .as_ref()
            .is_some_and(|c| !c.blocks.is_empty());

        if has_structured_blocks {
            if let Some(content) = &self.current_content {
                for (idx, block) in content.blocks.iter().enumerate() {
                    match block {
                        EpubContentBlock::Heading { level, text: h_text } => {
                            let trimmed = h_text.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            // Avoid duplicating the chapter title when the first block is an identical H1
                            if idx == 0 && *level == 1 && trimmed.eq_ignore_ascii_case(chapter_title.trim()) {
                                continue;
                            }
                            let scale = match level {
                                1 => 1.45,
                                2 => 1.28,
                                3 => 1.15,
                                _ => 1.06,
                            };
                            if idx > 0 {
                                article_col =
                                    article_col.push(Space::with_height(Length::Fixed(6.0)));
                            }
                            article_col = article_col.push(
                                text(trimmed)
                                    .size((self.font_size * scale).round())
                                    .line_height(1.35)
                                    .color(palette.heading),
                            );
                        }
                        EpubContentBlock::Paragraph(p) => {
                            let trimmed = p.trim();
                            if !trimmed.is_empty() {
                                article_col = article_col.push(
                                    text(trimmed)
                                        .size(self.font_size)
                                        .line_height(1.75)
                                        .color(palette.body),
                                );
                            }
                        }
                        EpubContentBlock::Image { key, alt, bytes } => {
                            let handle_opt = self
                                .cached_image_handles
                                .get(key)
                                .cloned()
                                .or_else(|| {
                                    if !bytes.is_empty() {
                                        Some(image::Handle::from_bytes(bytes.to_vec()))
                                    } else {
                                        None
                                    }
                                });

                            if let Some(handle) = handle_opt {
                                let img_widget = image(handle)
                                    .content_fit(ContentFit::ScaleDown)
                                    .width(Length::Fill);

                                let mut img_col = column![img_widget]
                                    .spacing(6)
                                    .align_x(alignment::Horizontal::Center)
                                    .width(Length::Fill);

                                let caption = alt.trim();
                                if !caption.is_empty() {
                                    img_col = img_col.push(
                                        text(caption).size(12).color(palette.muted),
                                    );
                                }

                                let img_box = container(img_col)
                                    .max_width(680.0)
                                    .width(Length::Fill)
                                    .padding([8, 0])
                                    .center_x(Length::Fill);

                                article_col = article_col.push(
                                    container(img_box)
                                        .width(Length::Fill)
                                        .center_x(Length::Fill),
                                );
                            }
                        }
                    }
                }
            }
        } else {
            // Fallback to plain/HTML paragraph extraction when blocks is empty
            for p in self.parse_paragraphs() {
                article_col = article_col.push(
                    text(p)
                        .size(self.font_size)
                        .line_height(1.75)
                        .color(palette.body),
                );
            }
        }

        // Bottom chapter navigation footer
        let has_prev = self.current_spine > 0;
        let has_next = self.current_spine + 1 < self.total_spines;

        let prev_chapter_btn = button(
            row![
                icons::icon_chevron_left_colored(
                    13.0,
                    if has_prev { ICON_IDLE } else { ICON_DISABLED },
                ),
                text("Previous Chapter").size(13),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([8, 16])
        .style(matte_control_button_style(false))
        .on_press_maybe(if has_prev {
            Some(EpubMessage::PrevChapter)
        } else {
            None
        });

        let next_chapter_btn = button(
            row![
                text("Next Chapter").size(13),
                icons::icon_chevron_right_colored(
                    13.0,
                    if has_next { ICON_IDLE } else { ICON_DISABLED },
                ),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([8, 16])
        .style(matte_control_button_style(false))
        .on_press_maybe(if has_next {
            Some(EpubMessage::NextChapter)
        } else {
            None
        });

        let chapter_count_badge = text(format!(
            "Chapter {} of {}",
            self.current_spine + 1,
            self.total_spines.max(1)
        ))
        .size(13)
        .color(palette.muted);

        let footer_nav = row![
            prev_chapter_btn,
            Space::with_width(Length::Fill),
            chapter_count_badge,
            Space::with_width(Length::Fill),
            next_chapter_btn,
        ]
        .spacing(16)
        .align_y(alignment::Vertical::Center)
        .width(Length::Fill);

        article_col = article_col.push(Space::with_height(Length::Fixed(32.0)));
        article_col = article_col.push(footer_nav);
        article_col = article_col.push(Space::with_height(Length::Fixed(56.0)));

        // Centered inside scrollable viewport (extra right padding leaves breathing room for the floating rail)
        let centered_article = container(article_col)
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding(iced::Padding {
                top: 40.0,
                right: 68.0,
                bottom: 32.0,
                left: 48.0,
            });

        scrollable(centered_article)
            .id(Self::content_scroll_id())
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Top-right floating chapter pill: `<  Ch. X / Y  >`
    fn render_top_right_chapter_pill(&self) -> Element<'_, EpubMessage> {
        let has_prev = self.current_spine > 0;
        let has_next = self.current_spine + 1 < self.total_spines;
        let toc_active = self.active_popover == Some(EpubPopover::Toc);

        let prev_btn = button(icons::icon_chevron_left_colored(
            14.0,
            if has_prev { ICON_IDLE } else { ICON_DISABLED },
        ))
        .padding([6, 8])
        .style(rail_icon_button_style(false))
        .on_press_maybe(if has_prev {
            Some(EpubMessage::PrevChapter)
        } else {
            None
        });

        let label = format!(
            "Ch. {} / {}",
            self.current_spine + 1,
            self.total_spines.max(1)
        );
        let center_btn = button(text(label).size(12))
            .padding([6, 10])
            .style(rail_icon_button_style(toc_active))
            .on_press(EpubMessage::TogglePopover(EpubPopover::Toc));

        let next_btn = button(icons::icon_chevron_right_colored(
            14.0,
            if has_next { ICON_IDLE } else { ICON_DISABLED },
        ))
        .padding([6, 8])
        .style(rail_icon_button_style(false))
        .on_press_maybe(if has_next {
            Some(EpubMessage::NextChapter)
        } else {
            None
        });

        container(
            row![prev_btn, center_btn, next_btn]
                .spacing(2)
                .align_y(alignment::Vertical::Center),
        )
        .padding([4, 6])
        .style(floating_panel_style(10.0))
        .into()
    }

    /// Right-edge vertical floating action rail (~42px wide, directly beneath top-right pill).
    fn render_action_rail(&self) -> Element<'_, EpubMessage> {
        let toc_open = self.active_popover == Some(EpubPopover::Toc);
        let settings_open = self.active_popover == Some(EpubPopover::Settings);
        let shortcuts_open = self.active_popover == Some(EpubPopover::Shortcuts);

        let home_btn = button(
            container(icons::icon_home_colored(16.0, ICON_IDLE))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(false))
        .on_press(EpubMessage::BackToLibrary);

        let toc_btn = button(
            container(icons::icon_book_colored(
                16.0,
                if toc_open { Color::WHITE } else { ICON_IDLE },
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(toc_open))
        .on_press(EpubMessage::TogglePopover(EpubPopover::Toc));

        let fullscreen_icon = if self.is_fullscreen {
            icons::icon_minimize_colored(16.0, Color::WHITE)
        } else {
            icons::icon_maximize_colored(16.0, ICON_IDLE)
        };
        let fullscreen_btn = button(
            container(fullscreen_icon)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(self.is_fullscreen))
        .on_press(EpubMessage::ToggleFullscreen);

        let settings_btn = button(
            container(icons::icon_sliders_colored(
                16.0,
                if settings_open { Color::WHITE } else { ICON_IDLE },
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(settings_open))
        .on_press(EpubMessage::TogglePopover(EpubPopover::Settings));

        let shortcuts_btn = button(
            container(icons::icon_info_colored(
                16.0,
                if shortcuts_open { Color::WHITE } else { ICON_IDLE },
            ))
            .center_x(Length::Fill)
            .center_y(Length::Fill),
        )
        .width(Length::Fixed(34.0))
        .height(Length::Fixed(34.0))
        .padding(0)
        .style(rail_icon_button_style(shortcuts_open))
        .on_press(EpubMessage::TogglePopover(EpubPopover::Shortcuts));

        let divider = container(Space::with_height(Length::Fixed(1.0)))
            .width(Length::Fixed(22.0))
            .style(|_theme| container::Style {
                background: Some(iced::Background::Color(PANEL_DIVIDER)),
                ..container::Style::default()
            });

        container(
            column![
                home_btn,
                divider,
                toc_btn,
                fullscreen_btn,
                settings_btn,
                shortcuts_btn,
            ]
            .spacing(4)
            .align_x(alignment::Horizontal::Center),
        )
        .width(Length::Fixed(42.0))
        .padding([6, 4])
        .style(floating_panel_style(10.0))
        .into()
    }

    /// Floating popover card anchored to the left of the right-edge rail.
    fn render_active_popover(&self, popover: EpubPopover) -> Element<'_, EpubMessage> {
        match popover {
            EpubPopover::Toc => self.render_toc_popover(),
            EpubPopover::Settings => self.render_settings_popover(),
            EpubPopover::Shortcuts => self.render_shortcuts_popover(),
        }
    }

    fn render_popover_header<'a>(&self, title: &'a str) -> Element<'a, EpubMessage> {
        row![
            text(title).size(14).color(TEXT_PRIMARY),
            Space::with_width(Length::Fill),
            button(icons::icon_x_colored(13.0, ICON_IDLE))
                .padding([4, 6])
                .style(rail_icon_button_style(false))
                .on_press(EpubMessage::ClosePopover),
        ]
        .align_y(alignment::Vertical::Center)
        .width(Length::Fill)
        .into()
    }

    fn render_toc_popover(&self) -> Element<'_, EpubMessage> {
        let header = self.render_popover_header("Table of Contents");

        let mut list_col = column![].spacing(4).width(Length::Fill);

        if !self.toc.is_empty() {
            for item in &self.toc {
                let is_active = item.target_index == self.current_spine;
                let indent_pad = (item.level as u16 * 12).min(48);

                let item_btn = button(
                    text(&item.title)
                        .size(13)
                        .color(if is_active { Color::WHITE } else { ICON_IDLE }),
                )
                .padding(iced::Padding {
                    top: 6.0,
                    right: 10.0,
                    bottom: 6.0,
                    left: (10 + indent_pad) as f32,
                })
                .width(Length::Fill)
                .style(matte_control_button_style(is_active))
                .on_press(EpubMessage::GoToChapter(item.target_index));

                list_col = list_col.push(item_btn);
            }
        } else {
            for idx in 0..self.total_spines {
                let is_active = idx == self.current_spine;
                let item_btn = button(
                    text(format!("Section {}", idx + 1))
                        .size(13)
                        .color(if is_active { Color::WHITE } else { ICON_IDLE }),
                )
                .padding([6, 12])
                .width(Length::Fill)
                .style(matte_control_button_style(is_active))
                .on_press(EpubMessage::GoToChapter(idx));

                list_col = list_col.push(item_btn);
            }
        }

        let scrollable_list = scrollable(list_col)
            .width(Length::Fill)
            .height(Length::Fill);

        container(
            column![header, Space::with_height(Length::Fixed(10.0)), scrollable_list]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .padding(14)
        .width(Length::Fixed(300.0))
        .height(Length::Fixed(440.0))
        .style(floating_panel_style(12.0))
        .into()
    }

    fn render_settings_popover(&self) -> Element<'_, EpubMessage> {
        let header = self.render_popover_header("Reading Settings");

        // Font size section
        let dec_btn = button(
            container(text("A-").size(13))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::FillPortion(1))
        .padding([7, 10])
        .style(matte_control_button_style(false))
        .on_press_maybe(if self.font_size > 12.0 {
            Some(EpubMessage::DecreaseFontSize)
        } else {
            None
        });

        let size_readout = container(
            text(format!("{}px", self.font_size.round() as u32))
                .size(13)
                .color(TEXT_PRIMARY),
        )
        .width(Length::FillPortion(1))
        .center_x(Length::Fill)
        .center_y(Length::Fill);

        let inc_btn = button(
            container(text("A+").size(13))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::FillPortion(1))
        .padding([7, 10])
        .style(matte_control_button_style(false))
        .on_press_maybe(if self.font_size < 36.0 {
            Some(EpubMessage::IncreaseFontSize)
        } else {
            None
        });

        let font_section = column![
            text("Font Size").size(12).color(TEXT_MUTED),
            row![dec_btn, size_readout, inc_btn]
                .spacing(6)
                .align_y(alignment::Vertical::Center)
                .width(Length::Fill),
        ]
        .spacing(6)
        .width(Length::Fill);

        // Theme section
        let dark_btn = button(
            container(text("Dark").size(12))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::FillPortion(1))
        .padding([7, 6])
        .style(matte_control_button_style(self.theme == EpubTheme::MatteDark))
        .on_press(EpubMessage::SetTheme(EpubTheme::MatteDark));

        let obsidian_btn = button(
            container(text("Obsidian").size(12))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::FillPortion(1))
        .padding([7, 6])
        .style(matte_control_button_style(self.theme == EpubTheme::Obsidian))
        .on_press(EpubMessage::SetTheme(EpubTheme::Obsidian));

        let sepia_btn = button(
            container(text("Sepia").size(12))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(Length::FillPortion(1))
        .padding([7, 6])
        .style(matte_control_button_style(self.theme == EpubTheme::Sepia))
        .on_press(EpubMessage::SetTheme(EpubTheme::Sepia));

        let theme_section = column![
            text("Theme").size(12).color(TEXT_MUTED),
            row![dark_btn, obsidian_btn, sepia_btn]
                .spacing(6)
                .align_y(alignment::Vertical::Center)
                .width(Length::Fill),
        ]
        .spacing(6)
        .width(Length::Fill);

        container(
            column![
                header,
                Space::with_height(Length::Fixed(10.0)),
                font_section,
                Space::with_height(Length::Fixed(12.0)),
                theme_section,
            ]
            .width(Length::Fill),
        )
        .padding(14)
        .width(Length::Fixed(276.0))
        .style(floating_panel_style(12.0))
        .into()
    }

    fn render_shortcuts_popover(&self) -> Element<'_, EpubMessage> {
        let header = self.render_popover_header("Keyboard Shortcuts");

        let shortcuts: &[(&str, &str)] = &[
            ("Left / Right", "Prev / Next Chapter"),
            ("+ / -", "Font Size"),
            ("T", "Table of Contents"),
            ("S", "Reading Settings"),
            ("H", "Toggle HUD"),
            ("F / F11", "Fullscreen"),
            ("Esc", "Close Panel / Back"),
        ];

        let mut list = column![].spacing(8).width(Length::Fill);
        for &(keys, desc) in shortcuts {
            let keycap = container(text(keys).size(11).color(TEXT_PRIMARY))
                .padding([3, 7])
                .style(|_theme| container::Style {
                    background: Some(iced::Background::Color(KEYCAP_BG)),
                    border: border::Border {
                        color: PANEL_BORDER,
                        width: 1.0,
                        radius: 5.0.into(),
                    },
                    ..container::Style::default()
                });

            let line = row![
                text(desc).size(12).color(ICON_IDLE),
                Space::with_width(Length::Fill),
                keycap,
            ]
            .align_y(alignment::Vertical::Center)
            .width(Length::Fill);

            list = list.push(line);
        }

        container(
            column![header, Space::with_height(Length::Fixed(10.0)), list]
                .width(Length::Fill),
        )
        .padding(14)
        .width(Length::Fixed(276.0))
        .style(floating_panel_style(12.0))
        .into()
    }

    /// Subtle floating progress pill near bottom-right showing `Ch. X / Y` + chapter title snippet.
    fn render_bottom_progress_pill(&self) -> Element<'_, EpubMessage> {
        let snippet = truncate_title(&self.current_chapter_title(), 32);
        let label = format!(
            "Ch. {} / {}  •  {}",
            self.current_spine + 1,
            self.total_spines.max(1),
            snippet
        );

        container(text(label).size(11).color(TEXT_MUTED))
            .padding([5, 11])
            .style(floating_panel_style(8.0))
            .into()
    }

    /// Render the main EpubReader view (distraction-free canvas + floating-rail HUD).
    pub fn view(&self) -> Element<'_, EpubMessage> {
        let canvas_bg = self.theme.palette().canvas_bg;
        let reading_column = self.render_reading_column();

        let canvas_layer = container(reading_column)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| container::Style {
                background: Some(iced::Background::Color(canvas_bg)),
                ..container::Style::default()
            });

        if !self.show_hud {
            return canvas_layer.into();
        }

        let top_row = row![
            Space::with_width(Length::Fill),
            self.render_top_right_chapter_pill(),
        ]
        .width(Length::Fill);

        let rail = self.render_action_rail();
        let middle_row: Element<'_, EpubMessage> = if let Some(popover) = self.active_popover {
            row![
                Space::with_width(Length::Fill),
                self.render_active_popover(popover),
                Space::with_width(Length::Fixed(10.0)),
                rail,
            ]
            .align_y(alignment::Vertical::Top)
            .width(Length::Fill)
            .into()
        } else {
            row![Space::with_width(Length::Fill), rail]
                .align_y(alignment::Vertical::Top)
                .width(Length::Fill)
                .into()
        };

        let bottom_row = row![
            Space::with_width(Length::Fill),
            self.render_bottom_progress_pill(),
        ]
        .width(Length::Fill);

        let hud_overlay = container(
            column![
                top_row,
                Space::with_height(Length::Fixed(8.0)),
                middle_row,
                Space::with_height(Length::Fill),
                bottom_row,
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .padding(14)
        .width(Length::Fill)
        .height(Length::Fill);

        stack![canvas_layer, hud_overlay]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

// ---------------------------------------------------------------------------
// Text & HTML Helpers (Pure Rust, Defensive, Zero Unwraps)
// ---------------------------------------------------------------------------
fn truncate_title(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let take_n = max_chars.saturating_sub(1);
        let head: String = trimmed.chars().take(take_n).collect();
        format!("{}…", head.trim_end())
    }
}

fn strip_html_to_paragraphs(html: &str) -> Vec<String> {
    if html.is_empty() {
        return vec!["This chapter contains no text content.".to_string()];
    }

    let mut result = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut tag_buf = String::new();

    for ch in html.chars() {
        if ch == '<' {
            in_tag = true;
            tag_buf.clear();
        } else if ch == '>' {
            in_tag = false;
            let tag_lower = tag_buf.trim().to_lowercase();
            if tag_lower.starts_with("p")
                || tag_lower.starts_with("/p")
                || tag_lower.starts_with("div")
                || tag_lower.starts_with("/div")
                || tag_lower.starts_with("br")
                || tag_lower.starts_with("h1")
                || tag_lower.starts_with("/h1")
                || tag_lower.starts_with("h2")
                || tag_lower.starts_with("/h2")
                || tag_lower.starts_with("h3")
                || tag_lower.starts_with("/h3")
                || tag_lower.starts_with("li")
                || tag_lower.starts_with("/li")
            {
                result.push('\n');
                result.push('\n');
            }
        } else if in_tag {
            tag_buf.push(ch);
        } else {
            result.push(ch);
        }
    }

    // Decode standard HTML entities
    let decoded = result
        .replace("&nbsp;", " ")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&mdash;", "—")
        .replace("&ndash;", "–")
        .replace("&hellip;", "…");

    let paras: Vec<String> = decoded
        .split("\n\n")
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();

    if paras.is_empty() {
        vec!["This chapter contains no text content.".to_string()]
    } else {
        paras
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn spine_loaded_caches_inline_image_handles_and_clears_on_chapter_change() {
        let mut reader = EpubReader::new(1, 3, 0, Vec::new());

        let spine0 = EpubSpineItem {
            index: 0,
            title: "Illustrated Chapter".to_string(),
            content_html: String::new(),
            text_plain: String::new(),
            blocks: vec![
                EpubContentBlock::Heading {
                    level: 1,
                    text: "Illustrated Chapter".to_string(),
                },
                EpubContentBlock::Paragraph("Opening paragraph.".to_string()),
                EpubContentBlock::Image {
                    key: "img/ch1_fig1.png".to_string(),
                    alt: "A quiet starlit hill".to_string(),
                    bytes: Arc::new(vec![0x89, 0x50, 0x4E, 0x47]),
                },
            ],
        };

        let _ = reader.update(EpubMessage::SpineLoaded(spine0));
        assert!(reader.cached_image_handles.contains_key("img/ch1_fig1.png"));
        let _ = reader.view();

        let _ = reader.update(EpubMessage::NextChapter);
        assert_eq!(reader.current_spine, 1);
        assert!(reader.cached_image_handles.is_empty());
        assert!(reader.current_content.is_none());
    }

    #[test]
    fn popovers_are_mutually_exclusive_and_sync_show_toc() {
        let mut reader = EpubReader::new(1, 5, 0, Vec::new());
        assert!(reader.show_hud);
        assert!(!reader.show_toc);
        assert_eq!(reader.active_popover, None);

        let _ = reader.update(EpubMessage::ToggleToc);
        assert!(reader.show_toc);
        assert_eq!(reader.active_popover, Some(EpubPopover::Toc));
        let _ = reader.view();

        let _ = reader.update(EpubMessage::TogglePopover(EpubPopover::Settings));
        assert!(!reader.show_toc);
        assert_eq!(reader.active_popover, Some(EpubPopover::Settings));
        let _ = reader.view();

        let _ = reader.update(EpubMessage::TogglePopover(EpubPopover::Shortcuts));
        assert_eq!(reader.active_popover, Some(EpubPopover::Shortcuts));
        let _ = reader.view();

        let _ = reader.update(EpubMessage::ClosePopover);
        assert_eq!(reader.active_popover, None);
        assert!(!reader.show_toc);

        let _ = reader.update(EpubMessage::ToggleHud);
        assert!(!reader.show_hud);
        let _ = reader.view();
    }

    #[test]
    fn theme_and_fullscreen_state_transitions() {
        let mut reader = EpubReader::new(1, 2, 0, Vec::new());
        assert_eq!(reader.theme, EpubTheme::MatteDark);
        assert!(!reader.is_fullscreen);

        let _ = reader.update(EpubMessage::SetTheme(EpubTheme::Sepia));
        assert_eq!(reader.theme, EpubTheme::Sepia);
        let _ = reader.view();

        let _ = reader.update(EpubMessage::SetTheme(EpubTheme::Obsidian));
        assert_eq!(reader.theme, EpubTheme::Obsidian);
        let _ = reader.view();

        let _ = reader.update(EpubMessage::ToggleFullscreen);
        assert!(reader.is_fullscreen);
        let _ = reader.view();
    }

    #[test]
    fn content_scroll_id_is_stable_and_supports_snap_to_start() {
        assert_eq!(
            EpubReader::content_scroll_id(),
            scrollable::Id::new("epub-reader-content")
        );
        let _task: Task<EpubMessage> = scrollable::snap_to(
            EpubReader::content_scroll_id(),
            scrollable::RelativeOffset::START,
        );
    }
}
