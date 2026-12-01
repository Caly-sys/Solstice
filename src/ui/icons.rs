//! Crisp Lucide SVG Icon Library for Solstice
//!
//! Replaces all unicode/tofu glyphs with embedded vector SVG icons
//! using `iced::widget::svg`.

use std::sync::OnceLock;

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

fn cached_handle(slot: &'static OnceLock<Handle>, bytes: &'static [u8]) -> Handle {
    slot.get_or_init(|| Handle::from_memory(bytes)).clone()
}

fn svg_icon_handle(handle: Handle, size: f32) -> Svg<'static, Theme> {
    iced::widget::svg(handle)
        .width(size)
        .height(size)
        .style(|_theme, _status| iced::widget::svg::Style {
            color: Some(COLOR_INACTIVE),
        })
}

fn svg_icon_handle_colored(
    handle: Handle,
    size: f32,
    color: Color,
) -> Svg<'static, Theme> {
    iced::widget::svg(handle)
        .width(size)
        .height(size)
        .style(move |_theme, _status| iced::widget::svg::Style {
            color: Some(color),
        })
}

/// Create a themed SVG widget from raw SVG bytes.
/// Defaults to `COLOR_INACTIVE` (#9CA3AF) so icons are never invisible black.
pub fn svg_icon(bytes: &'static [u8], size: f32) -> Svg<'static, Theme> {
    svg_icon_handle(Handle::from_memory(bytes), size)
}

/// Create a colored SVG widget with explicit color override.
pub fn svg_icon_colored(
    bytes: &'static [u8],
    size: f32,
    color: Color,
) -> Svg<'static, Theme> {
    svg_icon_handle_colored(Handle::from_memory(bytes), size, color)
}

macro_rules! cached_icon_pair {
    ($fn_name:ident, $colored_name:ident, $static_name:ident, $bytes:expr) => {
        static $static_name: OnceLock<Handle> = OnceLock::new();

        pub fn $fn_name(size: f32) -> Svg<'static, Theme> {
            svg_icon_handle(cached_handle(&$static_name, $bytes), size)
        }

        pub fn $colored_name(size: f32, color: Color) -> Svg<'static, Theme> {
            svg_icon_handle_colored(cached_handle(&$static_name, $bytes), size, color)
        }
    };
}

// ---------------------------------------------------------------------------
// Convenience Constructors (Handle-cached via OnceLock)
// ---------------------------------------------------------------------------
cached_icon_pair!(icon_home, icon_home_colored, HANDLE_HOME, BYTES_HOME);
cached_icon_pair!(icon_library, icon_library_colored, HANDLE_LIBRARY, BYTES_LIBRARY);
cached_icon_pair!(icon_book, icon_book_colored, HANDLE_BOOK_OPEN, BYTES_BOOK_OPEN);
cached_icon_pair!(icon_heart, icon_heart_colored, HANDLE_HEART, BYTES_HEART);
cached_icon_pair!(icon_download, icon_download_colored, HANDLE_DOWNLOAD, BYTES_DOWNLOAD);
cached_icon_pair!(icon_browse, icon_browse_colored, HANDLE_BROWSE, BYTES_GLOBE);
cached_icon_pair!(icon_globe, icon_globe_colored, HANDLE_GLOBE, BYTES_GLOBE);
cached_icon_pair!(icon_search, icon_search_colored, HANDLE_SEARCH, BYTES_SEARCH);
cached_icon_pair!(icon_history, icon_history_colored, HANDLE_HISTORY, BYTES_HISTORY);
cached_icon_pair!(icon_settings, icon_settings_colored, HANDLE_SETTINGS, BYTES_SETTINGS);
cached_icon_pair!(icon_moon, icon_moon_colored, HANDLE_MOON, BYTES_MOON);
cached_icon_pair!(icon_sun, icon_sun_colored, HANDLE_SUN, BYTES_SUN);
cached_icon_pair!(icon_refresh, icon_refresh_colored, HANDLE_REFRESH, BYTES_REFRESH);
cached_icon_pair!(icon_folder, icon_folder_colored, HANDLE_FOLDER, BYTES_FOLDER);
cached_icon_pair!(icon_info, icon_info_colored, HANDLE_INFO, BYTES_INFO);
cached_icon_pair!(icon_check, icon_check_colored, HANDLE_CHECK, BYTES_CHECK);
cached_icon_pair!(icon_play, icon_play_colored, HANDLE_PLAY, BYTES_PLAY);
cached_icon_pair!(icon_chevron_left, icon_chevron_left_colored, HANDLE_CHEVRON_LEFT, BYTES_CHEVRON_LEFT);
cached_icon_pair!(icon_chevron_right, icon_chevron_right_colored, HANDLE_CHEVRON_RIGHT, BYTES_CHEVRON_RIGHT);
cached_icon_pair!(icon_star, icon_star_colored, HANDLE_STAR, BYTES_STAR);
cached_icon_pair!(icon_sparkles, icon_sparkles_colored, HANDLE_SPARKLES, BYTES_SPARKLES);
cached_icon_pair!(icon_plus, icon_plus_colored, HANDLE_PLUS, BYTES_PLUS);
cached_icon_pair!(icon_x, icon_x_colored, HANDLE_X, BYTES_X);
cached_icon_pair!(icon_pause, icon_pause_colored, HANDLE_PAUSE, BYTES_PAUSE);
cached_icon_pair!(icon_trash, icon_trash_colored, HANDLE_TRASH, BYTES_TRASH);
cached_icon_pair!(icon_arrow_left, icon_arrow_left_colored, HANDLE_ARROW_LEFT, BYTES_ARROW_LEFT);
cached_icon_pair!(icon_sliders, icon_sliders_colored, HANDLE_SLIDERS, BYTES_SLIDERS);
cached_icon_pair!(icon_maximize, icon_maximize_colored, HANDLE_MAXIMIZE, BYTES_MAXIMIZE_2);
cached_icon_pair!(icon_minimize, icon_minimize_colored, HANDLE_MINIMIZE, BYTES_MINIMIZE_2);
cached_icon_pair!(icon_arrow_left_right, icon_arrow_left_right_colored, HANDLE_ARROW_LEFT_RIGHT, BYTES_ARROW_LEFT_RIGHT);
cached_icon_pair!(icon_file, icon_file_colored, HANDLE_FILE, BYTES_FILE);
cached_icon_pair!(icon_minus, icon_minus_colored, HANDLE_MINUS, BYTES_MINUS);
cached_icon_pair!(icon_square, icon_square_colored, HANDLE_SQUARE, BYTES_SQUARE);
cached_icon_pair!(icon_copy, icon_copy_colored, HANDLE_COPY, BYTES_COPY);
cached_icon_pair!(icon_trash_2, icon_trash_2_colored, HANDLE_TRASH_2, BYTES_TRASH_2);
cached_icon_pair!(icon_external_link, icon_external_link_colored, HANDLE_EXTERNAL_LINK, BYTES_EXTERNAL_LINK);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_handles_are_cached_across_calls() {
        let first = cached_handle(&HANDLE_HOME, BYTES_HOME);
        let second = cached_handle(&HANDLE_HOME, BYTES_HOME);
        assert_eq!(first.id(), second.id());
        assert_eq!(first, second);

        let a = cached_handle(&HANDLE_GLOBE, BYTES_GLOBE);
        let b = cached_handle(&HANDLE_SEARCH, BYTES_SEARCH);
        assert_ne!(a.id(), b.id());
    }
}
