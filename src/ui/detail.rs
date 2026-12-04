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

use crate::types::{
    resolve_online_resume_target, ChapterItem, LastReadRecord, MangaDetail, ResumeTarget,
};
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
    ResumeOrRead {
        chapter_index: usize,
        start_page: usize,
    },
}

pub struct DetailView {
    pub detail: MangaDetail,
    pub cached_cover: Option<PathBuf>,
    pub selected_chapters: HashSet<String>,
    pub in_library: bool,
    pub resume_target: ResumeTarget,
    pub is_loading_chapters: bool,
    pub loading_chapter_id: Option<String>,
    pub back_label: String,
}

impl DetailView {
    pub fn new(detail: MangaDetail, cached_cover: Option<PathBuf>) -> Self {
        let in_library = detail.item.in_library;
        let resume_target = resolve_online_resume_target(&detail.chapters, None);
        Self {
            detail,
            cached_cover,
            selected_chapters: HashSet::new(),
            in_library,
            resume_target,
            is_loading_chapters: false,
            loading_chapter_id: None,
            back_label: "Back to Discover".to_string(),
        }
    }

    /// Marks whether the chapter list is currently loading asynchronously.
    pub fn with_loading_chapters(mut self, loading: bool) -> Self {
        self.is_loading_chapters = loading;
        self
    }

    /// Updates which chapter (if any) is currently opening in the reader.
    pub fn set_loading_chapter(&mut self, chapter_id: Option<String>) {
        self.loading_chapter_id = chapter_id;
    }

    /// Overrides the top-left Back button label to reflect the caller origin view.
    pub fn with_back_label(mut self, label: impl Into<String>) -> Self {
        self.back_label = label.into();
        self
    }

    /// Resolves and attaches the initial Read / Resume target from SQLite history.
    pub fn with_last_read(mut self, last_read: Option<LastReadRecord>) -> Self {
        self.set_last_read(last_read);
        self
    }

    /// Recomputes the Read / Resume target from the latest SQLite history record.
    pub fn set_last_read(&mut self, last_read: Option<LastReadRecord>) {
        self.resume_target =
            resolve_online_resume_target(&self.detail.chapters, last_read.as_ref());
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
                text(self.back_label.as_str()).size(12),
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
        let source_label = if self.detail.item.source.is_empty()
            || self.detail.item.source.eq_ignore_ascii_case("mangadex")
        {
            "MangaDex"
        } else {
            self.detail.item.source.as_str()
        };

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
                    text(source_label).size(12).color(theme::TEXT_MUTED),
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
            text(source_label)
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

        let read_resume_btn = if self.is_loading_chapters {
            button(
                row![
                    icons::icon_play_colored(13.0, theme::TEXT_MUTED),
                    text("Loading...").size(12).color(theme::TEXT_MUTED),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .style(theme::celestial_button)
            .padding([7, 16])
        } else if self.loading_chapter_id.is_some() {
            button(
                row![
                    icons::icon_play_colored(13.0, theme::TEXT_MUTED),
                    text("Loading chapter...").size(12).color(theme::TEXT_MUTED),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .style(theme::celestial_button)
            .padding([7, 16])
        } else if let Some((chapter_index, start_page)) = self.resume_target.target() {
            button(
                row![
                    icons::icon_play_colored(13.0, Color::WHITE),
                    text(self.resume_target.label())
                        .size(12)
                        .color(Color::WHITE),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .style(theme::primary_button)
            .padding([7, 16])
            .on_press(DetailMessage::ResumeOrRead {
                chapter_index,
                start_page,
            })
        } else {
            button(
                row![
                    icons::icon_play_colored(13.0, theme::TEXT_MUTED),
                    text(self.resume_target.label())
                        .size(12)
                        .color(theme::TEXT_MUTED),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .style(theme::celestial_button)
            .padding([7, 16])
        };

        let add_btn_color = if self.in_library {
            theme::ACCENT_LAVENDER
        } else {
            theme::ICON_INACTIVE
        };
        let add_text_color = if self.in_library {
            Color::WHITE
        } else {
            theme::TEXT_PRIMARY
        };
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
            theme::active_tab_button
        } else {
            theme::celestial_button
        })
        .padding([7, 14])
        .on_press(DetailMessage::ToggleLibrary);

        let actions_row = row![read_resume_btn, add_library_btn]
            .spacing(10)
            .align_y(Alignment::Center);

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
            actions_row,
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
        if self.detail.chapters.is_empty() {
            let empty_msg = if self.is_loading_chapters {
                "Loading chapters..."
            } else {
                "No chapters available."
            };
            return container(
                text(empty_msg).size(13).color(theme::TEXT_MUTED),
            )
            .width(Length::Fill)
            .padding([18, 16])
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::BG_CARD)),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                },
                shadow: iced::Shadow::default(),
                ..Default::default()
            })
            .into();
        }

        let mut list_col = column![].spacing(4);

        for (idx, ch) in self.detail.chapters.iter().enumerate() {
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

            let is_resume_target = self.resume_target.target_chapter_index() == Some(idx)
                && self.resume_target.is_resume();

            let progress_badge: Element<'_, DetailMessage> = match &self.resume_target {
                ResumeTarget::ResumePage {
                    chapter_index,
                    page,
                    ..
                } if *chapter_index == idx => container(
                    text(format!("In progress · p. {}", page + 1))
                        .size(10)
                        .color(theme::ACCENT_LAVENDER),
                )
                .padding([1, 6])
                .style(theme::badge_violet_container)
                .into(),
                _ if is_resume_target => container(
                    text("Up next").size(10).color(theme::ACCENT_LAVENDER),
                )
                .padding([1, 6])
                .style(theme::badge_violet_container)
                .into(),
                _ if ch.read => container(
                    text("Read").size(10).color(theme::TEXT_MUTED),
                )
                .padding([1, 6])
                .style(theme::badge_violet_container)
                .into(),
                _ => Space::with_width(Length::Shrink).into(),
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

            let is_loading_this_chapter = self
                .loading_chapter_id
                .as_deref()
                .is_some_and(|id| id == ch.id);

            let read_btn = if is_loading_this_chapter {
                button(
                    text("Loading...").size(11).color(theme::TEXT_MUTED),
                )
                .style(theme::quick_action_button)
                .padding([4, 8])
            } else if is_external {
                let btn = button(
                    row![
                        icons::icon_globe_colored(12.0, theme::ACCENT_LAVENDER),
                        text("Open Web").size(11).color(theme::TEXT_PRIMARY),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .style(theme::quick_action_button)
                .padding([4, 8]);
                if self.loading_chapter_id.is_none() {
                    btn.on_press(DetailMessage::ReadChapter(ch_clone))
                } else {
                    btn
                }
            } else {
                let btn = button(icons::icon_play(13.0))
                    .style(theme::quick_action_button)
                    .padding(4);
                if self.loading_chapter_id.is_none() {
                    btn.on_press(DetailMessage::ReadChapter(ch_clone))
                } else {
                    btn
                }
            };

            let border_color = if is_resume_target {
                theme::BORDER_ACTIVE
            } else {
                theme::BORDER_SUBTLE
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
                    Space::with_width(Length::Fixed(6.0)),
                    progress_badge,
                    Space::with_width(Length::Fill),
                    dl_btn,
                    Space::with_width(Length::Fixed(6.0)),
                    read_btn,
                ]
                .align_y(Alignment::Center)
                .padding([8, 12]),
            )
            .width(Length::Fill)
            .style(move |_t| container::Style {
                background: Some(Background::Color(theme::BG_CARD)),
                border: Border {
                    color: border_color,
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
