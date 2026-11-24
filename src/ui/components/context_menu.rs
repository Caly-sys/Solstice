//! Solstice Context Menu & Deletion Modal Component
//!
//! Provides floating right-click context menus for Series Cards and Chapter Rows,
//! and a confirmation dialog modal for permanent disk deletions.

use iced::widget::{button, column, container, mouse_area, row, stack, text, Space};
use iced::{Alignment, Element, Length, Point};
use std::path::PathBuf;

use crate::db::DbChapter;
use crate::ui::icons;
use crate::ui::theme;

pub const MENU_WIDTH: f32 = 210.0;
pub const MENU_HEIGHT: f32 = 220.0;
pub const MENU_MARGIN: f32 = 8.0;

/// Target entity for the right-click context menu.
#[derive(Debug, Clone, PartialEq)]
pub enum ContextMenuTarget {
    Series {
        series_id: i64,
        title: String,
        is_favorite: bool,
        folder_path: Option<PathBuf>,
    },
    Chapter {
        chapter: DbChapter,
        series_title: String,
    },
}

/// Active context menu state containing the target entity and the frozen opening position.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextMenuState {
    pub target: ContextMenuTarget,
    pub position: Point,
}

impl ContextMenuState {
    pub fn new(target: ContextMenuTarget, position: Point) -> Self {
        Self { target, position }
    }
}

impl std::ops::Deref for ContextMenuState {
    type Target = ContextMenuTarget;
    fn deref(&self) -> &Self::Target {
        &self.target
    }
}

/// Actions dispatched from the context menu items.
#[derive(Debug, Clone, PartialEq)]
pub enum ContextMenuAction {
    // Series Actions
    OpenSeries(i64),
    ToggleFavorite(i64),
    OpenFolderInExplorer(PathBuf),
    RemoveSeriesFromDb(i64),
    RequestDeleteSeriesFromDisk { series_id: i64, title: String },

    // Chapter Actions
    ReadChapter(DbChapter),
    ToggleChapterRead { chapter_id: i64, current_read: bool },
    RequestDeleteChapter { chapter_id: i64, title: String, file_path: PathBuf },
}

/// Pending delete state requiring user confirmation.
#[derive(Debug, Clone, PartialEq)]
pub enum PendingDelete {
    SeriesFromDisk {
        series_id: i64,
        title: String,
    },
    Chapter {
        chapter_id: i64,
        title: String,
        file_path: PathBuf,
    },
}

/// Renders the floating context menu overlay positioned at frozen coordinates with viewport clamping.
pub fn view_context_menu_overlay<'a, Message: 'a + Clone + 'static>(
    state: &'a ContextMenuState,
    viewport_size: iced::Size,
    on_action: impl Fn(ContextMenuAction) -> Message + 'a + Copy,
    on_dismiss: Message,
) -> Element<'a, Message> {
    // Layer 0: Transparent click-outside backdrop to dismiss the context menu
    let dismiss_scrim = mouse_area(
        container(Space::with_width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill),
    )
    .on_press(on_dismiss.clone())
    .on_right_press(on_dismiss);

    let menu_content = match &state.target {
        ContextMenuTarget::Series {
            series_id,
            title,
            is_favorite,
            folder_path,
        } => render_series_menu(*series_id, title, *is_favorite, folder_path.as_deref(), on_action),
        ContextMenuTarget::Chapter {
            chapter,
            series_title: _,
        } => render_chapter_menu(chapter, on_action),
    };

    // Viewport clamping against current window/content size:
    // (viewport_size - menu_size - 8.0) so right-clicking near bottom or right edge never pushes "Delete from Disk" off-screen.
    let vw = if viewport_size.width > 200.0 { viewport_size.width } else { 1264.0 };
    let vh = if viewport_size.height > 200.0 { viewport_size.height } else { 822.0 };

    let max_x = (vw - MENU_WIDTH - MENU_MARGIN).max(MENU_MARGIN);
    let max_y = (vh - MENU_HEIGHT - MENU_MARGIN).max(MENU_MARGIN);

    let clamped_x = state.position.x.clamp(MENU_MARGIN, max_x);
    let clamped_y = state.position.y.clamp(MENU_MARGIN, max_y);

    let menu_container = container(menu_content)
        .style(theme::context_menu_container)
        .padding(6)
        .width(Length::Fixed(MENU_WIDTH));

    // Layer 1: Mouse area absorbs clicks on the menu container itself so clicks inside the menu
    // are never swallowed by the dismiss scrim layer underneath.
    let menu_box = mouse_area(menu_container);

    let positioned_layer = column![
        Space::with_height(Length::Fixed(clamped_y)),
        row![
            Space::with_width(Length::Fixed(clamped_x)),
            menu_box,
        ],
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    stack![dismiss_scrim, positioned_layer].into()
}

fn menu_divider<'a, Message: 'a + Clone + 'static>() -> Element<'a, Message> {
    container(Space::with_height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(|t| {
            let p = theme::ThemePalette::from_theme(t);
            container::Style {
                background: Some(iced::Background::Color(p.border_subtle)),
                ..container::Style::default()
            }
        })
        .padding(iced::Padding {
            top: 2.0,
            bottom: 2.0,
            left: 4.0,
            right: 4.0,
        })
        .into()
}

fn menu_item_button<'a, Message: 'a + Clone + 'static>(
    icon: Element<'a, Message>,
    label: &'static str,
    on_press: Message,
    is_danger: bool,
) -> Element<'a, Message> {
    let content = row![
        icon,
        Space::with_width(Length::Fixed(8.0)),
        text(label).size(12),
    ]
    .align_y(Alignment::Center)
    .width(Length::Fill);

    button(content)
        .style(if is_danger {
            theme::context_menu_danger_item
        } else {
            theme::context_menu_item
        })
        .padding(iced::Padding {
            top: 6.0,
            bottom: 6.0,
            left: 8.0,
            right: 8.0,
        })
        .width(Length::Fill)
        .on_press(on_press)
        .into()
}

fn render_series_menu<'a, Message: 'a + Clone + 'static>(
    series_id: i64,
    title: &'a str,
    is_favorite: bool,
    folder_path: Option<&'a std::path::Path>,
    on_action: impl Fn(ContextMenuAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let mut col = column![].spacing(2);

    col = col.push(menu_item_button(
        icons::icon_book_colored(14.0, theme::ICON_LAVENDER).into(),
        "Open Series",
        on_action(ContextMenuAction::OpenSeries(series_id)),
        false,
    ));

    col = col.push(menu_item_button(
        icons::icon_heart_colored(
            14.0,
            if is_favorite {
                theme::ACCENT_LAVENDER
            } else {
                theme::ICON_INACTIVE
            },
        )
        .into(),
        if is_favorite {
            "Unfavorite"
        } else {
            "Favorite"
        },
        on_action(ContextMenuAction::ToggleFavorite(series_id)),
        false,
    ));

    if let Some(folder) = folder_path {
        let f_path = folder.to_path_buf();
        col = col.push(menu_item_button(
            icons::icon_external_link_colored(13.0, theme::ICON_INACTIVE).into(),
            "Open Folder in Explorer",
            on_action(ContextMenuAction::OpenFolderInExplorer(f_path)),
            false,
        ));
    }

    col = col.push(menu_divider());

    col = col.push(menu_item_button(
        icons::icon_trash_2_colored(13.0, theme::TEXT_MUTED).into(),
        "Remove from Library",
        on_action(ContextMenuAction::RemoveSeriesFromDb(series_id)),
        false,
    ));

    col = col.push(menu_item_button(
        icons::icon_trash_2_colored(13.0, theme::ACCENT_DANGER).into(),
        "Delete from Disk",
        on_action(ContextMenuAction::RequestDeleteSeriesFromDisk {
            series_id,
            title: title.to_string(),
        }),
        true,
    ));

    col.into()
}

fn render_chapter_menu<'a, Message: 'a + Clone + 'static>(
    chapter: &'a DbChapter,
    on_action: impl Fn(ContextMenuAction) -> Message + 'a + Copy,
) -> Element<'a, Message> {
    let mut col = column![].spacing(2);

    col = col.push(menu_item_button(
        icons::icon_book_colored(14.0, theme::ICON_LAVENDER).into(),
        "Read Chapter",
        on_action(ContextMenuAction::ReadChapter(chapter.clone())),
        false,
    ));

    let ch_id = chapter.id.unwrap_or(0);
    col = col.push(menu_item_button(
        icons::icon_sparkles_colored(14.0, theme::ICON_INACTIVE).into(),
        if chapter.is_read {
            "Mark as Unread"
        } else {
            "Mark as Read"
        },
        on_action(ContextMenuAction::ToggleChapterRead {
            chapter_id: ch_id,
            current_read: chapter.is_read,
        }),
        false,
    ));

    col = col.push(menu_divider());

    let ch_title = if chapter.chapter_number > 0.0 {
        format!("Chapter {}", chapter.chapter_number)
    } else {
        chapter.title.clone()
    };

    col = col.push(menu_item_button(
        icons::icon_trash_2_colored(13.0, theme::ACCENT_DANGER).into(),
        "Delete Chapter",
        on_action(ContextMenuAction::RequestDeleteChapter {
            chapter_id: ch_id,
            title: ch_title,
            file_path: chapter.file_path.clone(),
        }),
        true,
    ));

    col.into()
}

/// Centered modal confirmation dialog for permanent disk deletion.
pub fn view_delete_confirmation_modal<'a, Message: 'a + Clone + 'static>(
    title: impl Into<std::borrow::Cow<'a, str>>,
    message: impl Into<std::borrow::Cow<'a, str>>,
    on_confirm: Message,
    on_cancel: Message,
) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(Space::with_width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::modal_backdrop_container),
    )
    .on_press(on_cancel.clone());

    let header_icon = icons::icon_trash_2_colored(24.0, theme::ACCENT_DANGER);
    let title_text = text(title.into())
        .size(16)
        .color(theme::TEXT_PRIMARY);

    let message_text = text(message.into())
        .size(13)
        .color(theme::TEXT_SECONDARY);

    let cancel_btn = button(
        text("Cancel")
            .size(12)
            .color(theme::TEXT_PRIMARY),
    )
    .style(theme::ghost_button)
    .padding(iced::Padding {
        top: 8.0,
        bottom: 8.0,
        left: 16.0,
        right: 16.0,
    })
    .on_press(on_cancel);

    let delete_btn = button(
        row![
            icons::icon_trash_2_colored(13.0, iced::Color::WHITE),
            Space::with_width(Length::Fixed(6.0)),
            text("Delete")
                .size(12)
                .color(iced::Color::WHITE),
        ]
        .align_y(Alignment::Center),
    )
    .style(theme::danger_button)
    .padding(iced::Padding {
        top: 8.0,
        bottom: 8.0,
        left: 16.0,
        right: 16.0,
    })
    .on_press(on_confirm);

    let dialog_content = column![
        row![header_icon, Space::with_width(Length::Fixed(10.0)), title_text]
            .align_y(Alignment::Center),
        Space::with_height(Length::Fixed(12.0)),
        message_text,
        Space::with_height(Length::Fixed(20.0)),
        row![
            Space::with_width(Length::Fill),
            cancel_btn,
            Space::with_width(Length::Fixed(8.0)),
            delete_btn,
        ]
        .align_y(Alignment::Center),
    ]
    .width(Length::Fixed(400.0));

    let dialog = container(dialog_content)
        .style(theme::modal_dialog_container)
        .padding(20);

    let centered_dialog = container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill);

    stack![backdrop, centered_dialog].into()
}
