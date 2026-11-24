//! Crisp Lucide SVG Icon Library for Solstice
//!
//! Replaces all unicode/tofu glyphs with embedded vector SVG icons
//! using `iced::widget::svg`.

use iced::widget::svg::{Handle, Svg};
use iced::{Color, Theme};

pub const BYTES_LIBRARY: &[u8] = include_bytes!("../../assets/icons/library.svg");
pub const BYTES_BOOK_OPEN: &[u8] = include_bytes!("../../assets/icons/book-open.svg");
pub const BYTES_HEART: &[u8] = include_bytes!("../../assets/icons/heart.svg");
pub const BYTES_DOWNLOAD: &[u8] = include_bytes!("../../assets/icons/download.svg");
pub const BYTES_GLOBE: &[u8] = include_bytes!("../../assets/icons/globe.svg");
pub const BYTES_SEARCH: &[u8] = include_bytes!("../../assets/icons/search.svg");
pub const BYTES_HISTORY: &[u8] = include_bytes!("../../assets/icons/history.svg");
pub const BYTES_SETTINGS: &[u8] = include_bytes!("../../assets/icons/settings.svg");
pub const BYTES_MOON: &[u8] = include_bytes!("../../assets/icons/moon.svg");
pub const BYTES_SUN: &[u8] = include_bytes!("../../assets/icons/sun.svg");
pub const BYTES_REFRESH: &[u8] = include_bytes!("../../assets/icons/refresh-cw.svg");
pub const BYTES_FOLDER: &[u8] = include_bytes!("../../assets/icons/folder.svg");
pub const BYTES_INFO: &[u8] = include_bytes!("../../assets/icons/info.svg");
pub const BYTES_CHECK: &[u8] = include_bytes!("../../assets/icons/check.svg");
pub const BYTES_PLAY: &[u8] = include_bytes!("../../assets/icons/play.svg");
pub const BYTES_CHEVRON_LEFT: &[u8] = include_bytes!("../../assets/icons/chevron-left.svg");
pub const BYTES_CHEVRON_RIGHT: &[u8] = include_bytes!("../../assets/icons/chevron-right.svg");
pub const BYTES_STAR: &[u8] = include_bytes!("../../assets/icons/star.svg");
pub const BYTES_SPARKLES: &[u8] = include_bytes!("../../assets/icons/sparkles.svg");
pub const BYTES_PLUS: &[u8] = include_bytes!("../../assets/icons/plus.svg");
pub const BYTES_X: &[u8] = include_bytes!("../../assets/icons/x.svg");
pub const BYTES_PAUSE: &[u8] = include_bytes!("../../assets/icons/pause.svg");
pub const BYTES_TRASH: &[u8] = include_bytes!("../../assets/icons/trash.svg");
pub const BYTES_ARROW_LEFT: &[u8] = include_bytes!("../../assets/icons/arrow-left.svg");
pub const BYTES_SLIDERS: &[u8] = include_bytes!("../../assets/icons/sliders.svg");
pub const BYTES_HOME: &[u8] = include_bytes!("../../assets/icons/home.svg");
pub const BYTES_MAXIMIZE_2: &[u8] = include_bytes!("../../assets/icons/maximize-2.svg");
pub const BYTES_MINIMIZE_2: &[u8] = include_bytes!("../../assets/icons/minimize-2.svg");
pub const BYTES_ARROW_LEFT_RIGHT: &[u8] = include_bytes!("../../assets/icons/arrow-left-right.svg");
pub const BYTES_FILE: &[u8] = include_bytes!("../../assets/icons/file.svg");
pub const BYTES_MINUS: &[u8] = include_bytes!("../../assets/icons/minus.svg");
pub const BYTES_SQUARE: &[u8] = include_bytes!("../../assets/icons/square.svg");
pub const BYTES_COPY: &[u8] = include_bytes!("../../assets/icons/copy.svg");
pub const BYTES_TRASH_2: &[u8] = include_bytes!("../../assets/icons/trash-2.svg");
pub const BYTES_EXTERNAL_LINK: &[u8] = include_bytes!("../../assets/icons/external-link.svg");

// ---------------------------------------------------------------------------
// Standard Icon Palette
// ---------------------------------------------------------------------------
/// #9CA3AF - Soft cool gray for inactive/neutral icons
pub const COLOR_INACTIVE: Color = Color { r: 0.612, g: 0.639, b: 0.686, a: 1.0 };
/// #FFFFFF - Crisp white for active/selected/primary button icons
pub const COLOR_ACTIVE: Color = Color::WHITE;
/// #C4B5FD - Bright celestial lavender highlight
pub const COLOR_LAVENDER: Color = Color { r: 0.769, g: 0.710, b: 0.992, a: 1.0 };

/// Create a themed SVG widget from raw SVG bytes.
/// Defaults to `COLOR_INACTIVE` (#9CA3AF) so icons are never invisible black.
pub fn svg_icon(bytes: &'static [u8], size: f32) -> Svg<'static, Theme> {
    iced::widget::svg(Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .style(|_theme, _status| iced::widget::svg::Style {
            color: Some(COLOR_INACTIVE),
        })
}

/// Create a colored SVG widget with explicit color override.
pub fn svg_icon_colored(
    bytes: &'static [u8],
    size: f32,
    color: Color,
) -> Svg<'static, Theme> {
    iced::widget::svg(Handle::from_memory(bytes))
        .width(size)
        .height(size)
        .style(move |_theme, _status| iced::widget::svg::Style {
            color: Some(color),
        })
}

// ---------------------------------------------------------------------------
// Convenience Constructors
// ---------------------------------------------------------------------------
pub fn icon_home(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_HOME, size)
}

pub fn icon_home_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_HOME, size, color)
}

pub fn icon_library(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_LIBRARY, size)
}

pub fn icon_library_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_LIBRARY, size, color)
}

pub fn icon_book(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_BOOK_OPEN, size)
}

pub fn icon_book_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_BOOK_OPEN, size, color)
}

pub fn icon_heart(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_HEART, size)
}

pub fn icon_heart_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_HEART, size, color)
}

pub fn icon_download(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_DOWNLOAD, size)
}

pub fn icon_download_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_DOWNLOAD, size, color)
}

pub fn icon_browse(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_GLOBE, size)
}

pub fn icon_browse_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_GLOBE, size, color)
}

pub fn icon_globe(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_GLOBE, size)
}

pub fn icon_globe_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_GLOBE, size, color)
}

pub fn icon_search(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_SEARCH, size)
}

pub fn icon_search_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_SEARCH, size, color)
}

pub fn icon_history(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_HISTORY, size)
}

pub fn icon_history_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_HISTORY, size, color)
}

pub fn icon_settings(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_SETTINGS, size)
}

pub fn icon_settings_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_SETTINGS, size, color)
}

pub fn icon_moon(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_MOON, size)
}

pub fn icon_moon_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_MOON, size, color)
}

pub fn icon_sun(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_SUN, size)
}

pub fn icon_sun_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_SUN, size, color)
}

pub fn icon_refresh(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_REFRESH, size)
}

pub fn icon_refresh_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_REFRESH, size, color)
}

pub fn icon_folder(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_FOLDER, size)
}

pub fn icon_folder_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_FOLDER, size, color)
}

pub fn icon_info(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_INFO, size)
}

pub fn icon_info_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_INFO, size, color)
}

pub fn icon_check(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_CHECK, size)
}

pub fn icon_check_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_CHECK, size, color)
}

pub fn icon_play(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_PLAY, size)
}

pub fn icon_play_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_PLAY, size, color)
}

pub fn icon_chevron_left(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_CHEVRON_LEFT, size)
}

pub fn icon_chevron_left_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_CHEVRON_LEFT, size, color)
}

pub fn icon_chevron_right(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_CHEVRON_RIGHT, size)
}

pub fn icon_chevron_right_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_CHEVRON_RIGHT, size, color)
}

pub fn icon_star(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_STAR, size)
}

pub fn icon_star_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_STAR, size, color)
}

pub fn icon_sparkles(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_SPARKLES, size)
}

pub fn icon_sparkles_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_SPARKLES, size, color)
}

pub fn icon_plus(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_PLUS, size)
}

pub fn icon_plus_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_PLUS, size, color)
}

pub fn icon_x(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_X, size)
}

pub fn icon_x_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_X, size, color)
}

pub fn icon_pause(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_PAUSE, size)
}

pub fn icon_pause_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_PAUSE, size, color)
}

pub fn icon_trash(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_TRASH, size)
}

pub fn icon_trash_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_TRASH, size, color)
}

pub fn icon_arrow_left(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_ARROW_LEFT, size)
}

pub fn icon_arrow_left_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_ARROW_LEFT, size, color)
}

pub fn icon_sliders(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_SLIDERS, size)
}

pub fn icon_sliders_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_SLIDERS, size, color)
}

pub fn icon_maximize(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_MAXIMIZE_2, size)
}

pub fn icon_maximize_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_MAXIMIZE_2, size, color)
}

pub fn icon_minimize(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_MINIMIZE_2, size)
}

pub fn icon_minimize_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_MINIMIZE_2, size, color)
}

pub fn icon_arrow_left_right(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_ARROW_LEFT_RIGHT, size)
}

pub fn icon_arrow_left_right_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_ARROW_LEFT_RIGHT, size, color)
}

pub fn icon_file(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_FILE, size)
}

pub fn icon_file_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_FILE, size, color)
}

pub fn icon_minus(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_MINUS, size)
}

pub fn icon_minus_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_MINUS, size, color)
}

pub fn icon_square(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_SQUARE, size)
}

pub fn icon_square_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_SQUARE, size, color)
}

pub fn icon_copy(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_COPY, size)
}

pub fn icon_copy_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_COPY, size, color)
}

pub fn icon_trash_2(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_TRASH_2, size)
}

pub fn icon_trash_2_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_TRASH_2, size, color)
}

pub fn icon_external_link(size: f32) -> Svg<'static, Theme> {
    svg_icon(BYTES_EXTERNAL_LINK, size)
}

pub fn icon_external_link_colored(size: f32, color: Color) -> Svg<'static, Theme> {
    svg_icon_colored(BYTES_EXTERNAL_LINK, size, color)
}
