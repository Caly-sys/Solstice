//! Solstice App Shell
//!
//! Provides the persistent desktop layout:
//! - Slim top bar with Solstice celestial branding, Folders, and About
//! - Slim 56px left icon navigation rail with high-contrast active states and badges

use iced::widget::{
    button, column, container, mouse_area, row, stack, text, Space,
};
use iced::widget::svg::Svg;
use iced::{Alignment, Background, Border, Color, Element, Length};

use crate::types::NavTab;
use crate::ui::icons;
use crate::ui::theme;

pub const SHELL_TOP_BAR_HEIGHT: f32 = 38.0;
pub const SHELL_RAIL_WIDTH: f32 = 56.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellModal {
    Folders,
    About,
}

#[derive(Debug, Clone)]
pub enum ShellMessage {
    TabSelected(NavTab),
    OpenFolders,
    OpenAbout,
    CloseModal,
    DismissError,
    MinimizeWindow,
    MaximizeWindow,
    CloseWindow,
    DragWindow,
}

pub struct ShellState {
    pub current_tab: NavTab,
    pub favorites_count: usize,
    pub downloads_count: usize,
    pub active_modal: Option<ShellModal>,
    pub error_banner: Option<String>,
    pub window_size: iced::Size,
}

impl Default for ShellState {
    fn default() -> Self {
        Self {
            current_tab: NavTab::Library,
            favorites_count: 0,
            downloads_count: 0,
            active_modal: None,
            error_banner: None,
            window_size: iced::Size::new(1320.0, 860.0),
        }
    }
}

/// Renders the complete application shell around the main view.
pub fn view_shell<'a, Message: 'a + Clone + 'static>(
    state: &'a ShellState,
    content: Element<'a, Message>,
    on_shell: impl Fn(ShellMessage) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let top_bar = render_top_bar(state, on_shell);
    let left_rail = render_left_rail(state, on_shell);

    let main_content: Element<'a, Message> = if let Some(ref msg) = state.error_banner {
        let banner = container(
            row![
                icons::icon_info_colored(15.0, theme::from_hex(0xFCA5A5)),
                text(msg.as_str())
                    .size(12)
                    .color(theme::from_hex(0xFEE2E2)),
                Space::with_width(Length::Fill),
                button(text("Dismiss").size(12))
                    .style(theme::danger_button)
                    .padding([4, 10])
                    .on_press(on_shell(ShellMessage::DismissError)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([8, 14])
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::from_hex_alpha(0xEF4444, 0.18))),
            border: Border {
                color: theme::from_hex_alpha(0xEF4444, 0.55),
                width: 1.0,
                radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
            },
            text_color: Some(theme::TEXT_PRIMARY),
            shadow: iced::Shadow::default(),
        });

        column![
            container(banner).padding(iced::Padding {
                top: 10.0,
                bottom: 0.0,
                left: 16.0,
                right: 16.0,
            }),
            container(content)
                .width(Length::Fill)
                .height(Length::Fill)
                .clip(true),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        content
    };

    let main_body = row![
        left_rail,
        container(main_content)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .style(theme::deep_container),
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    let root = column![top_bar, main_body]
        .width(Length::Fill)
        .height(Length::Fill);

    let shell_container = container(root)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::window_wrapper);

    if let Some(modal) = state.active_modal {
        let modal_view = render_modal(modal, on_shell);
        stack![shell_container, modal_view].into()
    } else {
        shell_container.into()
    }
}

/// Renders floating dialog modals (such as the About dialog).
fn render_modal<'a, Message: 'a + Clone + 'static>(
    modal: ShellModal,
    on_shell: impl Fn(ShellMessage) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    match modal {
        ShellModal::About => {
            let header = row![
                icons::icon_sparkles_colored(20.0, theme::ICON_LAVENDER),
                text("About Solstice")
                    .size(18)
                    .color(theme::TEXT_PRIMARY),
                Space::with_width(Length::Fill),
                button(
                    container(icons::icon_x_colored(14.0, theme::ICON_INACTIVE))
                        .center_x(Length::Fixed(24.0))
                        .center_y(Length::Fixed(24.0))
                )
                .width(Length::Fixed(24.0))
                .height(Length::Fixed(24.0))
                .style(theme::ghost_button)
                .padding(0)
                .on_press(on_shell(ShellMessage::CloseModal)),
            ]
            .align_y(Alignment::Center);

            let desc = text("Solstice is a high-performance, pure-Rust desktop reader for manga, comics, and light novels. Featuring direct MangaDex online streaming, local CBZ/EPUB library indexing, offline downloading, and an obsidian celestial glass interface.")
                .size(13)
                .color(theme::TEXT_SECONDARY);

            let version_row = row![
                text("Version:").size(12).color(theme::TEXT_MUTED),
                text(concat!(env!("CARGO_PKG_VERSION"), " (Release)")).size(12).color(theme::ACCENT_LAVENDER),
            ]
            .spacing(8);

            let stack_row = row![
                text("Architecture:").size(12).color(theme::TEXT_MUTED),
                text("Pure Rust • Iced GUI • Tokio Async • SQLite WAL").size(12).color(theme::TEXT_PRIMARY),
            ]
            .spacing(8);

            let license_row = row![
                text("License:").size(12).color(theme::TEXT_MUTED),
                text("MIT").size(12).color(theme::TEXT_PRIMARY),
            ]
            .spacing(8);

            let close_btn = button(
                text("Close")
                    .size(13)
                    .color(Color::WHITE),
            )
            .padding([8, 20])
            .style(theme::primary_button)
            .on_press(on_shell(ShellMessage::CloseModal));

            let modal_card = container(
                column![
                    header,
                    Space::with_height(Length::Fixed(10.0)),
                    desc,
                    Space::with_height(Length::Fixed(14.0)),
                    version_row,
                    stack_row,
                    license_row,
                    Space::with_height(Length::Fixed(18.0)),
                    row![Space::with_width(Length::Fill), close_btn].align_y(Alignment::Center),
                ]
                .spacing(6)
                .padding(22)
            )
            .width(Length::Fixed(480.0))
            .style(theme::modal_dialog_container);

            let dismiss_scrim = mouse_area(
                container(Space::with_width(Length::Fill))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(theme::modal_backdrop_container)
            )
            .on_press(on_shell(ShellMessage::CloseModal));

            stack![
                dismiss_scrim,
                container(modal_card)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill)
            ]
            .into()
        }
        ShellModal::Folders => Space::with_width(Length::Shrink).into(),
    }
}

/// Renders the slim top bar (~38px height) with branding, links, draggable space, and window controls.
fn render_top_bar<'a, Message: 'a + Clone + 'static>(
    _state: &'a ShellState,
    on_shell: impl Fn(ShellMessage) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let branding = row![
        icons::icon_sparkles_colored(16.0, theme::ICON_LAVENDER),
        text("Solstice")
            .size(14)
            .color(theme::TEXT_PRIMARY),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let nav_links = row![
        button(
            row![
                icons::icon_folder_colored(13.0, theme::ICON_INACTIVE),
                text("Folders").size(12).color(theme::TEXT_SECONDARY),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .style(theme::ghost_button)
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 8.0,
            right: 8.0,
        })
        .on_press(on_shell(ShellMessage::OpenFolders)),
        button(
            row![
                icons::icon_info_colored(13.0, theme::ICON_INACTIVE),
                text("About").size(12).color(theme::TEXT_SECONDARY),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .style(theme::ghost_button)
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 8.0,
            right: 8.0,
        })
        .on_press(on_shell(ShellMessage::OpenAbout)),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    // Draggable center region
    let drag_area = mouse_area(
        container(Space::with_width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fixed(38.0)),
    )
    .on_press(on_shell(ShellMessage::DragWindow));

    // Right-side indicators & Window controls (36px x 38px)
    let min_btn = button(
        container(icons::icon_minus_colored(14.0, theme::ICON_INACTIVE))
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(38.0))
            .center_x(Length::Fixed(36.0))
            .center_y(Length::Fixed(38.0)),
    )
    .width(Length::Fixed(36.0))
    .height(Length::Fixed(38.0))
    .style(theme::window_control_button)
    .padding(0)
    .on_press(on_shell(ShellMessage::MinimizeWindow));

    let max_btn = button(
        container(icons::icon_square_colored(12.0, theme::ICON_INACTIVE))
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(38.0))
            .center_x(Length::Fixed(36.0))
            .center_y(Length::Fixed(38.0)),
    )
    .width(Length::Fixed(36.0))
    .height(Length::Fixed(38.0))
    .style(theme::window_control_button)
    .padding(0)
    .on_press(on_shell(ShellMessage::MaximizeWindow));

    let close_btn = button(
        container(icons::icon_x_colored(14.0, theme::ICON_INACTIVE))
            .width(Length::Fixed(36.0))
            .height(Length::Fixed(38.0))
            .center_x(Length::Fixed(36.0))
            .center_y(Length::Fixed(38.0)),
    )
    .width(Length::Fixed(36.0))
    .height(Length::Fixed(38.0))
    .style(theme::window_close_button)
    .padding(0)
    .on_press(on_shell(ShellMessage::CloseWindow));

    let window_controls = row![min_btn, max_btn, close_btn]
        .align_y(Alignment::Center);

    let right_section = row![
        text("MangaDex: Online")
            .size(11)
            .color(theme::TEXT_MUTED),
        Space::with_width(Length::Fixed(12.0)),
        window_controls,
    ]
    .align_y(Alignment::Center);

    container(
        row![
            branding,
            Space::with_width(Length::Fixed(16.0)),
            nav_links,
            drag_area,
            right_section,
        ]
        .align_y(Alignment::Center)
        .padding(iced::Padding {
            top: 0.0,
            bottom: 0.0,
            left: 12.0,
            right: 0.0,
        }),
    )
    .width(Length::Fill)
    .height(Length::Fixed(38.0))
    .style(theme::top_bar_container)
    .into()
}

/// Renders the slim left icon navigation rail (56px width).
fn render_left_rail<'a, Message: 'a + Clone + 'static>(
    state: &'a ShellState,
    on_shell: impl Fn(ShellMessage) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let tab_button = |tab: NavTab, icon_fn: fn(f32, Color) -> Svg<'static, iced::Theme>, badge_count: usize| -> Element<'a, Message> {
        let is_active = state.current_tab == tab
            || (tab == NavTab::Home && state.current_tab == NavTab::Browse);
        let icon_color = if is_active {
            icons::COLOR_ACTIVE
        } else {
            icons::COLOR_INACTIVE
        };
        let icon_el = icon_fn(20.0, icon_color);

        let icon_box = container(icon_el)
            .width(Length::Fixed(40.0))
            .height(Length::Fixed(40.0))
            .center_x(Length::Fixed(40.0))
            .center_y(Length::Fixed(40.0));

        let btn_content: Element<'a, Message> = if badge_count > 0 {
            let badge = container(
                text(badge_count.to_string())
                    .size(9)
                    .color(if is_active { Color::WHITE } else { theme::ACCENT_LAVENDER }),
            )
            .padding(iced::Padding {
                top: 1.0,
                bottom: 1.0,
                left: 3.0,
                right: 3.0,
            })
            .style(theme::badge_violet_container);

            let badge_layer = container(badge)
                .width(Length::Fixed(40.0))
                .height(Length::Fixed(40.0))
                .align_x(iced::alignment::Horizontal::Right)
                .align_y(iced::alignment::Vertical::Top)
                .padding(iced::Padding { top: 2.0, right: 2.0, bottom: 0.0, left: 0.0 });

            stack![icon_box, badge_layer].into()
        } else {
            icon_box.into()
        };

        button(btn_content)
            .width(Length::Fixed(40.0))
            .height(Length::Fixed(40.0))
            .style(theme::rail_button(is_active))
            .padding(0)
            .on_press(on_shell(ShellMessage::TabSelected(tab)))
            .into()
    };

    let btn_home = tab_button(
        NavTab::Home,
        icons::icon_home_colored,
        0,
    );

    let btn_library = tab_button(
        NavTab::Library,
        icons::icon_library_colored,
        0,
    );

    let btn_favorites = tab_button(
        NavTab::Favorites,
        icons::icon_heart_colored,
        state.favorites_count,
    );

    let btn_downloads = tab_button(
        NavTab::Downloads,
        icons::icon_download_colored,
        state.downloads_count,
    );

    let btn_search = tab_button(
        NavTab::Search,
        icons::icon_search_colored,
        0,
    );

    let btn_history = tab_button(
        NavTab::History,
        icons::icon_history_colored,
        0,
    );

    let btn_settings = tab_button(
        NavTab::Settings,
        icons::icon_settings_colored,
        0,
    );

    container(
        column![
            btn_home,
            btn_library,
            btn_favorites,
            btn_downloads,
            btn_search,
            btn_history,
            Space::with_height(Length::Fill),
            btn_settings,
        ]
        .spacing(8)
        .align_x(Alignment::Center)
        .height(Length::Fill)
        .padding(iced::Padding {
            top: 12.0,
            bottom: 12.0,
            left: 8.0,
            right: 8.0,
        }),
    )
    .width(Length::Fixed(56.0))
    .height(Length::Fill)
    .style(theme::rail_container)
    .into()
}
