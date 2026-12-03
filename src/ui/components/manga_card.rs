//! Dense, Cover-First Manga Card Component
//!
//! Inspired by MangaYouKnow, styled in Solstice dark celestial purple theme.
//! Features:
//! - 2:3 aspect ratio cover card with 8px rounded corners
//! - Top subtle dark gradient overlay for truncated 1-line title
//! - Bottom corner unread/chapter count badges in Solstice violet (`+10`, `127`)
//! - Hover state: crisp 1.5px lavender outline + floating quick-action square buttons

use std::time::{SystemTime, UNIX_EPOCH};

use iced::widget::{
    button, column, container, progress_bar, row, stack, text, Space,
};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Font, Length};

use crate::types::{BookMetadata, ContinueReadingItem, MangaItem};
use crate::ui::components::clipped_image::ClippedImage;
use crate::ui::icons;
use crate::ui::theme;

pub const CARD_WIDTH: f32 = 168.0;
pub const CARD_HEIGHT: f32 = 252.0; // 2:3 aspect ratio

pub const DISCOVERY_CARD_WIDTH: f32 = 176.0;
pub const DISCOVERY_COVER_HEIGHT: f32 = 256.0;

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
        ClippedImage::new(iced::widget::image::Handle::from_path(path))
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
        crate::types::format_progress_percent(book.progress_percent)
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
        ClippedImage::new(iced::widget::image::Handle::from_path(path))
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
        ClippedImage::new(iced::widget::image::Handle::from_path(path))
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

// ============================================================================
// RELATIVE TIME FORMATTING (PURE RUST, NO EXTRA CRATES)
// ============================================================================

/// Howard Hinnant's civil-from-epoch algorithm: converts a Gregorian date (Y, M, D)
/// into days since 1970-01-01.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Parses an ISO-8601 timestamp string (e.g. `"2026-12-01T10:30:00+00:00"`,
/// `"2026-12-01T10:30:00Z"`, or with fractional seconds / numeric offset) into unix seconds.
fn parse_iso8601_to_unix_secs(iso: &str) -> Option<i64> {
    let s = iso.trim();
    if s.len() < 19 || !s.is_ascii() {
        return None;
    }

    let b = s.as_bytes();
    if b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b't' && b[10] != b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }

    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let hour: i64 = s[11..13].parse().ok()?;
    let minute: i64 = s[14..16].parse().ok()?;
    let second: i64 = s[17..19].parse().ok()?;

    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }

    let mut rest = &s[19..];
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot.bytes().take_while(|c| c.is_ascii_digit()).count();
        if frac_len == 0 {
            return None;
        }
        rest = &after_dot[frac_len..];
    }

    let tz_offset_secs: i64 = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else {
        let sign = rest.as_bytes().first().and_then(|&c| match c {
            b'+' => Some(1_i64),
            b'-' => Some(-1_i64),
            _ => None,
        })?;
        let tz = &rest[1..];
        let (tz_h, tz_m): (i64, i64) = if tz.len() == 5 && tz.as_bytes()[2] == b':' {
            (tz[0..2].parse().ok()?, tz[3..5].parse().ok()?)
        } else if tz.len() == 4 {
            (tz[0..2].parse().ok()?, tz[2..4].parse().ok()?)
        } else if tz.len() == 2 {
            (tz[0..2].parse().ok()?, 0)
        } else {
            return None;
        };

        if !(0..=23).contains(&tz_h) || !(0..=59).contains(&tz_m) {
            return None;
        }
        sign * (tz_h * 3_600 + tz_m * 60)
    };

    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second - tz_offset_secs)
}

fn format_relative_delta(now_secs: i64, target_secs: i64) -> String {
    if target_secs <= 0 {
        return String::new();
    }
    let diff = (now_secs - target_secs).max(0);
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3_600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3_600)
    } else if diff < 30 * 86_400 {
        format!("{}d ago", diff / 86_400)
    } else if diff < 365 * 86_400 {
        format!("{}mo ago", (diff / (30 * 86_400)).max(1))
    } else {
        format!("{}y ago", (diff / (365 * 86_400)).max(1))
    }
}

/// Formats a unix epoch timestamp (seconds) into a compact relative label
/// (`"just now"`, `"5m ago"`, `"2h ago"`, `"3d ago"`, `"2mo ago"`, `"1y ago"`).
pub fn format_relative_unix_secs(unix_secs: i64) -> String {
    if unix_secs <= 0 {
        return String::new();
    }
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_relative_delta(now_secs, unix_secs)
}

/// Parses an ISO-8601 UTC timestamp string and formats it as a compact relative label.
/// Returns `""` if `None` or unparseable.
pub fn format_relative_time(iso: Option<&str>) -> String {
    let Some(raw) = iso else {
        return String::new();
    };
    let Some(unix_secs) = parse_iso8601_to_unix_secs(raw) else {
        return String::new();
    };
    format_relative_unix_secs(unix_secs)
}

// ============================================================================
// COMIX-STYLE DISCOVERY & CONTINUE READING CARDS
// ============================================================================

fn truncate_text(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if max_chars == 0 {
        return String::new();
    }
    let mut chars = trimmed.chars();
    let collected: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        let shortened: String = trimmed
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        format!("{}…", shortened.trim_end())
    } else {
        collected
    }
}

fn format_status_label(status: &str) -> &'static str {
    match status.trim().to_ascii_lowercase().as_str() {
        "ongoing" => "Ongoing",
        "completed" => "Completed",
        "hiatus" => "Hiatus",
        "cancelled" | "canceled" => "Cancelled",
        _ => "Manga",
    }
}

fn extract_clean_chapter_label(latest_chapter: Option<&str>) -> Option<String> {
    let raw = latest_chapter?.trim();
    if raw.is_empty() || raw.len() >= 20 {
        return None;
    }
    // Reject UUID-like strings (e.g. 36-char MangaDex chapter IDs)
    if raw.bytes().filter(|&b| b == b'-').count() >= 2 {
        return None;
    }
    let cleaned = raw
        .strip_prefix("Ch.")
        .or_else(|| raw.strip_prefix("ch."))
        .or_else(|| raw.strip_prefix("Ch "))
        .or_else(|| raw.strip_prefix("ch "))
        .unwrap_or(raw)
        .trim();
    if cleaned.is_empty() {
        return None;
    }
    Some(format!("Ch. {}", cleaned))
}

fn discovery_card_button(_theme: &iced::Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: theme::TEXT_PRIMARY,
            border: Border {
                color: Color::TRANSPARENT,
                width: 1.0,
                radius: iced::border::Radius::from(theme::RADIUS_CARD),
            },
            shadow: iced::Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(theme::from_hex_alpha(0x252136, 0.55))),
            text_color: Color::WHITE,
            border: Border {
                color: theme::ACCENT_LAVENDER,
                width: 1.0,
                radius: iced::border::Radius::from(theme::RADIUS_CARD),
            },
            shadow: iced::Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(theme::from_hex_alpha(0x1A1726, 0.80))),
            text_color: theme::ACCENT_LAVENDER,
            border: Border {
                color: theme::ACCENT_PURPLE,
                width: 1.0,
                radius: iced::border::Radius::from(theme::RADIUS_CARD),
            },
            shadow: iced::Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: theme::TEXT_MUTED,
            border: Border::default(),
            shadow: iced::Shadow::default(),
        },
    }
}

fn discovery_cover_frame(_theme: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme::BG_CARD)),
        border: Border {
            color: theme::BORDER_SUBTLE,
            width: 1.0,
            radius: iced::border::Radius::from(theme::RADIUS_CARD),
        },
        text_color: Some(theme::TEXT_MUTED),
        shadow: iced::Shadow::default(),
    }
}

fn continue_progress_bar_style(_theme: &iced::Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(theme::from_hex_alpha(0x0A090F, 0.85)),
        bar: Background::Color(theme::ACCENT_PURPLE),
        border: Border::default(),
    }
}

/// Comix-inspired clean discovery card: unobstructed cover art with optional rank & library badges,
/// followed by a crisp below-cover metadata row and 1–2 line truncated title.
pub fn view_discovery_card<'a, Message: 'a + Clone + 'static>(
    manga: &'a MangaItem,
    rank: Option<usize>,
    cached_cover: Option<&'a std::path::Path>,
    on_press: Message,
) -> Element<'a, Message> {
    // 1. Clean unobstructed cover image
    let cover_image: Element<'a, Message> = if let Some(path) = cached_cover {
        ClippedImage::new(iced::widget::image::Handle::from_path(path))
            .content_fit(ContentFit::Cover)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        let placeholder_label = if manga.source.trim().is_empty() {
            "Online"
        } else {
            manga.source.as_str()
        };
        container(
            column![
                icons::icon_globe_colored(30.0, theme::ICON_INACTIVE),
                Space::with_height(Length::Fixed(6.0)),
                text(placeholder_label).size(11).color(theme::TEXT_MUTED),
            ]
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    };

    // 2. Optional top badges (rank in top-left, in-library checkmark in top-right)
    let mut cover_stack = stack![cover_image];

    if rank.is_some() || manga.in_library {
        let left_badge: Element<'a, Message> = if let Some(n) = rank {
            let is_top_three = n <= 3;
            let text_color = if is_top_three {
                theme::ACCENT_LAVENDER
            } else {
                Color::WHITE
            };
            container(
                text(format!("#{}", n))
                    .size(11)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(text_color),
            )
            .padding(iced::Padding {
                top: 3.0,
                bottom: 3.0,
                left: 7.0,
                right: 7.0,
            })
            .style(move |_t| container::Style {
                background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.88))),
                border: Border {
                    color: if is_top_three {
                        theme::ACCENT_LAVENDER
                    } else {
                        theme::BORDER_SUBTLE
                    },
                    width: if is_top_three { 1.25 } else { 1.0 },
                    radius: iced::border::Radius::from(6.0),
                },
                text_color: Some(text_color),
                shadow: iced::Shadow::default(),
            })
            .into()
        } else {
            Space::with_width(Length::Shrink).into()
        };

        let right_badge: Element<'a, Message> = if manga.in_library {
            container(icons::icon_check_colored(11.0, theme::ACCENT_LAVENDER))
                .padding(iced::Padding {
                    top: 4.0,
                    bottom: 4.0,
                    left: 5.0,
                    right: 5.0,
                })
                .style(|_t| container::Style {
                    background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.88))),
                    border: Border {
                        color: theme::ACCENT_VIOLET,
                        width: 1.0,
                        radius: iced::border::Radius::from(6.0),
                    },
                    text_color: Some(theme::ACCENT_LAVENDER),
                    shadow: iced::Shadow::default(),
                })
                .into()
        } else {
            Space::with_width(Length::Shrink).into()
        };

        let top_badges = container(
            row![left_badge, Space::with_width(Length::Fill), right_badge]
                .align_y(Alignment::Center)
                .padding(6),
        )
        .width(Length::Fill);

        cover_stack = cover_stack.push(top_badges);
    }

    let cover_box = container(cover_stack)
        .width(Length::Fixed(DISCOVERY_CARD_WIDTH))
        .height(Length::Fixed(DISCOVERY_COVER_HEIGHT))
        .clip(true)
        .style(discovery_cover_frame);

    // 3. Below-cover compact metadata row + bold 1–2 line truncated title
    let status_label = format_status_label(&manga.status);
    let rel_time = format_relative_time(manga.updated_at.as_deref());
    let (left_meta, right_meta) =
        if let Some(ch_label) = extract_clean_chapter_label(manga.latest_chapter.as_deref()) {
            let right = if !rel_time.is_empty() {
                rel_time
            } else {
                status_label.to_string()
            };
            (ch_label, right)
        } else {
            (status_label.to_string(), rel_time)
        };

    let mut meta_row = row![
        text(left_meta)
            .size(11)
            .color(theme::TEXT_SECONDARY)
            .shaping(text::Shaping::Advanced),
        Space::with_width(Length::Fill),
    ]
    .align_y(Alignment::Center);

    if !right_meta.is_empty() {
        meta_row = meta_row.push(
            text(right_meta)
                .size(11)
                .color(theme::TEXT_MUTED)
                .shaping(text::Shaping::Advanced),
        );
    }

    let display_title = truncate_text(&manga.title, 40);
    let title_block = container(
        text(display_title)
            .size(13)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(theme::TEXT_PRIMARY)
            .line_height(1.25)
            .shaping(text::Shaping::Advanced),
    )
    .width(Length::Fill)
    .height(Length::Fixed(34.0));

    let info_block = container(column![meta_row, title_block].spacing(4))
        .width(Length::Fill)
        .padding(iced::Padding {
            top: 8.0,
            bottom: 4.0,
            left: 2.0,
            right: 2.0,
        });

    button(column![cover_box, info_block].width(Length::Fixed(DISCOVERY_CARD_WIDTH)))
        .width(Length::Fixed(DISCOVERY_CARD_WIDTH))
        .padding(0)
        .style(discovery_card_button)
        .on_press(on_press)
        .into()
}

/// Comix-inspired Continue Reading card with a thin 4px bottom progress bar overlay on the cover,
/// followed by a `Continue <ch>` + relative timestamp row and crisp truncated title.
pub fn view_continue_reading_card<'a, Message: 'a + Clone + 'static>(
    item: &'a ContinueReadingItem,
    cached_cover: Option<&'a std::path::Path>,
    on_press: Message,
) -> Element<'a, Message> {
    let cover_path = cached_cover.or(item.cover_path.as_deref());

    let cover_image: Element<'a, Message> = if let Some(path) = cover_path {
        ClippedImage::new(iced::widget::image::Handle::from_path(path))
            .content_fit(ContentFit::Cover)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    } else {
        container(
            column![
                icons::icon_book_colored(30.0, theme::ICON_INACTIVE),
                Space::with_height(Length::Fixed(6.0)),
                text("Reading").size(11).color(theme::TEXT_MUTED),
            ]
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    };

    let progress = if item.progress_ratio.is_finite() {
        item.progress_ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let progress_overlay = container(
        progress_bar(0.0..=1.0, progress)
            .width(Length::Fill)
            .height(Length::Fixed(4.0))
            .style(continue_progress_bar_style),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_y(iced::alignment::Vertical::Bottom);

    let mut cover_stack = stack![cover_image, progress_overlay];
    let src_trimmed = item.source_id.trim();
    if !src_trimmed.is_empty() && src_trimmed != "mangadex" && item.local_series_id.is_none() {
        let src_badge = container(
            container(
                text(truncate_text(src_trimmed, 14))
                    .size(10)
                    .color(Color::WHITE)
                    .shaping(text::Shaping::Advanced),
            )
            .padding(iced::Padding {
                top: 2.0,
                bottom: 2.0,
                left: 6.0,
                right: 6.0,
            })
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::from_hex_alpha(0x0A090F, 0.88))),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(5.0),
                },
                text_color: Some(Color::WHITE),
                shadow: iced::Shadow::default(),
            }),
        )
        .padding(6)
        .width(Length::Fill);
        cover_stack = cover_stack.push(src_badge);
    }

    let cover_box = container(cover_stack)
        .width(Length::Fixed(DISCOVERY_CARD_WIDTH))
        .height(Length::Fixed(DISCOVERY_COVER_HEIGHT))
        .clip(true)
        .style(discovery_cover_frame);

    let chapter_trimmed = item.last_chapter_label.trim();
    let continue_label = if chapter_trimmed.is_empty() {
        "Continue".to_string()
    } else {
        truncate_text(&format!("Continue {}", chapter_trimmed), 20)
    };
    let rel_time = format_relative_unix_secs(item.updated_at);

    let mut meta_row = row![
        text(continue_label)
            .size(11)
            .color(theme::ACCENT_LAVENDER)
            .shaping(text::Shaping::Advanced),
        Space::with_width(Length::Fill),
    ]
    .align_y(Alignment::Center);

    if !rel_time.is_empty() {
        meta_row = meta_row.push(
            text(rel_time)
                .size(11)
                .color(theme::TEXT_MUTED)
                .shaping(text::Shaping::Advanced),
        );
    }

    let display_title = truncate_text(&item.title, 40);
    let title_block = container(
        text(display_title)
            .size(13)
            .font(Font {
                weight: iced::font::Weight::Semibold,
                ..Font::DEFAULT
            })
            .color(theme::TEXT_PRIMARY)
            .line_height(1.25)
            .shaping(text::Shaping::Advanced),
    )
    .width(Length::Fill)
    .height(Length::Fixed(34.0));

    let info_block = container(column![meta_row, title_block].spacing(4))
        .width(Length::Fill)
        .padding(iced::Padding {
            top: 8.0,
            bottom: 4.0,
            left: 2.0,
            right: 2.0,
        });

    button(column![cover_box, info_block].width(Length::Fixed(DISCOVERY_CARD_WIDTH)))
        .width(Length::Fixed(DISCOVERY_CARD_WIDTH))
        .padding(0)
        .style(discovery_card_button)
        .on_press(on_press)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn civil_from_days(z: i64) -> (i64, u32, u32) {
        let z = z + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = if m <= 2 { y + 1 } else { y };
        (year, m as u32, d as u32)
    }

    fn format_unix_as_iso8601(unix_secs: i64) -> String {
        let days = unix_secs.div_euclid(86_400);
        let rem = unix_secs.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        let hour = rem / 3_600;
        let minute = (rem % 3_600) / 60;
        let second = rem % 60;
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            year, month, day, hour, minute, second
        )
    }

    #[test]
    fn test_format_relative_unix_secs_ranges() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        assert_eq!(format_relative_unix_secs(now - 10), "just now");
        assert_eq!(format_relative_unix_secs(now - 2 * 3_600 - 30), "2h ago");
        assert_eq!(format_relative_unix_secs(now - 3 * 86_400 - 60), "3d ago");
        assert_eq!(format_relative_unix_secs(0), "");
    }

    #[test]
    fn test_format_relative_delta_all_units() {
        let now = 1_800_000_000_i64;
        assert_eq!(format_relative_delta(now, now - 45), "just now");
        assert_eq!(format_relative_delta(now, now - 5 * 60), "5m ago");
        assert_eq!(format_relative_delta(now, now - 2 * 3_600), "2h ago");
        assert_eq!(format_relative_delta(now, now - 3 * 86_400), "3d ago");
        assert_eq!(format_relative_delta(now, now - 65 * 86_400), "2mo ago");
        assert_eq!(format_relative_delta(now, now - 400 * 86_400), "1y ago");
    }

    #[test]
    fn test_parse_iso8601_and_format_relative_time() {
        assert_eq!(parse_iso8601_to_unix_secs("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601_to_unix_secs("2026-12-01T10:30:00+00:00"),
            parse_iso8601_to_unix_secs("2026-12-01T10:30:00Z")
        );
        assert_eq!(
            parse_iso8601_to_unix_secs("2026-12-01T12:30:00+02:00"),
            parse_iso8601_to_unix_secs("2026-12-01T10:30:00Z")
        );
        assert_eq!(format_relative_time(None), "");
        assert_eq!(format_relative_time(Some("invalid")), "");

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let iso_just_now = format_unix_as_iso8601(now - 5);
        let iso_2h = format_unix_as_iso8601(now - 2 * 3_600 - 15);
        let iso_3d = format_unix_as_iso8601(now - 3 * 86_400 - 30);

        assert_eq!(format_relative_time(Some(&iso_just_now)), "just now");
        assert_eq!(format_relative_time(Some(&iso_2h)), "2h ago");
        assert_eq!(format_relative_time(Some(&iso_3d)), "3d ago");
    }

    #[test]
    fn test_local_card_progress_percent_formatting_uses_0_to_100_scale() {
        assert_eq!(crate::types::format_progress_percent(0.0), "0%");
        assert_eq!(crate::types::format_progress_percent(50.0), "50%");
        assert_ne!(crate::types::format_progress_percent(50.0), "5000%");
        assert_eq!(crate::types::format_progress_percent(100.0), "100%");

        let mut book = BookMetadata::new(
            std::path::PathBuf::from("sample.cbz"),
            crate::types::BookFormat::Cbz,
        );
        book.id = Some(1);
        book.total_pages = 0;
        book.progress_percent = 50.0;
        let _card: Element<'_, CardMessage> = view_local_card(&book, false, |m| m);
    }
}
