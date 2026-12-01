//! Solstice Manga Detail View
//!
//! Mihon/Tachiyomi inspired detail screen for MangaDex titles:
//! - Large poster cover, title, status, author, tags, and full synopsis
//! - Add to Library action
//! - Chapter list with batch selection checkboxes, download buttons, and read action

use std::collections::HashSet;
use std::path::PathBuf;
use iced::widget::{
    button, checkbox, column, container, row, scrollable, text, Space,
};
use iced::{Alignment, Background, Border, Color, ContentFit, Element, Length, Task};

use crate::types::{ChapterItem, MangaDetail};
use crate::ui::components::clipped_image::ClippedImage;
use crate::ui::icons;
use crate::ui::theme;

#[derive(Debug, Clone)]
pub enum DetailMessage {
    BackToBrowse,
    ToggleLibrary,
    ToggleChapterSelected(String),
    SelectAllChapters,
    DeselectAllChapters,
    DownloadChapter(ChapterItem),
    DownloadSelected,
    ReadChapter(ChapterItem),
}

pub struct DetailView {
    pub detail: MangaDetail,
    pub cached_cover: Option<PathBuf>,
    pub selected_chapters: HashSet<String>,
    pub in_library: bool,
}

impl DetailView {
    pub fn new(detail: MangaDetail, cached_cover: Option<PathBuf>) -> Self {
        let in_library = detail.item.in_library;
        Self {
            detail,
            cached_cover,
            selected_chapters: HashSet::new(),
            in_library,
        }
    }

    pub fn set_in_library(&mut self, in_library: bool) {
        self.in_library = in_library;
        self.detail.item.in_library = in_library;
    }

    pub fn update(&mut self, message: DetailMessage) -> Task<DetailMessage> {
        match message {
            DetailMessage::ToggleLibrary => {
                self.in_library = !self.in_library;
                self.detail.item.in_library = self.in_library;
                Task::none()
            }
            DetailMessage::ToggleChapterSelected(ch_id) => {
                if self.selected_chapters.contains(&ch_id) {
                    self.selected_chapters.remove(&ch_id);
                } else {
                    self.selected_chapters.insert(ch_id);
                }
                Task::none()
            }
            DetailMessage::SelectAllChapters => {
                for ch in &self.detail.chapters {
                    self.selected_chapters.insert(ch.id.clone());
                }
                Task::none()
            }
            DetailMessage::DeselectAllChapters => {
                self.selected_chapters.clear();
                Task::none()
            }
            _ => Task::none(),
        }
    }

    pub fn view(&self) -> Element<'_, DetailMessage> {
        let top_nav = self.render_top_nav();
        let hero = self.render_hero();
        let chapter_controls = self.render_chapter_controls();
        let chapter_list = self.render_chapter_list();

        let content = column![
            top_nav,
            Space::with_height(Length::Fixed(12.0)),
            hero,
            Space::with_height(Length::Fixed(16.0)),
            chapter_controls,
            Space::with_height(Length::Fixed(8.0)),
            chapter_list,
        ]
        .spacing(8)
        .padding([12, 24]);

        scrollable(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::celestial_scrollable)
            .into()
    }

    fn render_top_nav(&self) -> Element<'_, DetailMessage> {
        let back_btn = button(
            row![
                icons::icon_arrow_left(14.0),
                text("Back to Browse").size(12),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .style(theme::ghost_button)
        .padding([6, 10])
        .on_press(DetailMessage::BackToBrowse);

        row![back_btn]
            .align_y(Alignment::Center)
            .into()
    }

    fn render_hero(&self) -> Element<'_, DetailMessage> {
        let cover_view: Element<'_, DetailMessage> = if let Some(ref path) = self.cached_cover {
            ClippedImage::new(iced::widget::image::Handle::from_path(path))
                .content_fit(ContentFit::Cover)
                .width(Length::Fixed(160.0))
                .height(Length::Fixed(240.0))
                .into()
        } else {
            container(
                column![
                    icons::icon_globe(40.0),
                    Space::with_height(Length::Fixed(8.0)),
                    text("MangaDex").size(12).color(theme::TEXT_MUTED),
                ]
                .align_x(Alignment::Center),
            )
            .width(Length::Fixed(160.0))
            .height(Length::Fixed(240.0))
            .center_x(Length::Fixed(160.0))
            .center_y(Length::Fixed(240.0))
            .style(theme::card_container)
            .into()
        };

        let cover_container = container(cover_view)
            .style(|_t| container::Style {
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_CARD),
                },
                shadow: iced::Shadow::default(),
                ..Default::default()
            });

        let title_label = text(&self.detail.item.title)
            .size(20)
            .color(theme::TEXT_PRIMARY);

        let status_badge = container(
            text(if self.detail.item.status.is_empty() {
                "Ongoing"
            } else {
                &self.detail.item.status
            })
            .size(11)
            .color(theme::ACCENT_LAVENDER),
        )
        .padding([2, 8])
        .style(theme::badge_violet_container);

        let source_badge = container(
            text("MangaDex")
                .size(11)
                .color(theme::TEXT_SECONDARY),
        )
        .padding([2, 8])
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::BG_CARD)),
            border: Border {
                color: theme::BORDER_SUBTLE,
                width: 1.0,
                radius: iced::border::Radius::from(theme::RADIUS_BADGE),
            },
            text_color: Some(theme::TEXT_SECONDARY),
            shadow: iced::Shadow::default(),
        });

        let badges = row![status_badge, source_badge]
            .spacing(8)
            .align_y(Alignment::Center);

        let syn_text = if self.detail.item.description.trim().is_empty() {
            "No synopsis available."
        } else {
            &self.detail.item.description
        };

        let synopsis = text(syn_text)
            .size(12)
            .line_height(1.6)
            .color(theme::TEXT_SECONDARY)
            .wrapping(text::Wrapping::Word);

        let add_btn_color = if self.in_library { Color::WHITE } else { theme::ICON_INACTIVE };
        let add_text_color = if self.in_library { Color::WHITE } else { theme::TEXT_PRIMARY };
        let add_library_btn = button(
            row![
                if self.in_library {
                    icons::icon_check_colored(13.0, add_btn_color)
                } else {
                    icons::icon_plus_colored(13.0, add_btn_color)
                },
                text(if self.in_library {
                    "In Library"
                } else {
                    "Add to Library"
                })
                .size(12)
                .color(add_text_color),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .style(if self.in_library {
            theme::primary_button
        } else {
            theme::celestial_button
        })
        .padding([6, 14])
        .on_press(DetailMessage::ToggleLibrary);

        let mut tags_row = row![].spacing(6);
        for tag in self.detail.item.tags.iter().take(6) {
            let pill = container(text(tag).size(10).color(theme::TEXT_MUTED))
                .padding([2, 6])
                .style(|_t| container::Style {
                    background: Some(Background::Color(theme::from_hex_alpha(0x14121D, 0.8))),
                    border: Border {
                        color: theme::BORDER_SUBTLE,
                        width: 1.0,
                        radius: iced::border::Radius::from(theme::RADIUS_BADGE),
                    },
                    text_color: Some(theme::TEXT_MUTED),
                    shadow: iced::Shadow::default(),
                });
            tags_row = tags_row.push(pill);
        }

        let right_col = column![
            title_label,
            badges,
            tags_row,
            Space::with_height(Length::Fixed(4.0)),
            synopsis,
            Space::with_height(Length::Fixed(8.0)),
            add_library_btn,
        ]
        .spacing(8)
        .width(Length::Fill);

        row![
            cover_container,
            Space::with_width(Length::Fixed(20.0)),
            right_col,
        ]
        .width(Length::Fill)
        .align_y(Alignment::Start)
        .into()
    }

    fn render_chapter_controls(&self) -> Element<'_, DetailMessage> {
        let total_count = self.detail.chapters.len();
        let selected_count = self.selected_chapters.len();

        let count_label = text(format!("Chapters ({})", total_count))
            .size(15)
            .color(theme::TEXT_PRIMARY);

        let select_all_btn = button(text("Select All").size(11))
            .style(theme::ghost_button)
            .padding([4, 8])
            .on_press(DetailMessage::SelectAllChapters);

        let deselect_btn = button(text("Clear").size(11))
            .style(theme::ghost_button)
            .padding([4, 8])
            .on_press(DetailMessage::DeselectAllChapters);

        let dl_btn_color = if selected_count > 0 { Color::WHITE } else { theme::ICON_INACTIVE };
        let dl_text_color = if selected_count > 0 { Color::WHITE } else { theme::TEXT_PRIMARY };
        let download_selected_btn = button(
            row![
                icons::icon_download_colored(13.0, dl_btn_color),
                text(if selected_count > 0 {
                    format!("Download Selected ({})", selected_count)
                } else {
                    "Download Selected".to_string()
                })
                .size(12)
                .color(dl_text_color),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .style(if selected_count > 0 {
            theme::primary_button
        } else {
            theme::celestial_button
        })
        .padding([6, 12]);

        let download_selected_btn = if selected_count > 0 {
            download_selected_btn.on_press(DetailMessage::DownloadSelected)
        } else {
            download_selected_btn
        };

        row![
            count_label,
            Space::with_width(Length::Fixed(12.0)),
            select_all_btn,
            deselect_btn,
            Space::with_width(Length::Fill),
            download_selected_btn,
        ]
        .align_y(Alignment::Center)
        .into()
    }

    fn render_chapter_list(&self) -> Element<'_, DetailMessage> {
        let mut list_col = column![].spacing(4);

        for ch in &self.detail.chapters {
            let is_selected = self.selected_chapters.contains(&ch.id);
            let ch_clone = ch.clone();
            let ch_id = ch.id.clone();

            let cb = checkbox("", is_selected)
                .on_toggle(move |_| DetailMessage::ToggleChapterSelected(ch_id.clone()))
                .size(16);

            let ch_title = if ch.title.trim().is_empty() {
                format!("Chapter {}", ch.chapter_number)
            } else {
                format!("Ch. {} - {}", ch.chapter_number, ch.title)
            };

            let title_el = text(ch_title)
                .size(13)
                .color(theme::TEXT_PRIMARY);

            let lang_badge = container(
                text(ch.language.to_uppercase()).size(10).color(theme::TEXT_MUTED),
            )
            .padding([1, 4])
            .style(theme::badge_violet_container);

            let is_external = ch.external_url.as_deref().is_some_and(|u| !u.trim().is_empty());

            let external_badge: Element<'_, DetailMessage> = if is_external {
                container(
                    text("External").size(10).color(theme::ACCENT_LAVENDER),
                )
                .padding([1, 6])
                .style(|_t| container::Style {
                    background: Some(Background::Color(theme::from_hex_alpha(0x2B1E4A, 0.9))),
                    border: Border {
                        color: theme::ACCENT_PURPLE,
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

            let dl_btn: Element<'_, DetailMessage> = if is_external {
                Space::with_width(Length::Shrink).into()
            } else {
                button(icons::icon_download(13.0))
                    .style(theme::quick_action_button)
                    .padding(4)
                    .on_press(DetailMessage::DownloadChapter(ch_clone.clone()))
                    .into()
            };

            let read_btn = if is_external {
                button(
                    row![
                        icons::icon_globe_colored(12.0, theme::ACCENT_LAVENDER),
                        text("Open Web").size(11).color(theme::TEXT_PRIMARY),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .style(theme::quick_action_button)
                .padding([4, 8])
                .on_press(DetailMessage::ReadChapter(ch_clone))
            } else {
                button(icons::icon_play(13.0))
                    .style(theme::quick_action_button)
                    .padding(4)
                    .on_press(DetailMessage::ReadChapter(ch_clone))
            };

            let item_row = container(
                row![
                    cb,
                    Space::with_width(Length::Fixed(8.0)),
                    title_el,
                    Space::with_width(Length::Fixed(8.0)),
                    lang_badge,
                    Space::with_width(Length::Fixed(6.0)),
                    external_badge,
                    Space::with_width(Length::Fill),
                    dl_btn,
                    Space::with_width(Length::Fixed(6.0)),
                    read_btn,
                ]
                .align_y(Alignment::Center)
                .padding([8, 12]),
            )
            .width(Length::Fill)
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::BG_CARD)),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                },
                shadow: iced::Shadow::default(),
                ..Default::default()
            });

            list_col = list_col.push(item_row);
        }

        list_col.into()
    }
}
