//! Solstice Browse View (MangaDex Default Source)
//!
//! Cover-first grid of online manga from MangaDex.
//! Automatically loads Popular / Latest updates on open.

use std::collections::HashMap;
use std::path::PathBuf;
use iced::widget::{
    button, column, container, row, scrollable, text, text_input, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};

use crate::types::MangaItem;
use crate::ui::components::manga_card::{self, CardMessage};
use crate::ui::icons;
use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrowseCategory {
    #[default]
    Popular,
    Latest,
}

#[derive(Debug, Clone)]
pub enum BrowseMessage {
    SearchChanged(String),
    SearchSubmit,
    CategorySelected(BrowseCategory),
    ItemsLoaded(Vec<MangaItem>),
    CoverCached { manga_id: String, path: PathBuf },
    MangaSelected(String),
    LoadFailed(String),
    CardAction(CardMessage),
}

pub struct BrowseView {
    pub items: Vec<MangaItem>,
    pub cached_covers: HashMap<String, PathBuf>,
    pub search_query: String,
    pub category: BrowseCategory,
    pub is_loading: bool,
    pub error_message: Option<String>,
}

impl Default for BrowseView {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            cached_covers: HashMap::new(),
            search_query: String::new(),
            category: BrowseCategory::Popular,
            is_loading: false,
            error_message: None,
        }
    }
}

impl BrowseView {
    pub fn update(&mut self, message: BrowseMessage) -> Task<BrowseMessage> {
        match message {
            BrowseMessage::SearchChanged(q) => {
                self.search_query = q;
                Task::none()
            }
            BrowseMessage::SearchSubmit => {
                self.is_loading = true;
                self.error_message = None;
                Task::none()
            }
            BrowseMessage::CategorySelected(cat) => {
                self.category = cat;
                self.is_loading = true;
                self.error_message = None;
                Task::none()
            }
            BrowseMessage::ItemsLoaded(items) => {
                self.items = items;
                self.is_loading = false;
                self.error_message = None;
                Task::none()
            }
            BrowseMessage::CoverCached { manga_id, path } => {
                self.cached_covers.insert(manga_id, path);
                Task::none()
            }
            BrowseMessage::MangaSelected(_) => Task::none(),
            BrowseMessage::LoadFailed(err) => {
                self.is_loading = false;
                self.error_message = Some(err);
                Task::none()
            }
            BrowseMessage::CardAction(card_msg) => {
                match card_msg {
                    CardMessage::OpenOnline(id) => {
                        Task::done(BrowseMessage::MangaSelected(id))
                    }
                    _ => Task::none(),
                }
            }
        }
    }

    pub fn view(&self) -> Element<'_, BrowseMessage> {
        let top_filter_bar = self.render_top_filter_bar();

        let content: Element<'_, BrowseMessage> = if self.is_loading && self.items.is_empty() {
            let mut skeleton_grid = row![].spacing(12);
            for _ in 0..12 {
                let shimmer_title = container(text("").size(11))
                    .width(Length::Fixed(100.0))
                    .height(Length::Fixed(12.0))
                    .style(|_t| container::Style {
                        background: Some(Background::Color(theme::from_hex(0x221E33))),
                        border: Border {
                            radius: iced::border::Radius::from(4.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    });

                let shimmer_sub = container(text("").size(10))
                    .width(Length::Fixed(60.0))
                    .height(Length::Fixed(10.0))
                    .style(|_t| container::Style {
                        background: Some(Background::Color(theme::from_hex_alpha(0x221E33, 0.6))),
                        border: Border {
                            radius: iced::border::Radius::from(3.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    });

                let skeleton_card = container(
                    column![
                        icons::icon_sparkles_colored(28.0, theme::from_hex_alpha(0x8B5CF6, 0.4)),
                        Space::with_height(Length::Fixed(16.0)),
                        shimmer_title,
                        Space::with_height(Length::Fixed(6.0)),
                        shimmer_sub,
                    ]
                    .align_x(Alignment::Center),
                )
                .width(Length::Fixed(manga_card::CARD_WIDTH))
                .height(Length::Fixed(manga_card::CARD_HEIGHT))
                .center_x(Length::Fixed(manga_card::CARD_WIDTH))
                .center_y(Length::Fixed(manga_card::CARD_HEIGHT))
                .style(theme::card_container);

                skeleton_grid = skeleton_grid.push(skeleton_card);
            }

            container(skeleton_grid.wrap())
                .width(Length::Fill)
                .padding([12, 16])
                .into()
        } else if let Some(ref err) = self.error_message {
            container(
                column![
                    icons::icon_x_colored(32.0, theme::ACCENT_DANGER),
                    Space::with_height(Length::Fixed(8.0)),
                    text("Could not load from MangaDex")
                        .size(15)
                        .color(theme::TEXT_PRIMARY),
                    text(err).size(12).color(theme::TEXT_MUTED),
                    Space::with_height(Length::Fixed(12.0)),
                    button(text("Try Again").size(12).color(Color::WHITE))
                        .style(theme::primary_button)
                        .padding([6, 14])
                        .on_press(BrowseMessage::CategorySelected(self.category)),
                ]
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .padding([60, 20])
            .into()
        } else if self.items.is_empty() {
            container(
                column![
                    icons::icon_globe_colored(36.0, theme::ICON_INACTIVE),
                    Space::with_height(Length::Fixed(8.0)),
                    text("No manga found").size(15).color(theme::TEXT_PRIMARY),
                ]
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .padding([60, 20])
            .into()
        } else {
            let mut grid = row![].spacing(12);
            for item in &self.items {
                let cached = self.cached_covers.get(&item.id).map(|p| p.as_path());
                let card = manga_card::view_online_card(
                    item,
                    false,
                    cached,
                    BrowseMessage::CardAction,
                );
                grid = grid.push(card);
            }

            container(grid.wrap())
                .width(Length::Fill)
                .padding([12, 16])
                .into()
        };

        let body = column![
            Space::with_height(Length::Fixed(8.0)),
            container(top_filter_bar).center_x(Length::Fill),
            Space::with_height(Length::Fixed(8.0)),
            scrollable(content)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::celestial_scrollable),
        ];

        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::deep_container)
            .into()
    }

    fn render_top_filter_bar(&self) -> Element<'_, BrowseMessage> {
        let is_popular = self.category == BrowseCategory::Popular;
        let is_latest = self.category == BrowseCategory::Latest;

        let popular_icon_color = if is_popular { Color::WHITE } else { theme::ICON_INACTIVE };
        let popular_btn = button(
            row![
                icons::icon_sparkles_colored(13.0, popular_icon_color),
                text("Popular").size(12).color(if is_popular { Color::WHITE } else { theme::TEXT_SECONDARY }),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .style(if is_popular {
            theme::active_tab_button
        } else {
            theme::ghost_button
        })
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 10.0,
            right: 10.0,
        })
        .on_press(BrowseMessage::CategorySelected(BrowseCategory::Popular));

        let latest_icon_color = if is_latest { Color::WHITE } else { theme::ICON_INACTIVE };
        let latest_btn = button(
            row![
                icons::icon_history_colored(13.0, latest_icon_color),
                text("Latest").size(12).color(if is_latest { Color::WHITE } else { theme::TEXT_SECONDARY }),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .style(if is_latest {
            theme::active_tab_button
        } else {
            theme::ghost_button
        })
        .padding(iced::Padding {
            top: 4.0,
            bottom: 4.0,
            left: 10.0,
            right: 10.0,
        })
        .on_press(BrowseMessage::CategorySelected(BrowseCategory::Latest));

        let search_bar = text_input("Search MangaDex...", &self.search_query)
            .on_input(BrowseMessage::SearchChanged)
            .on_submit(BrowseMessage::SearchSubmit)
            .style(theme::celestial_input)
            .width(Length::Fixed(240.0))
            .padding([4, 8]);

        let source_indicator = container(
            row![
                icons::icon_globe_colored(12.0, theme::ACCENT_LAVENDER),
                text("Source: MangaDex").size(11).color(theme::ACCENT_LAVENDER),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .style(theme::badge_violet_container)
        .padding(iced::Padding {
            top: 3.0,
            bottom: 3.0,
            left: 8.0,
            right: 8.0,
        });

        let bar_content = row![
            source_indicator,
            Space::with_width(Length::Fixed(8.0)),
            popular_btn,
            latest_btn,
            Space::with_width(Length::Fixed(8.0)),
            search_bar,
            button(icons::icon_refresh_colored(14.0, theme::ICON_INACTIVE))
                .style(theme::ghost_button)
                .padding(4)
                .on_press(BrowseMessage::CategorySelected(self.category)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        container(bar_content)
            .padding(iced::Padding {
                top: 6.0,
                bottom: 6.0,
                left: 12.0,
                right: 12.0,
            })
            .style(theme::stats_filter_bar_container)
            .into()
    }
}
