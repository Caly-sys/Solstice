use iced::alignment;
use iced::border;
use iced::widget::{
    button, column, container, row, scrollable, text, Space,
};
use iced::{Color, Element, Length, Shadow, Task, Vector};

use crate::types::{EpubSpineItem, TocItem};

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
    0.94,
); // #121124 - semi-transparent celestial glass
pub const BG_DRAWER: Color = Color::from_rgba(
    0x0E as f32 / 255.0,
    0x0D as f32 / 255.0,
    0x1C as f32 / 255.0,
    0.96,
); // sidebar drawer background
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
pub const TEXT_PRIMARY: Color = Color::from_rgb(
    0xF2 as f32 / 255.0,
    0xF2 as f32 / 255.0,
    0xF8 as f32 / 255.0,
); // crisp heading text
pub const TEXT_LAVENDER: Color = Color::from_rgb(
    0xE0 as f32 / 255.0,
    0xDE as f32 / 255.0,
    0xF4 as f32 / 255.0,
); // #E0DEF4 - soft lavender reflow text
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
fn celestial_header_style(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(BG_CELESTIAL_GLASS)),
        border: border::Border {
            color: BORDER_VIOLET,
            width: 1.0,
            radius: border::Radius::default(),
        },
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.5),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 12.0,
        },
        text_color: Some(TEXT_LAVENDER),
    }
}

fn celestial_drawer_style(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(BG_DRAWER)),
        border: border::Border {
            color: BORDER_VIOLET,
            width: 1.0,
            radius: border::Radius::default(),
        },
        shadow: Shadow {
            color: Color::from_rgba8(0, 0, 0, 0.6),
            offset: Vector::new(4.0, 0.0),
            blur_radius: 16.0,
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
                Color::from_rgba8(0x12, 0x11, 0x24, 0.35),
                Color::from_rgba8(0x40, 0x3B, 0x58, 0.20),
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
// EPUB Reader State & Messages
// ---------------------------------------------------------------------------
#[derive(Debug, Clone)]
pub struct EpubReader {
    pub book_id: i64,
    pub total_spines: usize,
    pub current_spine: usize,
    pub toc: Vec<TocItem>,
    pub current_content: Option<EpubSpineItem>,
    pub font_size: f32,
    pub show_toc: bool,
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
}

impl EpubReader {
    /// Create a new EpubReader with default font size (18.0) and clean obsidian theme.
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
        }
    }

    /// Update epub reader state given an EpubMessage.
    pub fn update(&mut self, message: EpubMessage) -> Task<EpubMessage> {
        match message {
            EpubMessage::NextChapter => {
                if self.total_spines > 0 && self.current_spine + 1 < self.total_spines {
                    self.current_spine += 1;
                    self.current_content = None;
                }
            }
            EpubMessage::PrevChapter => {
                if self.current_spine > 0 {
                    self.current_spine -= 1;
                    self.current_content = None;
                }
            }
            EpubMessage::GoToChapter(target) => {
                if self.total_spines > 0 {
                    self.current_spine = target.min(self.total_spines - 1);
                    self.current_content = None;
                    self.show_toc = false; // Close TOC drawer on selection for focus
                }
            }
            EpubMessage::IncreaseFontSize => {
                self.font_size = (self.font_size + 2.0).min(36.0);
            }
            EpubMessage::DecreaseFontSize => {
                self.font_size = (self.font_size - 2.0).max(12.0);
            }
            EpubMessage::ToggleToc => {
                self.show_toc = !self.show_toc;
            }
            EpubMessage::BackToLibrary => {
                // Handled by parent application / router
            }
            EpubMessage::SpineLoaded(item) => {
                if item.index == self.current_spine {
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

    /// Render top navigation bar.
    fn render_top_bar(&self) -> Element<'_, EpubMessage> {
        let back_btn = button(
            row![
                crate::ui::icons::icon_arrow_left_colored(14.0, ACCENT_PURPLE),
                text("Back").size(14).color(TEXT_LAVENDER),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 12])
        .style(celestial_button_style(false))
        .on_press(EpubMessage::BackToLibrary);

        let toc_btn = button(
            row![
                crate::ui::icons::icon_book_colored(13.0, TEXT_LAVENDER),
                text("Contents").size(13).color(TEXT_LAVENDER),
            ]
            .spacing(6)
            .align_y(alignment::Vertical::Center),
        )
        .padding([6, 12])
        .style(celestial_button_style(self.show_toc))
        .on_press(EpubMessage::ToggleToc);

        let chapter_indicator = text(format!(
            "{}  •  {}/{}",
            self.current_chapter_title(),
            self.current_spine + 1,
            self.total_spines
        ))
        .size(13)
        .color(TEXT_MUTED);

        // Font size controls
        let dec_font_btn = button(text("A-").size(13))
            .padding([6, 10])
            .style(celestial_button_style(false))
            .on_press(EpubMessage::DecreaseFontSize);

        let font_label = text(format!("{}px", self.font_size as u32))
            .size(12)
            .color(TEXT_MUTED);

        let inc_font_btn = button(text("A+").size(13))
            .padding([6, 10])
            .style(celestial_button_style(false))
            .on_press(EpubMessage::IncreaseFontSize);

        let font_controls = row![dec_font_btn, font_label, inc_font_btn,]
            .spacing(8)
            .align_y(alignment::Vertical::Center);

        container(
            row![
                row![back_btn, toc_btn]
                    .spacing(8)
                    .align_y(alignment::Vertical::Center),
                Space::with_width(Length::Fill),
                chapter_indicator,
                Space::with_width(Length::Fill),
                font_controls,
            ]
            .spacing(12)
            .align_y(alignment::Vertical::Center)
            .width(Length::Fill),
        )
        .padding([8, 16])
        .width(Length::Fill)
        .style(celestial_header_style)
        .into()
    }

    /// Render collapsible table of contents sidebar drawer.
    fn render_toc_drawer(&self) -> Element<'_, EpubMessage> {
        let title_row = row![
            text("Table of Contents").size(16).color(TEXT_PRIMARY),
            Space::with_width(Length::Fill),
            button(crate::ui::icons::icon_x_colored(13.0, TEXT_MUTED))
                .padding([4, 8])
                .style(celestial_button_style(false))
                .on_press(EpubMessage::ToggleToc),
        ]
        .align_y(alignment::Vertical::Center)
        .width(Length::Fill);

        let mut list_col = column![].spacing(4).width(Length::Fill);

        if !self.toc.is_empty() {
            for item in &self.toc {
                let is_active = item.target_index == self.current_spine;
                let indent_pad = (item.level as u16 * 14).min(56);

                let item_btn = button(
                    text(&item.title)
                        .size(13)
                        .color(if is_active { Color::WHITE } else { TEXT_LAVENDER }),
                )
                .padding([6, 10 + indent_pad])
                .width(Length::Fill)
                .style(celestial_button_style(is_active))
                .on_press(EpubMessage::GoToChapter(item.target_index));

                list_col = list_col.push(item_btn);
            }
        } else {
            // Generate entries for each spine if no explicit TOC is available
            for idx in 0..self.total_spines {
                let is_active = idx == self.current_spine;
                let item_btn = button(
                    text(format!("Section {}", idx + 1))
                        .size(13)
                        .color(if is_active { Color::WHITE } else { TEXT_LAVENDER }),
                )
                .padding([6, 12])
                .width(Length::Fill)
                .style(celestial_button_style(is_active))
                .on_press(EpubMessage::GoToChapter(idx));

                list_col = list_col.push(item_btn);
            }
        }

        let scrollable_list = scrollable(list_col)
            .width(Length::Fill)
            .height(Length::Fill);

        container(
            column![title_row, Space::with_height(Length::Fixed(12.0)), scrollable_list,]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .padding(16)
        .width(Length::Fixed(300.0))
        .height(Length::Fill)
        .style(celestial_drawer_style)
        .into()
    }

    /// Render the reflowable reading column.
    fn render_reading_column(&self) -> Element<'_, EpubMessage> {
        let paragraphs = self.parse_paragraphs();

        let mut article_col = column![]
            .max_width(750.0)
            .spacing(16)
            .width(Length::Fill);

        // Chapter heading
        let chapter_title = self.current_chapter_title();
        let heading = column![
            text(chapter_title)
                .size((self.font_size * 1.5).round())
                .color(TEXT_PRIMARY),
            container(Space::with_height(Length::Fixed(2.0)))
                .width(Length::Fixed(80.0))
                .style(|_theme| container::Style {
                    background: Some(iced::Background::Color(ACCENT_PURPLE)),
                    ..container::Style::default()
                }),
        ]
        .spacing(8);

        article_col = article_col.push(heading);
        article_col = article_col.push(Space::with_height(Length::Fixed(12.0)));

        // Reflowable paragraphs with generous celestial line-height
        for p in paragraphs {
            article_col = article_col.push(
                text(p)
                    .size(self.font_size)
                    .line_height(1.75)
                    .color(TEXT_LAVENDER),
            );
        }

        // Bottom Chapter navigation footer
        let prev_chapter_btn = button(
            row![
                crate::ui::icons::icon_chevron_left_colored(13.0, TEXT_LAVENDER),
                text("Previous Chapter").size(13),
            ]
            .spacing(4)
            .align_y(alignment::Vertical::Center),
        )
        .padding([8, 16])
        .style(celestial_button_style(false))
        .on_press_maybe(if self.current_spine > 0 {
            Some(EpubMessage::PrevChapter)
        } else {
            None
        });

        let next_chapter_btn = button(
            row![
                text("Next Chapter").size(13),
                crate::ui::icons::icon_chevron_right_colored(13.0, TEXT_LAVENDER),
            ]
            .spacing(4)
            .align_y(alignment::Vertical::Center),
        )
        .padding([8, 16])
        .style(celestial_button_style(false))
        .on_press_maybe(if self.current_spine + 1 < self.total_spines {
            Some(EpubMessage::NextChapter)
        } else {
            None
        });

        let chapter_count_badge = text(format!(
            "Chapter {} of {}",
            self.current_spine + 1,
            self.total_spines
        ))
        .size(13)
        .color(TEXT_MUTED);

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
        article_col = article_col.push(Space::with_height(Length::Fixed(48.0)));

        // Centered inside scrollable viewport
        let centered_article = container(article_col)
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding([24, 32]);

        scrollable(centered_article)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    /// Render the main EpubReader view.
    pub fn view(&self) -> Element<'_, EpubMessage> {
        let top_bar = self.render_top_bar();
        let reading_column = self.render_reading_column();

        let reader_area: Element<'_, EpubMessage> = if self.show_toc {
            let toc_drawer = self.render_toc_drawer();
            row![toc_drawer, reading_column,]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            reading_column
        };

        container(
            column![top_bar, reader_area,]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_theme| container::Style {
            background: Some(iced::Background::Color(BG_OBSIDIAN)),
            ..container::Style::default()
        })
        .into()
    }
}

// ---------------------------------------------------------------------------
// HTML Stripper Helper (Pure Rust, Defensive, Zero Unwraps)
// ---------------------------------------------------------------------------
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
