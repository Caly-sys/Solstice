//! Solstice Celestial Purple Theme
//!
//! Exquisitely crafted dark celestial theme matching obsidian-indigo depths,
//! glowing violet accents, frosted glass cards, and crisp typography.
//! Strict rule: slightly rounded square buttons (radius ~5px), NEVER pill buttons.

use iced::border::Radius;
use iced::widget::{button, container, pick_list, progress_bar, scrollable, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};
use crate::types::BookFormat;

// ============================================================================
// 0. THEME MODE & DYNAMIC PALETTE
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn is_dark(&self) -> bool {
        matches!(self, ThemeMode::Dark)
    }

    pub fn toggle(&self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        }
    }

    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "dark" => Some(ThemeMode::Dark),
            "light" => Some(ThemeMode::Light),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub bg_deep: Color,
    pub bg_surface: Color,
    pub bg_card: Color,
    pub bg_hover: Color,
    pub rail_bg: Color,
    pub rail_border: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub border_subtle: Color,
    pub border_active: Color,
    pub accent_purple: Color,
    pub accent_purple_hover: Color,
    pub accent_violet: Color,
    pub accent_lavender: Color,
    pub icon_inactive: Color,
    pub outer_border: Color,
}

impl ThemePalette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                is_dark: true,
                bg_deep: from_hex(0x0A090F),
                bg_surface: from_hex(0x14121D),
                bg_card: from_hex(0x1A1726),
                bg_hover: from_hex(0x252136),
                rail_bg: from_hex(0x100E17),
                rail_border: from_hex(0x1F1B2E),
                text_primary: from_hex(0xF4F4F5),
                text_secondary: from_hex(0xA1A1AA),
                text_muted: from_hex(0x71717A),
                border_subtle: from_hex(0x262235),
                border_active: from_hex(0x8B5CF6),
                accent_purple: from_hex(0x7C3AED),
                accent_purple_hover: from_hex(0x6D28D9),
                accent_violet: from_hex(0x8B5CF6),
                accent_lavender: from_hex(0xC4B5FD),
                icon_inactive: from_hex(0x9CA3AF),
                outer_border: from_hex(0x262235),
            },
            ThemeMode::Light => Self {
                is_dark: false,
                bg_deep: from_hex(0xF8F7FC),
                bg_surface: from_hex(0xFFFFFF),
                bg_card: from_hex(0xFFFFFF),
                bg_hover: from_hex(0xEDE9FE),
                rail_bg: from_hex(0xF1EFF8),
                rail_border: from_hex(0xE2DFF0),
                text_primary: from_hex(0x18181B),
                text_secondary: from_hex(0x52525B),
                text_muted: from_hex(0x71717A),
                border_subtle: from_hex(0xE2DFF0),
                border_active: from_hex(0x7C3AED),
                accent_purple: from_hex(0x7C3AED),
                accent_purple_hover: from_hex(0x6D28D9),
                accent_violet: from_hex(0x7C3AED),
                accent_lavender: from_hex(0x6D28D9),
                icon_inactive: from_hex(0x6B7280),
                outer_border: from_hex(0xD4D4D8),
            },
        }
    }

    pub fn from_theme(theme: &Theme) -> Self {
        if theme.palette().background.r > 0.5 {
            Self::for_mode(ThemeMode::Light)
        } else {
            Self::for_mode(ThemeMode::Dark)
        }
    }
}

pub fn create_iced_theme(mode: ThemeMode) -> Theme {
    let p = ThemePalette::for_mode(mode);
    Theme::custom(
        if mode.is_dark() { "Solstice Dark".to_string() } else { "Solstice Light".to_string() },
        iced::theme::Palette {
            background: p.bg_deep,
            text: p.text_primary,
            primary: p.accent_purple,
            success: from_hex(0x10B981),
            danger: ACCENT_DANGER,
        },
    )
}

// ============================================================================
// 1. CELESTIAL PALETTE CONSTANTS
// ============================================================================

pub const fn from_hex(hex: u32) -> Color {
    let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (hex & 0xFF) as f32 / 255.0;
    Color { r, g, b, a: 1.0 }
}

pub const fn from_hex_alpha(hex: u32, a: f32) -> Color {
    let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
    let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
    let b = (hex & 0xFF) as f32 / 255.0;
    Color { r, g, b, a }
}

/// #0A090F - Deep obsidian main canvas background
pub const BG_DEEP: Color = from_hex(0x0A090F);

/// #100E17 - Navigation rail background
pub const RAIL_BG: Color = from_hex(0x100E17);

/// #1F1B2E - Navigation rail right border
pub const RAIL_BORDER: Color = from_hex(0x1F1B2E);

/// #14121D - Deep elevated surface (rail, headers, cards)
pub const BG_SURFACE: Color = from_hex(0x14121D);

/// #1A1726 - Card surface
pub const BG_CARD: Color = from_hex(0x1A1726);

/// #252136 - Interactive hover state
pub const BG_HOVER: Color = from_hex(0x252136);

/// #7C3AED - Vibrant solid purple for active states & primary buttons
pub const ACCENT_PURPLE_VIBRANT: Color = from_hex(0x7C3AED);

/// #6D28D9 - Hover state for vibrant purple button
pub const ACCENT_PURPLE_HOVER: Color = from_hex(0x6D28D9);

/// #8B5CF6 - Vibrant soft violet main accent
pub const ACCENT_VIOLET: Color = from_hex(0x8B5CF6);
pub const ACCENT_PURPLE: Color = ACCENT_PURPLE_VIBRANT;

/// #A78BFA - Soft lavender highlight
pub const ACCENT_LAVENDER: Color = from_hex(0xA78BFA);

/// #C4B5FD - Bright celestial lavender highlight
pub const ICON_LAVENDER: Color = from_hex(0xC4B5FD);

/// #9CA3AF - Soft cool gray for inactive icons
pub const ICON_INACTIVE: Color = from_hex(0x9CA3AF);

/// #7AA2F7 - Celestial blue glow accent
pub const ACCENT_GLOW: Color = from_hex(0x7AA2F7);

/// #F3F2F8 - Bright, high-readability primary text
pub const TEXT_PRIMARY: Color = from_hex(0xF3F2F8);

/// #A5A0B8 - Soft violet-tinted secondary text
pub const TEXT_SECONDARY: Color = from_hex(0xA5A0B8);

/// #6A6482 - Subdued muted text for metadata & hints
pub const TEXT_MUTED: Color = from_hex(0x6A6482);

/// #262235 - 1px crisp border stroke
pub const BORDER_SUBTLE: Color = from_hex(0x262235);

/// #8B5CF6 - Active, focused border stroke
pub const BORDER_ACTIVE: Color = from_hex(0x8B5CF6);
pub const BORDER_VIOLET_BRIGHT: Color = BORDER_ACTIVE;

/// #A3E635 - Star achievement & success green
pub const SUCCESS_STAR: Color = from_hex(0xA3E635);

/// #EF4444 - Destructive red accent
pub const ACCENT_DANGER: Color = from_hex(0xEF4444);

// Format-specific badge palette
pub const BADGE_CBZ: Color = from_hex(0x8B5CF6);
pub const BADGE_EPUB: Color = from_hex(0xA78BFA);
pub const BADGE_CBR: Color = from_hex(0x7AA2F7);
pub const BADGE_PDF: Color = from_hex(0xF472B6);

// Shared border radiuses (Strictly square with slight softening, 6px-8px, NEVER pill)
pub const RADIUS_BUTTON: f32 = 6.0;
pub const RADIUS_CARD: f32 = 8.0;
pub const RADIUS_BADGE: f32 = 4.0;
pub const RADIUS_PROGRESS: f32 = 3.0;

// ============================================================================
// 2. BUTTON STYLES (NEVER PILL BUTTONS, RADIUS ~5PX)
// ============================================================================

/// Celestial frosted violet button with subtle glowing border
pub fn celestial_button(_theme: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(BG_CARD)),
            text_color: TEXT_PRIMARY,
            border: Border {
                color: BORDER_SUBTLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.3),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 4.0,
            },
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(BG_HOVER)),
            text_color: Color::WHITE,
            border: Border {
                color: BORDER_ACTIVE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.61, 0.48, 1.0, 0.25),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 8.0,
            },
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(BG_SURFACE)),
            text_color: ACCENT_LAVENDER,
            border: Border {
                color: ACCENT_PURPLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(from_hex_alpha(0x1D1A38, 0.5))),
            text_color: TEXT_MUTED,
            border: Border {
                color: from_hex_alpha(0x2E2A54, 0.5),
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
    }
}

/// Primary high-contrast button (crisp #7C3AED with white text/icon, zero blurry glow)
pub fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(ACCENT_PURPLE_VIBRANT)),
            text_color: Color::WHITE,
            border: Border {
                color: ACCENT_PURPLE_VIBRANT,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(ACCENT_PURPLE_HOVER)),
            text_color: Color::WHITE,
            border: Border {
                color: from_hex(0x8B5CF6),
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(from_hex(0x5B21B6))),
            text_color: Color::WHITE,
            border: Border {
                color: ACCENT_PURPLE_VIBRANT,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(BG_CARD)),
            text_color: TEXT_MUTED,
            border: Border {
                color: BORDER_SUBTLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
    }
}

/// Subtle ghost button with border appearing only on hover
pub fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: TEXT_SECONDARY,
            border: Border {
                color: Color::TRANSPARENT,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(BG_HOVER)),
            text_color: TEXT_PRIMARY,
            border: Border {
                color: BORDER_SUBTLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(BG_CARD)),
            text_color: ACCENT_PURPLE,
            border: Border {
                color: BORDER_ACTIVE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: TEXT_MUTED,
            border: Border::default(),
            shadow: Shadow::default(),
        },
    }
}

/// Danger button for destructive actions
pub fn danger_button(_theme: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(from_hex_alpha(0xEF4444, 0.15))),
            text_color: from_hex(0xF87171),
            border: Border {
                color: from_hex_alpha(0xEF4444, 0.4),
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(from_hex_alpha(0xEF4444, 0.30))),
            text_color: Color::WHITE,
            border: Border {
                color: from_hex(0xEF4444),
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow {
                color: from_hex_alpha(0xEF4444, 0.35),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 6.0,
            },
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(from_hex_alpha(0xEF4444, 0.45))),
            text_color: Color::WHITE,
            border: Border {
                color: from_hex(0xDC2626),
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(from_hex_alpha(0xEF4444, 0.05))),
            text_color: TEXT_MUTED,
            border: Border {
                color: from_hex_alpha(0xEF4444, 0.15),
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
    }
}

/// Button wrapper for clickable book cards in the grid
pub fn card_button(_theme: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(BG_CARD)),
            text_color: TEXT_PRIMARY,
            border: Border {
                color: BORDER_SUBTLE,
                width: 1.0,
                radius: Radius::from(RADIUS_CARD),
            },
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(from_hex(0x221E33))),
            text_color: Color::WHITE,
            border: Border {
                color: ACCENT_LAVENDER,
                width: 1.5,
                radius: Radius::from(RADIUS_CARD),
            },
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(BG_SURFACE)),
            text_color: ACCENT_LAVENDER,
            border: Border {
                color: BORDER_ACTIVE,
                width: 1.5,
                radius: Radius::from(RADIUS_CARD),
            },
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(BG_CARD)),
            text_color: TEXT_MUTED,
            border: Border {
                color: BORDER_SUBTLE,
                width: 1.0,
                radius: Radius::from(RADIUS_CARD),
            },
            shadow: Shadow::default(),
        },
    }
}

/// Navigation Rail Icon Button (40px x 40px rounded-square, 8px radius)
pub fn rail_button(
    is_active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = ThemePalette::from_theme(theme);
        let (bg, text_color, border_color, border_w) = match status {
            button::Status::Active => {
                if is_active {
                    (
                        p.accent_purple,
                        Color::WHITE,
                        Color::TRANSPARENT,
                        0.0,
                    )
                } else {
                    (
                        Color::TRANSPARENT,
                        p.icon_inactive,
                        Color::TRANSPARENT,
                        0.0,
                    )
                }
            }
            button::Status::Hovered => {
                if is_active {
                    (
                        p.accent_purple_hover,
                        Color::WHITE,
                        Color::TRANSPARENT,
                        0.0,
                    )
                } else {
                    (
                        p.bg_hover,
                        p.text_primary,
                        p.border_subtle,
                        1.0,
                    )
                }
            }
            button::Status::Pressed => (
                p.border_subtle,
                Color::WHITE,
                p.accent_purple,
                1.0,
            ),
            button::Status::Disabled => (
                Color::TRANSPARENT,
                p.text_muted,
                Color::TRANSPARENT,
                0.0,
            ),
        };

        button::Style {
            background: Some(Background::Color(bg)),
            text_color,
            border: Border {
                color: border_color,
                width: border_w,
                radius: Radius::from(8.0),
            },
            shadow: Shadow::default(),
        }
    }
}

/// Floating Quick-Action Button on manga card hover
pub fn quick_action_button(_theme: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(from_hex_alpha(0x14121D, 0.92))),
            text_color: TEXT_SECONDARY,
            border: Border {
                color: BORDER_SUBTLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(ACCENT_VIOLET)),
            text_color: Color::WHITE,
            border: Border {
                color: ACCENT_LAVENDER,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(from_hex(0x7C3AED))),
            text_color: Color::WHITE,
            border: Border {
                color: ACCENT_VIOLET,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(from_hex_alpha(0x14121D, 0.4))),
            text_color: TEXT_MUTED,
            border: Border::default(),
            shadow: Shadow::default(),
        },
    }
}

/// Card button style for currently selected book item
pub fn card_button_selected(_theme: &Theme, status: button::Status) -> button::Style {
    let mut style = card_button(_theme, status);
    style.border.color = ACCENT_PURPLE;
    style.border.width = 1.5;
    style.shadow = Shadow::default();
    style
}

/// Active tab button for sort or view toggles
pub fn active_tab_button(_theme: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(BG_CARD)),
            text_color: ACCENT_PURPLE,
            border: Border {
                color: BORDER_ACTIVE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(BG_HOVER)),
            text_color: ACCENT_LAVENDER,
            border: Border {
                color: ACCENT_PURPLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(BG_SURFACE)),
            text_color: Color::WHITE,
            border: Border {
                color: ACCENT_LAVENDER,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Disabled => ghost_button(_theme, status),
    }
}

// ============================================================================
// 3. CONTAINER STYLES
// ============================================================================

/// Frosted celestial card container with subtle border
pub fn card_container(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.bg_card)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::from(RADIUS_CARD),
        },
        text_color: Some(p.text_primary),
        shadow: Shadow::default(),
    }
}

/// Surface container for panels, bars, and headers
pub fn surface_container(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.bg_surface)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::from(RADIUS_CARD),
        },
        text_color: Some(p.text_primary),
        shadow: Shadow::default(),
    }
}

/// Deep void container for main app backdrop
pub fn deep_container(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.bg_deep)),
        border: Border::default(),
        text_color: Some(p.text_primary),
        shadow: Shadow::default(),
    }
}

/// Top navigation bar container with bottom subtle border
pub fn top_bar_container(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.bg_surface)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::default(),
        },
        text_color: Some(p.text_primary),
        shadow: Shadow::default(),
    }
}

/// Navigation rail container (56px left vertical bar)
pub fn rail_container(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.rail_bg)),
        border: Border {
            color: p.rail_border,
            width: 1.0,
            radius: Radius::default(),
        },
        text_color: Some(p.text_primary),
        shadow: Shadow::default(),
    }
}

/// Floating compact stats & filter bar above the cover grid
pub fn stats_filter_bar_container(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.bg_surface)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::from(RADIUS_BUTTON),
        },
        text_color: Some(p.text_primary),
        shadow: Shadow::default(),
    }
}

/// Frameless window root wrapper (1px outer border to distinguish on desktop)
pub fn window_wrapper(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.bg_deep)),
        border: Border {
            color: p.outer_border,
            width: 1.0,
            radius: Radius::default(),
        },
        text_color: Some(p.text_primary),
        shadow: Shadow::default(),
    }
}

/// Window Minimize & Maximize control button style
pub fn window_control_button(theme: &Theme, status: button::Status) -> button::Style {
    let p = ThemePalette::from_theme(theme);
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: p.text_secondary,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(p.bg_hover)),
            text_color: p.text_primary,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(p.border_subtle)),
            text_color: p.text_primary,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: p.text_muted,
            border: Border::default(),
            shadow: Shadow::default(),
        },
    }
}

/// Window Close button style (#EF4444 on hover with white icon)
pub fn window_close_button(_theme: &Theme, status: button::Status) -> button::Style {
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: TEXT_SECONDARY,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(ACCENT_DANGER)),
            text_color: Color::WHITE,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(from_hex(0xDC2626))),
            text_color: Color::WHITE,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: TEXT_MUTED,
            border: Border::default(),
            shadow: Shadow::default(),
        },
    }
}

/// Context menu container styling
pub fn context_menu_container(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.bg_surface)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::from(8.0),
        },
        text_color: Some(p.text_primary),
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.4),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        },
    }
}

/// Context menu normal item button styling
pub fn context_menu_item(theme: &Theme, status: button::Status) -> button::Style {
    let p = ThemePalette::from_theme(theme);
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: p.text_primary,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(p.bg_hover)),
            text_color: p.text_primary,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(p.border_subtle)),
            text_color: p.accent_lavender,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: p.text_muted,
            border: Border::default(),
            shadow: Shadow::default(),
        },
    }
}

/// Context menu destructive danger item button styling
pub fn context_menu_danger_item(theme: &Theme, status: button::Status) -> button::Style {
    let p = ThemePalette::from_theme(theme);
    match status {
        button::Status::Active => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: ACCENT_DANGER,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Hovered => button::Style {
            background: Some(Background::Color(from_hex_alpha(0xEF4444, 0.18))),
            text_color: from_hex(0xEF4444),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            shadow: Shadow::default(),
        },
        button::Status::Pressed => button::Style {
            background: Some(Background::Color(from_hex_alpha(0xEF4444, 0.32))),
            text_color: Color::WHITE,
            border: Border::default(),
            shadow: Shadow::default(),
        },
        button::Status::Disabled => button::Style {
            background: Some(Background::Color(Color::TRANSPARENT)),
            text_color: p.text_muted,
            border: Border::default(),
            shadow: Shadow::default(),
        },
    }
}

/// Modal backdrop darkened scrim
pub fn modal_backdrop_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.65))),
        border: Border::default(),
        text_color: Some(Color::WHITE),
        shadow: Shadow::default(),
    }
}

/// Centered modal dialog card
pub fn modal_dialog_container(theme: &Theme) -> container::Style {
    let p = ThemePalette::from_theme(theme);
    container::Style {
        background: Some(Background::Color(p.bg_card)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::from(8.0),
        },
        text_color: Some(p.text_primary),
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
            offset: Vector::new(0.0, 8.0),
            blur_radius: 24.0,
        },
    }
}

/// Violet notification / chapter count badge container
pub fn badge_violet_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(from_hex_alpha(0x8B5CF6, 0.22))),
        border: Border {
            color: ACCENT_VIOLET,
            width: 1.0,
            radius: Radius::from(RADIUS_BADGE),
        },
        text_color: Some(ACCENT_LAVENDER),
        shadow: Shadow::default(),
    }
}

/// Empty state atmospheric card container
pub fn empty_state_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(from_hex_alpha(0x1D1A38, 0.95))),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: Radius::from(8.0),
        },
        text_color: Some(TEXT_PRIMARY),
        shadow: Shadow {
            color: Color::from_rgba(0.61, 0.48, 1.0, 0.15),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 20.0,
        },
    }
}

/// Cover placeholder container when no image file exists
pub fn cover_placeholder_container(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(from_hex(0x141226))),
        border: Border {
            color: from_hex_alpha(0x2E2A54, 0.6),
            width: 1.0,
            radius: Radius::from(RADIUS_BADGE),
        },
        text_color: Some(TEXT_MUTED),
        shadow: Shadow::default(),
    }
}

// Badge container styles
pub fn badge_cbz(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(from_hex_alpha(0x9D7BFF, 0.20))),
        border: Border {
            color: from_hex_alpha(0x9D7BFF, 0.50),
            width: 1.0,
            radius: Radius::from(RADIUS_BADGE),
        },
        text_color: Some(BADGE_CBZ),
        shadow: Shadow::default(),
    }
}

pub fn badge_epub(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(from_hex_alpha(0xC4B5FD, 0.20))),
        border: Border {
            color: from_hex_alpha(0xC4B5FD, 0.50),
            width: 1.0,
            radius: Radius::from(RADIUS_BADGE),
        },
        text_color: Some(BADGE_EPUB),
        shadow: Shadow::default(),
    }
}

pub fn badge_cbr(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(from_hex_alpha(0x7AA2F7, 0.20))),
        border: Border {
            color: from_hex_alpha(0x7AA2F7, 0.50),
            width: 1.0,
            radius: Radius::from(RADIUS_BADGE),
        },
        text_color: Some(BADGE_CBR),
        shadow: Shadow::default(),
    }
}

pub fn badge_pdf(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(from_hex_alpha(0xF472B6, 0.20))),
        border: Border {
            color: from_hex_alpha(0xF472B6, 0.50),
            width: 1.0,
            radius: Radius::from(RADIUS_BADGE),
        },
        text_color: Some(BADGE_PDF),
        shadow: Shadow::default(),
    }
}

pub fn badge_container(format: BookFormat) -> fn(&Theme) -> container::Style {
    match format {
        BookFormat::Cbz => badge_cbz,
        BookFormat::Epub => badge_epub,
        BookFormat::Cbr => badge_cbr,
        BookFormat::Pdf => badge_pdf,
    }
}

// ============================================================================
// 4. INPUT FIELD STYLING
// ============================================================================

/// Celestial search & text input styling
pub fn celestial_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    match status {
        text_input::Status::Active => text_input::Style {
            background: Background::Color(BG_SURFACE),
            border: Border {
                color: BORDER_SUBTLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            icon: TEXT_MUTED,
            placeholder: TEXT_MUTED,
            value: TEXT_PRIMARY,
            selection: from_hex_alpha(0x9D7BFF, 0.35),
        },
        text_input::Status::Hovered => text_input::Style {
            background: Background::Color(BG_SURFACE),
            border: Border {
                color: BORDER_ACTIVE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            icon: ACCENT_PURPLE,
            placeholder: TEXT_MUTED,
            value: TEXT_PRIMARY,
            selection: from_hex_alpha(0x9D7BFF, 0.35),
        },
        text_input::Status::Focused => text_input::Style {
            background: Background::Color(BG_CARD),
            border: Border {
                color: ACCENT_PURPLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            icon: ACCENT_PURPLE,
            placeholder: TEXT_MUTED,
            value: Color::WHITE,
            selection: from_hex_alpha(0x9D7BFF, 0.40),
        },
        text_input::Status::Disabled => text_input::Style {
            background: Background::Color(BG_DEEP),
            border: Border {
                color: from_hex_alpha(0x2E2A54, 0.4),
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
            icon: from_hex_alpha(0x656087, 0.5),
            placeholder: from_hex_alpha(0x656087, 0.5),
            value: TEXT_MUTED,
            selection: Color::TRANSPARENT,
        },
    }
}

// ============================================================================
// 5. PROGRESS BAR STYLING
// ============================================================================

/// Glowing purple progress bar
pub fn celestial_progress(_theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(from_hex(0x141226)),
        bar: Background::Color(ACCENT_PURPLE),
        border: Border {
            color: from_hex_alpha(0x2E2A54, 0.5),
            width: 1.0,
            radius: Radius::from(RADIUS_PROGRESS),
        },
    }
}

// ============================================================================
// 6. PICK LIST STYLING (SORT DROPDOWN)
// ============================================================================

/// Celestial pick list styling
pub fn celestial_pick_list(_theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    match status {
        pick_list::Status::Active => pick_list::Style {
            text_color: TEXT_PRIMARY,
            placeholder_color: TEXT_MUTED,
            handle_color: TEXT_SECONDARY,
            background: Background::Color(BG_CARD),
            border: Border {
                color: BORDER_SUBTLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
        },
        pick_list::Status::Hovered => pick_list::Style {
            text_color: Color::WHITE,
            placeholder_color: TEXT_MUTED,
            handle_color: ACCENT_PURPLE,
            background: Background::Color(BG_HOVER),
            border: Border {
                color: BORDER_ACTIVE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
        },
        pick_list::Status::Opened => pick_list::Style {
            text_color: ACCENT_LAVENDER,
            placeholder_color: TEXT_MUTED,
            handle_color: ACCENT_PURPLE,
            background: Background::Color(BG_CARD),
            border: Border {
                color: ACCENT_PURPLE,
                width: 1.0,
                radius: Radius::from(RADIUS_BUTTON),
            },
        },
    }
}

// ============================================================================
// 7. SCROLLABLE STYLING
// ============================================================================

/// Sleek obsidian-violet scrollable rail and thumb
pub fn celestial_scrollable(_theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let scroller_color = match status {
        scrollable::Status::Active => from_hex_alpha(0x9D7BFF, 0.25),
        scrollable::Status::Hovered { .. } => from_hex_alpha(0x9D7BFF, 0.55),
        scrollable::Status::Dragged { .. } => ACCENT_PURPLE,
    };

    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                color: scroller_color,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: Radius::from(3.0),
                },
            },
        },
        horizontal_rail: scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                color: scroller_color,
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: Radius::from(3.0),
                },
            },
        },
        gap: None,
    }
}
