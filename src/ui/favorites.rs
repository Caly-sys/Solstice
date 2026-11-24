//! Solstice Favorites View
//!
//! Dedicated view showing favorited manga & local books.
//! If empty, renders a clean celestial empty state:
//! "No favorites yet — click the heart on any manga to save it here"

use iced::widget::{column, container, row, scrollable, text, Space};
use iced::{Alignment, Element, Length, Task};

use crate::db::Database;
use crate::types::BookMetadata;
use crate::ui::components::manga_card::{self, CardMessage};
use crate::ui::icons;
use crate::ui::theme;

#[derive(Debug, Clone)]
pub enum FavoritesMessage {
    Card(CardMessage),
    Refresh,
}

pub struct FavoritesView {
    pub books: Vec<BookMetadata>,
    pub hovered_id: Option<i64>,
    pub db: Option<Database>,
}

impl FavoritesView {
    pub fn new(db: Option<Database>) -> Self {
        let books = if let Some(ref database) = db {
            database
                .list_books(None)
                .unwrap_or_default()
                .into_iter()
                .filter(|b| b.is_favorite)
                .collect()
        } else {
            Vec::new()
        };

        Self {
            books,
            hovered_id: None,
            db,
        }
    }

    pub fn refresh(&mut self) {
        if let Some(ref database) = self.db {
            self.books = database
                .list_books(None)
                .unwrap_or_default()
                .into_iter()
                .filter(|b| b.is_favorite)
                .collect();
        }
    }

    pub fn update(&mut self, message: FavoritesMessage) -> Task<FavoritesMessage> {
        match message {
            FavoritesMessage::Refresh => {
                self.refresh();
                Task::none()
            }
            FavoritesMessage::Card(CardMessage::ToggleFavorite(book_id)) => {
                if let Some(ref database) = self.db {
                    let _ = database.toggle_favorite(book_id);
                    self.refresh();
                }
                Task::none()
            }
            FavoritesMessage::Card(_) => Task::none(),
        }
    }

    pub fn view(&self) -> Element<'_, FavoritesMessage> {
        let header = row![
            icons::icon_heart_colored(18.0, theme::ACCENT_LAVENDER),
            text(format!("Favorites ({})", self.books.len()))
                .size(17)
                .color(theme::TEXT_PRIMARY),
            Space::with_width(Length::Fill),
            text("Saved Manga & Light Novels")
                .size(12)
                .color(theme::TEXT_MUTED),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let content: Element<'_, FavoritesMessage> = if self.books.is_empty() {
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
            let mut grid_col = column![].spacing(14);
            let mut current_row = row![].spacing(12);
            let items_per_row = 5;

            for (idx, book) in self.books.iter().enumerate() {
                let card = manga_card::view_local_card(
                    book,
                    self.hovered_id == book.id,
                    FavoritesMessage::Card,
                );
                current_row = current_row.push(card);

                if (idx + 1) % items_per_row == 0 {
                    grid_col = grid_col.push(current_row);
                    current_row = row![].spacing(12);
                }
            }

            if !self.books.is_empty() && !self.books.len().is_multiple_of(items_per_row) {
                grid_col = grid_col.push(current_row);
            }

            grid_col.into()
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
        assert!(view.books.is_empty());
        {
            let _element = view.view();
        }

        let mut book = BookMetadata::new(
            std::path::PathBuf::from("test.cbz"),
            crate::types::BookFormat::Cbz,
        );
        book.is_favorite = true;
        let id = db.insert_or_update_book(&book).unwrap();

        view.refresh();
        assert_eq!(view.books.len(), 1);
        {
            let _element = view.view();
        }

        let _ = view.update(FavoritesMessage::Card(CardMessage::ToggleFavorite(id)));
        assert_eq!(view.books.len(), 0);
    }
}
