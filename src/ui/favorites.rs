//! Solstice Favorites View
//!
//! Dedicated view showing favorited & library-saved manga series.
//! If empty, renders a clean celestial empty state:
//! "No favorites yet — click the heart on any manga to save it here"

use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length, Task};

use crate::db::{Database, SeriesWithChapters};
use crate::ui::components::manga_card::{self, CardMessage};
use crate::ui::icons;
use crate::ui::theme;

#[derive(Debug, Clone)]
pub enum FavoritesMessage {
    Card(CardMessage),
    OpenSeries(i64),
    ToggleSeriesFavorite(i64),
    Refresh,
}

pub struct FavoritesView {
    pub series_list: Vec<SeriesWithChapters>,
    pub hovered_id: Option<i64>,
    pub db: Option<Database>,
}

impl FavoritesView {
    pub fn new(db: Option<Database>) -> Self {
        let series_list = if let Some(ref database) = db {
            database.list_favorite_series().unwrap_or_default()
        } else {
            Vec::new()
        };

        Self {
            series_list,
            hovered_id: None,
            db,
        }
    }

    pub fn refresh(&mut self) {
        if let Some(ref database) = self.db {
            self.series_list = database.list_favorite_series().unwrap_or_default();
        }
    }

    fn remove_from_favorites(&mut self, series_id: i64) {
        if let Some(ref database) = self.db {
            let is_favorite = self
                .series_list
                .iter()
                .find(|s| s.series.id == Some(series_id))
                .is_some_and(|s| s.series.is_favorite);
            if is_favorite {
                let _ = database.toggle_series_favorite(series_id);
            }
            let _ = database.set_series_in_library_by_id(series_id, false);
            self.refresh();
        }
    }

    pub fn update(&mut self, message: FavoritesMessage) -> Task<FavoritesMessage> {
        match message {
            FavoritesMessage::Refresh => {
                self.refresh();
                Task::none()
            }
            FavoritesMessage::Card(CardMessage::ToggleFavorite(series_id))
            | FavoritesMessage::ToggleSeriesFavorite(series_id) => {
                self.remove_from_favorites(series_id);
                Task::none()
            }
            FavoritesMessage::OpenSeries(_) | FavoritesMessage::Card(_) => Task::none(),
        }
    }

    pub fn view(&self) -> Element<'_, FavoritesMessage> {
        let header = row![
            icons::icon_heart_colored(18.0, theme::ACCENT_LAVENDER),
            text(format!("Favorites ({})", self.series_list.len()))
                .size(17)
                .color(theme::TEXT_PRIMARY),
            Space::with_width(Length::Fill),
            text("Saved Manga & Light Novels")
                .size(12)
                .color(theme::TEXT_MUTED),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let content: Element<'_, FavoritesMessage> = if self.series_list.is_empty() {
            container(
                column![
                    icons::icon_heart_colored(40.0, theme::ICON_INACTIVE),
                    Space::with_height(Length::Fixed(14.0)),
                    text("No favorites yet")
                        .size(18)
                        .color(theme::TEXT_PRIMARY),
                    Space::with_height(Length::Fixed(6.0)),
                    text("Click the heart on any manga to save it here")
                        .size(13)
                        .color(theme::TEXT_MUTED),
                ]
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding([80, 0])
            .into()
        } else {
            let mut grid = row![].spacing(14);

            for series in &self.series_list {
                let s_id = series.series.id.unwrap_or(0);
                let is_hovered = self.hovered_id == series.series.id;
                let card = manga_card::view_series_card(
                    series,
                    is_hovered,
                    FavoritesMessage::OpenSeries(s_id),
                );
                let unfavorite_btn = button(
                    row![
                        icons::icon_heart_colored(12.0, theme::ACCENT_LAVENDER),
                        text("Remove").size(11).color(theme::TEXT_SECONDARY),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fixed(manga_card::CARD_WIDTH))
                .style(theme::ghost_button)
                .padding([4, 8])
                .on_press(FavoritesMessage::ToggleSeriesFavorite(s_id));

                let tile = column![card, unfavorite_btn]
                    .spacing(4)
                    .align_x(Alignment::Center);
                grid = grid.push(tile);
            }

            container(grid.wrap()).width(Length::Fill).into()
        };

        let layout = column![header, Space::with_height(Length::Fixed(16.0)), content]
            .spacing(4)
            .padding([16, 24]);

        scrollable(layout)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::celestial_scrollable)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_favorites_view_empty_and_populated() {
        let db = Database::open_in_memory().unwrap();
        let mut view = FavoritesView::new(Some(db.clone()));
        assert!(view.series_list.is_empty());
        {
            let _element = view.view();
        }

        let fav_id = db.get_or_create_series("Berserk", None, None).unwrap();
        assert!(db.toggle_series_favorite(fav_id).unwrap());

        let lib_id = db
            .get_or_create_series("Frieren", Some("mangadex-123"), None)
            .unwrap();
        db.set_series_in_library_by_id(lib_id, true).unwrap();

        view.refresh();
        assert_eq!(view.series_list.len(), 2);
        {
            let _element = view.view();
        }

        let _ = view.update(FavoritesMessage::Card(CardMessage::ToggleFavorite(fav_id)));
        assert_eq!(view.series_list.len(), 1);
        assert_eq!(view.series_list[0].series.id, Some(lib_id));

        let _ = view.update(FavoritesMessage::ToggleSeriesFavorite(lib_id));
        assert_eq!(view.series_list.len(), 0);
    }
}
