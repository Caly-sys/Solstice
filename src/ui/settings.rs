//! Solstice Settings View
//!
//! Provides reader preferences:
//! - Download directory path picker (with rfd dialog)
//! - MangaDex preferred language ("en", "ja", "es", "fr", "de")
//! - Default reading direction (Right to Left / Left to Right)
//! - Concurrent download limit (1..=8)

use std::path::PathBuf;

use iced::widget::{button, column, container, row, scrollable, text, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};

use crate::types::ReadingDirection;
use crate::ui::icons;
use crate::ui::theme;

#[derive(Debug, Clone)]
pub enum SettingsMessage {
    PickDownloadDir,
    DownloadDirSelected(PathBuf),
    DownloadDirCancelled,
    SetLanguage(String),
    SetReadingDirection(ReadingDirection),
    SetConcurrentDownloads(usize),
    SetInvertArrowKeys(bool),
}

pub struct SettingsView {
    pub download_dir: PathBuf,
    pub preferred_language: String,
    pub default_direction: ReadingDirection,
    pub concurrent_downloads: usize,
    pub invert_arrow_keys: bool,
    pub status_message: Option<String>,
}

impl SettingsView {
    pub fn new(
        download_dir: PathBuf,
        preferred_language: String,
        default_direction: ReadingDirection,
        concurrent_downloads: usize,
        invert_arrow_keys: bool,
    ) -> Self {
        Self {
            download_dir,
            preferred_language,
            default_direction,
            concurrent_downloads,
            invert_arrow_keys,
            status_message: None,
        }
    }

    pub fn update(&mut self, message: SettingsMessage) -> Task<SettingsMessage> {
        match message {
            SettingsMessage::PickDownloadDir => Task::perform(
                async {
                    let handle = rfd::AsyncFileDialog::new()
                        .set_title("Select Manga Download Folder")
                        .pick_folder()
                        .await;
                    handle.map(|h| h.path().to_path_buf())
                },
                |res| {
                    if let Some(path) = res {
                        SettingsMessage::DownloadDirSelected(path)
                    } else {
                        SettingsMessage::DownloadDirCancelled
                    }
                },
            ),
            SettingsMessage::DownloadDirSelected(path) => {
                self.download_dir = path;
                self.status_message = Some("Download directory updated".to_string());
                Task::none()
            }
            SettingsMessage::DownloadDirCancelled => Task::none(),
            SettingsMessage::SetLanguage(lang) => {
                if !lang.is_empty() {
                    self.preferred_language = lang;
                    self.status_message = Some("Language preference updated".to_string());
                }
                Task::none()
            }
            SettingsMessage::SetReadingDirection(dir) => {
                self.default_direction = dir;
                self.status_message = Some("Reading direction updated".to_string());
                Task::none()
            }
            SettingsMessage::SetConcurrentDownloads(limit) => {
                self.concurrent_downloads = limit.clamp(1, 8);
                self.status_message = Some("Concurrent download limit updated".to_string());
                Task::none()
            }
            SettingsMessage::SetInvertArrowKeys(invert) => {
                self.invert_arrow_keys = invert;
                self.status_message = Some(if invert {
                    "Arrow keys set to Inverted (Manga RTL)".to_string()
                } else {
                    "Arrow keys set to Standard (Right = Next)".to_string()
                });
                Task::none()
            }
        }
    }

    pub fn view(&self) -> Element<'_, SettingsMessage> {
        let header = row![
            icons::icon_settings_colored(18.0, theme::ICON_LAVENDER),
            text("Settings")
                .size(17)
                .color(theme::TEXT_PRIMARY),
            Space::with_width(Length::Fill),
            if let Some(ref msg) = self.status_message {
                text(msg).size(12).color(theme::SUCCESS_STAR)
            } else {
                text("Preferences & Storage").size(12).color(theme::TEXT_MUTED)
            },
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        // Card 1: Storage & Downloads
        let storage_card = render_card(
            "Storage & Downloads",
            "Folder location where downloaded chapters and CBZ archives are stored",
            column![
                row![
                    container(
                        text(self.download_dir.to_string_lossy().to_string())
                            .size(12)
                            .color(theme::TEXT_PRIMARY),
                    )
                    .width(Length::Fill)
                    .padding([8, 12])
                    .style(|_t| container::Style {
                        background: Some(Background::Color(theme::BG_DEEP)),
                        border: Border {
                            color: theme::BORDER_SUBTLE,
                            width: 1.0,
                            radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                        },
                        shadow: iced::Shadow::default(),
                        ..Default::default()
                    }),
                    Space::with_width(Length::Fixed(8.0)),
                    button(
                        row![
                            icons::icon_folder_colored(13.0, Color::WHITE),
                            text("Browse...").size(12).color(Color::WHITE),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .style(theme::primary_button)
                    .padding([8, 14])
                    .on_press(SettingsMessage::PickDownloadDir),
                ]
                .align_y(Alignment::Center),
            ]
            .into(),
        );

        // Card 2: MangaDex Content Preferences
        let languages = [
            ("en", "English"),
            ("ja", "Japanese"),
            ("es", "Spanish"),
            ("fr", "French"),
            ("de", "German"),
            ("pt-br", "Portuguese"),
        ];

        let mut lang_buttons = row![].spacing(8).align_y(Alignment::Center);
        for (code, label) in languages {
            let is_selected = self.preferred_language == code;
            let btn = button(
                text(format!("{} ({})", label, code))
                    .size(12)
                    .color(if is_selected { Color::WHITE } else { theme::TEXT_SECONDARY }),
            )
            .style(if is_selected {
                theme::primary_button
            } else {
                theme::ghost_button
            })
            .padding([6, 12])
            .on_press(SettingsMessage::SetLanguage(code.to_string()));

            lang_buttons = lang_buttons.push(btn);
        }

        let mangadex_card = render_card(
            "MangaDex Language",
            "Preferred chapter translation language when browsing MangaDex sources",
            lang_buttons.into(),
        );

        // Card 3: Reading Direction
        let is_rtl = self.default_direction == ReadingDirection::RightToLeft;
        let is_ltr = self.default_direction == ReadingDirection::LeftToRight;

        let rtl_btn = button(
            text("Right to Left (Manga)")
                .size(12)
                .color(if is_rtl { Color::WHITE } else { theme::TEXT_SECONDARY }),
        )
        .style(if is_rtl { theme::primary_button } else { theme::ghost_button })
        .padding([6, 14])
        .on_press(SettingsMessage::SetReadingDirection(ReadingDirection::RightToLeft));

        let ltr_btn = button(
            text("Left to Right (Western)")
                .size(12)
                .color(if is_ltr { Color::WHITE } else { theme::TEXT_SECONDARY }),
        )
        .style(if is_ltr { theme::primary_button } else { theme::ghost_button })
        .padding([6, 14])
        .on_press(SettingsMessage::SetReadingDirection(ReadingDirection::LeftToRight));

        let direction_row = row![rtl_btn, ltr_btn].spacing(8);

        let reader_card = render_card(
            "Default Reading Direction",
            "Reading layout direction applied when opening new manga or comic books",
            direction_row.into(),
        );

        // Card 4: Concurrent Downloads
        let count = self.concurrent_downloads;
        let dec_btn = button(icons::icon_chevron_left_colored(14.0, theme::ICON_INACTIVE))
            .style(theme::quick_action_button)
            .padding(6)
            .on_press(SettingsMessage::SetConcurrentDownloads(count.saturating_sub(1)));

        let inc_btn = button(icons::icon_chevron_right_colored(14.0, theme::ICON_INACTIVE))
            .style(theme::quick_action_button)
            .padding(6)
            .on_press(SettingsMessage::SetConcurrentDownloads(count + 1));

        let count_display = container(
            text(format!("{} simultaneous tasks", count))
                .size(12)
                .color(theme::TEXT_PRIMARY),
        )
        .padding([6, 16])
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::BG_DEEP)),
            border: Border {
                color: theme::BORDER_SUBTLE,
                width: 1.0,
                radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
            },
            shadow: iced::Shadow::default(),
            ..Default::default()
        });

        let concurrency_row = row![dec_btn, count_display, inc_btn]
            .spacing(8)
            .align_y(Alignment::Center);

        let network_card = render_card(
            "Concurrent Downloads",
            "Maximum number of chapter downloads executing simultaneously in the background",
            concurrency_row.into(),
        );

        // Card 5: Arrow Keys Navigation
        let is_std = !self.invert_arrow_keys;
        let is_inv = self.invert_arrow_keys;

        let std_btn = button(
            text("Standard (Right = Next, Left = Prev)")
                .size(12)
                .color(if is_std { Color::WHITE } else { theme::TEXT_SECONDARY }),
        )
        .style(if is_std { theme::primary_button } else { theme::ghost_button })
        .padding([6, 14])
        .on_press(SettingsMessage::SetInvertArrowKeys(false));

        let inv_btn = button(
            text("Inverted (Manga RTL: Left = Next)")
                .size(12)
                .color(if is_inv { Color::WHITE } else { theme::TEXT_SECONDARY }),
        )
        .style(if is_inv { theme::primary_button } else { theme::ghost_button })
        .padding([6, 14])
        .on_press(SettingsMessage::SetInvertArrowKeys(true));

        let arrow_row = row![std_btn, inv_btn].spacing(8);

        let arrow_card = render_card(
            "Arrow Keys Navigation",
            "Determines whether horizontal arrow keys advance forward chronologically (Standard) or follow Manga RTL order",
            arrow_row.into(),
        );

        let content = column![
            header,
            Space::with_height(Length::Fixed(16.0)),
            storage_card,
            Space::with_height(Length::Fixed(12.0)),
            mangadex_card,
            Space::with_height(Length::Fixed(12.0)),
            reader_card,
            Space::with_height(Length::Fixed(12.0)),
            arrow_card,
            Space::with_height(Length::Fixed(12.0)),
            network_card,
        ]
        .spacing(4)
        .padding([16, 24]);

        scrollable(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::celestial_scrollable)
            .into()
    }
}

fn render_card<'a, Message: 'a>(
    title: &'static str,
    description: &'static str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    container(
        column![
            text(title)
                .size(14)
                .color(theme::TEXT_PRIMARY),
            Space::with_height(Length::Fixed(2.0)),
            text(description)
                .size(11)
                .color(theme::TEXT_MUTED),
            Space::with_height(Length::Fixed(12.0)),
            control,
        ]
        .spacing(2)
        .padding([14, 16]),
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
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_view_update() {
        let mut view = SettingsView::new(
            PathBuf::from("/downloads"),
            "en".into(),
            ReadingDirection::RightToLeft,
            4,
            false,
        );
        {
            let _element = view.view();
        }

        let _ = view.update(SettingsMessage::SetLanguage("ja".into()));
        assert_eq!(view.preferred_language, "ja");

        let _ = view.update(SettingsMessage::SetReadingDirection(ReadingDirection::LeftToRight));
        assert_eq!(view.default_direction, ReadingDirection::LeftToRight);

        let _ = view.update(SettingsMessage::SetConcurrentDownloads(6));
        assert_eq!(view.concurrent_downloads, 6);

        let _ = view.update(SettingsMessage::SetInvertArrowKeys(true));
        assert!(view.invert_arrow_keys);

        let _ = view.update(SettingsMessage::DownloadDirSelected(PathBuf::from("/custom/path")));
        assert_eq!(view.download_dir, PathBuf::from("/custom/path"));
    }
}
