//! Dense, Cover-First Manga Card Component
//!
//! Inspired by MangaYouKnow, styled in Solstice dark celestial purple theme.
//! Features:
//! - 2:3 aspect ratio cover card with 8px rounded corners
//! - Top subtle dark gradient overlay for truncated 1-line title
//! - Bottom corner unread/chapter count badges in Solstice violet (`+10`, `127`)
//! - Hover state: crisp 1.5px lavender outline + floating quick-action square buttons

use iced::widget::{
    button, column, container, row, stack, text, Image, Space,
};
use iced::{Alignment, Background, Border, ContentFit, Element, Length};

use crate::types::{BookMetadata, MangaItem};
use crate::ui::icons;
use crate::ui::theme;

pub const CARD_WIDTH: f32 = 168.0;
pub const CARD_HEIGHT: f32 = 252.0; // 2:3 aspect ratio

/// Subtle top-down dark linear gradient scrim behind card titles for crisp legibility over bright covers.
fn top_title_scrim_style(_t: &iced::Theme) -> container::Style {
    let gradient = iced::gradient::Linear::new(iced::Radians(std::f32::consts::PI))
        .add_stop(0.0, theme::from_hex_alpha(0x0A090F, 0.88))
        .add_stop(0.62, theme::from_hex_alpha(0x0A090F, 0.55))
        .add_stop(1.0, theme::from_hex_alpha(0x0A090F, 0.0));

    container::Style {
        background: Some(Background::Gradient(iced::Gradient::Linear(gradient))),
        border: Border::default(),
        text_color: Some(iced::Color::WHITE),
        shadow: iced::Shadow::default(),
    }
}

#[derive(Debug, Clone)]
pub enum CardMessage {
    OpenBook(i64),
    OpenOnline(String),
    MarkRead(i64),
    OpenDetails(i64),
    ReadNow(i64),
    ToggleFavorite(i64),
}

/// Renders a local library book card.
pub fn view_local_card<'a, Message: 'a + Clone + 'static>(
    book: &'a BookMetadata,
    is_hovered: bool,
    on_message: impl Fn(CardMessage) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let book_id = book.id.unwrap_or(0);

    // 1. Cover Layer
    let cover_view: Element<'a, Message> = if let Some(ref path) = book.cover_path {
        Image::new(iced::widget::image::Handle::from_path(path))
            .content_fit(ContentFit::Cover)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        container(
            column![
                icons::icon_sparkles_colored(32.0, theme::ICON_INACTIVE),
                Space::with_height(Length::Fixed(6.0)),
                text("Local")
                    .size(11)
                    .color(theme::TEXT_MUTED),
            ]
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::BG_CARD)),
            border: Border::default(),
            text_color: Some(theme::TEXT_MUTED),
            shadow: iced::Shadow::default(),
        })
        .into()
    };

    // 2. Top Dark Gradient Fade Overlay with Truncated 1-line Title
    let top_overlay = container(
        row![
            text(&book.title)
                .size(12)
                .color(iced::Color::WHITE)
                .line_height(1.2)
                .shaping(text::Shaping::Advanced)
        ]
        .padding(iced::Padding {
            top: 8.0,
            bottom: 18.0,
            left: 8.0,
            right: 8.0,
        }),
    )
    .width(Length::Fill)
    .style(top_title_scrim_style);

    // 3. Bottom Layer: Unread / Chapter count badges in Solstice Violet + Quick Actions on hover
    let format_badge = container(
        text(book.format.as_str())
            .size(10)
            .color(theme::TEXT_SECONDARY),
    )
    .padding(iced::Padding {
        top: 2.0,
        bottom: 2.0,
        left: 5.0,
        right: 5.0,
    })
    .style(|_t| container::Style {
        background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.85))),
        border: Border {
            color: theme::BORDER_SUBTLE,
            width: 1.0,
            radius: iced::border::Radius::from(theme::RADIUS_BADGE),
        },
        text_color: Some(theme::TEXT_SECONDARY),
        shadow: iced::Shadow::default(),
    });

    let count_text = if book.total_pages > 0 {
        format!("{}/{}", book.last_page + 1, book.total_pages)
    } else {
        format!("{}%", (book.progress_percent * 100.0) as u32)
    };

    let progress_badge = container(
        text(count_text)
            .size(10)
            .color(theme::ACCENT_LAVENDER),
    )
    .padding(iced::Padding {
        top: 2.0,
        bottom: 2.0,
        left: 6.0,
        right: 6.0,
    })
    .style(theme::badge_violet_container);

    let bottom_badges = row![
        format_badge,
        Space::with_width(Length::Fill),
        progress_badge,
    ]
    .align_y(Alignment::Center)
    .padding(iced::Padding {
        top: 0.0,
        bottom: 6.0,
        left: 6.0,
        right: 6.0,
    });

    // Quick-action hover bar
    let quick_actions = row![
        button(icons::icon_check(13.0))
            .style(theme::quick_action_button)
            .padding(4)
            .on_press(on_message(CardMessage::MarkRead(book_id))),
        button(icons::icon_info(13.0))
            .style(theme::quick_action_button)
            .padding(4)
            .on_press(on_message(CardMessage::OpenDetails(book_id))),
        button(icons::icon_heart(13.0))
            .style(theme::quick_action_button)
            .padding(4)
            .on_press(on_message(CardMessage::ToggleFavorite(book_id))),
        button(icons::icon_play(13.0))
            .style(theme::quick_action_button)
            .padding(4)
            .on_press(on_message(CardMessage::ReadNow(book_id))),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    let bottom_overlay = container(
        column![
            if is_hovered {
                column![
                    container(quick_actions).center_x(Length::Fill),
                    Space::with_height(Length::Fixed(4.0)),
                ]
            } else {
                column![]
            },
            bottom_badges,
        ]
    )
    .width(Length::Fill)
    .style(|_t| container::Style {
        background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.75))),
        border: Border::default(),
        text_color: Some(theme::TEXT_PRIMARY),
        shadow: iced::Shadow::default(),
    });

    let card_content = stack![
        cover_view,
        top_overlay,
        container(bottom_overlay)
            .height(Length::Fill)
            .align_y(iced::alignment::Vertical::Bottom),
    ];

    button(card_content)
        .width(Length::Fixed(CARD_WIDTH))
        .height(Length::Fixed(CARD_HEIGHT))
        .style(if is_hovered {
            theme::card_button_selected
        } else {
            theme::card_button
        })
        .padding(0)
        .on_press(on_message(CardMessage::OpenBook(book_id)))
        .into()
}

/// Renders an online MangaDex browse item card.
pub fn view_online_card<'a, Message: 'a + Clone + 'static>(
    manga: &'a MangaItem,
    is_hovered: bool,
    cached_cover: Option<&'a std::path::Path>,
    on_message: impl Fn(CardMessage) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let manga_id = manga.id.clone();

    // 1. Cover Layer
    let cover_view: Element<'a, Message> = if let Some(path) = cached_cover {
        Image::new(iced::widget::image::Handle::from_path(path))
            .content_fit(ContentFit::Cover)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        container(
            column![
                icons::icon_globe_colored(32.0, theme::ICON_INACTIVE),
                Space::with_height(Length::Fixed(6.0)),
                text("MangaDex")
                    .size(11)
                    .color(theme::TEXT_MUTED),
            ]
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::BG_CARD)),
            border: Border::default(),
            text_color: Some(theme::TEXT_MUTED),
            shadow: iced::Shadow::default(),
        })
        .into()
    };

    // 2. Top Dark Gradient Fade Overlay with Truncated 1-line Title and Author Subtitle
    let mut top_col = column![
        text(&manga.title)
            .size(12)
            .color(iced::Color::WHITE)
            .line_height(1.2)
            .shaping(text::Shaping::Advanced),
    ];

    if let Some(ref author) = manga.author {
        if !author.trim().is_empty() {
            top_col = top_col.push(
                text(author)
                    .size(10)
                    .color(theme::TEXT_SECONDARY)
                    .shaping(text::Shaping::Advanced),
            );
        }
    }

    let top_overlay = container(
        top_col.padding(iced::Padding {
            top: 8.0,
            bottom: 16.0,
            left: 8.0,
            right: 8.0,
        })
    )
    .width(Length::Fill)
    .style(top_title_scrim_style);

    // 3. Bottom Layer: MangaDex badge + Status Badge (NO raw UUIDs!)
    let source_badge = container(
        text("MangaDex")
            .size(10)
            .color(theme::ACCENT_LAVENDER),
    )
    .padding(iced::Padding {
        top: 2.0,
        bottom: 2.0,
        left: 5.0,
        right: 5.0,
    })
    .style(theme::badge_violet_container);

    let formatted_status = match manga.status.to_lowercase().as_str() {
        "ongoing" => "Ongoing",
        "completed" => "Completed",
        "hiatus" => "Hiatus",
        "cancelled" => "Cancelled",
        _ => "Manga",
    };

    let status_badge = container(
        text(formatted_status)
            .size(10)
            .color(theme::TEXT_SECONDARY),
    )
    .padding(iced::Padding {
        top: 2.0,
        bottom: 2.0,
        left: 5.0,
        right: 5.0,
    })
    .style(|_t| container::Style {
        background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.85))),
        border: Border {
            color: theme::BORDER_SUBTLE,
            width: 1.0,
            radius: iced::border::Radius::from(theme::RADIUS_BADGE),
        },
        text_color: Some(theme::TEXT_SECONDARY),
        shadow: iced::Shadow::default(),
    });

    let bottom_overlay = container(
        row![
            source_badge,
            Space::with_width(Length::Fill),
            status_badge,
        ]
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            top: 0.0,
            bottom: 6.0,
            left: 6.0,
            right: 6.0,
        }),
    )
    .width(Length::Fill)
    .style(|_t| container::Style {
        background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.75))),
        border: Border::default(),
        text_color: Some(theme::TEXT_PRIMARY),
        shadow: iced::Shadow::default(),
    });

    let card_content = stack![
        cover_view,
        top_overlay,
        container(bottom_overlay)
            .height(Length::Fill)
            .align_y(iced::alignment::Vertical::Bottom),
    ];

    button(card_content)
        .width(Length::Fixed(CARD_WIDTH))
        .height(Length::Fixed(CARD_HEIGHT))
        .style(if is_hovered {
            theme::card_button_selected
        } else {
            theme::card_button
        })
        .padding(0)
        .on_press(on_message(CardMessage::OpenOnline(manga_id)))
        .into()
}

/// Renders a local series card with chapter count badge, cover, and optional quick delete action.
pub fn view_series_card_with_delete<'a, Message: 'a + Clone + 'static>(
    series: &'a crate::db::SeriesWithChapters,
    is_hovered: bool,
    on_press: Message,
    on_delete: Option<Message>,
) -> Element<'a, Message> {
    // 1. Cover Layer
    let cover_view: Element<'a, Message> = if let Some(ref path) = series.series.cover_path {
        Image::new(iced::widget::image::Handle::from_path(path))
            .content_fit(ContentFit::Cover)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        container(
            column![
                icons::icon_sparkles_colored(32.0, theme::ICON_INACTIVE),
                Space::with_height(Length::Fixed(6.0)),
                text("Series")
                    .size(11)
                    .color(theme::TEXT_MUTED),
            ]
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::BG_CARD)),
            border: Border::default(),
            text_color: Some(theme::TEXT_MUTED),
            shadow: iced::Shadow::default(),
        })
        .into()
    };

    // 2. Top Dark Gradient Fade Overlay with Truncated Title
    let top_overlay = container(
        row![
            text(&series.series.title)
                .size(12)
                .color(iced::Color::WHITE)
                .line_height(1.2)
                .shaping(text::Shaping::Advanced)
        ]
        .padding(iced::Padding {
            top: 8.0,
            bottom: 18.0,
            left: 8.0,
            right: 8.0,
        }),
    )
    .width(Length::Fill)
    .style(top_title_scrim_style);

    // 3. Bottom Layer: Chapter count badge in Solstice Violet + Favorite indicator
    let ch_count = series.chapters.len();
    let count_text = if ch_count == 1 {
        "1 Ch".to_string()
    } else {
        format!("{} Ch", ch_count)
    };

    let count_badge = container(
        text(count_text)
            .size(10)
            .color(iced::Color::WHITE),
    )
    .padding(iced::Padding {
        top: 2.0,
        bottom: 2.0,
        left: 6.0,
        right: 6.0,
    })
    .style(|_t| container::Style {
        background: Some(Background::Color(theme::ACCENT_PURPLE)),
        border: Border {
            color: theme::BORDER_VIOLET_BRIGHT,
            width: 1.0,
            radius: iced::border::Radius::from(theme::RADIUS_BADGE),
        },
        text_color: Some(iced::Color::WHITE),
        shadow: iced::Shadow::default(),
    });

    let right_badge: Element<'a, Message> = if series.series.is_favorite {
        container(icons::icon_heart_colored(11.0, theme::ACCENT_LAVENDER))
            .padding(iced::Padding {
                top: 3.0,
                bottom: 3.0,
                left: 5.0,
                right: 5.0,
            })
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.85))),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_BADGE),
                },
                text_color: Some(theme::ACCENT_LAVENDER),
                shadow: iced::Shadow::default(),
            })
            .into()
    } else {
        Space::with_width(Length::Shrink).into()
    };

    let delete_action: Element<'a, Message> = if let Some(msg) = on_delete {
        if is_hovered {
            button(icons::icon_trash_2_colored(11.0, theme::ACCENT_DANGER))
                .style(theme::quick_action_button)
                .padding(iced::Padding {
                    top: 2.0,
                    bottom: 2.0,
                    left: 4.0,
                    right: 4.0,
                })
                .on_press(msg)
                .into()
        } else {
            Space::with_width(Length::Shrink).into()
        }
    } else {
        Space::with_width(Length::Shrink).into()
    };

    let bottom_overlay = container(
        row![
            count_badge,
            Space::with_width(Length::Fill),
            delete_action,
            Space::with_width(Length::Fixed(4.0)),
            right_badge,
        ]
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            top: 0.0,
            bottom: 6.0,
            left: 6.0,
            right: 6.0,
        }),
    )
    .width(Length::Fill)
    .style(|_t| container::Style {
        background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.75))),
        border: Border::default(),
        text_color: Some(theme::TEXT_PRIMARY),
        shadow: iced::Shadow::default(),
    });

    let card_content = stack![
        cover_view,
        top_overlay,
        container(bottom_overlay)
            .height(Length::Fill)
            .align_y(iced::alignment::Vertical::Bottom),
    ];

    button(card_content)
        .width(Length::Fixed(CARD_WIDTH))
        .height(Length::Fixed(CARD_HEIGHT))
        .style(if is_hovered {
            theme::card_button_selected
        } else {
            theme::card_button
        })
        .padding(0)
        .on_press(on_press)
        .into()
}

/// Renders a series card with optional quick delete action.
pub fn view_series_card<'a, Message: 'a + Clone + 'static>(
    series: &'a crate::db::SeriesWithChapters,
    is_hovered: bool,
    on_press: Message,
) -> Element<'a, Message> {
    view_series_card_with_delete(series, is_hovered, on_press, None)
}
