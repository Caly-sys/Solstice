//! Solstice Downloads Queue View
//!
//! Mihon-style downloads view:
//! - Active queue with real-time page progress bars
//! - Pause, resume, and cancel buttons
//! - Completed downloads list

use iced::widget::{
    button, column, container, progress_bar, row, scrollable, text, Space,
};
use iced::{Alignment, Background, Border, Element, Length, Task};

use crate::types::{DownloadStatus, DownloadTask};
use crate::ui::icons;
use crate::ui::theme;

#[derive(Debug, Clone)]
pub enum DownloadsMessage {
    PauseTask(String),
    ResumeTask(String),
    CancelTask(String),
    ClearCompleted,
    TasksUpdated(Vec<DownloadTask>),
}

#[derive(Default)]
pub struct DownloadsView {
    pub tasks: Vec<DownloadTask>,
}

impl DownloadsView {
    pub fn update(&mut self, message: DownloadsMessage) -> Task<DownloadsMessage> {
        match message {
            DownloadsMessage::TasksUpdated(tasks) => {
                self.tasks = tasks;
                Task::none()
            }
            DownloadsMessage::PauseTask(ref id) => {
                if let Some(t) = self.tasks.iter_mut().find(|t| &t.id == id) {
                    t.status = DownloadStatus::Paused;
                }
                Task::none()
            }
            DownloadsMessage::ResumeTask(ref id) => {
                if let Some(t) = self.tasks.iter_mut().find(|t| &t.id == id) {
                    t.status = DownloadStatus::Pending;
                }
                Task::none()
            }
            DownloadsMessage::CancelTask(ref id) => {
                self.tasks.retain(|t| &t.id != id);
                Task::none()
            }
            DownloadsMessage::ClearCompleted => {
                self.tasks.retain(|t| !matches!(t.status, DownloadStatus::Completed));
                Task::none()
            }
        }
    }

    pub fn view(&self) -> Element<'_, DownloadsMessage> {
        let active_tasks: Vec<&DownloadTask> = self
            .tasks
            .iter()
            .filter(|t| !matches!(t.status, DownloadStatus::Completed))
            .collect();

        let completed_tasks: Vec<&DownloadTask> = self
            .tasks
            .iter()
            .filter(|t| matches!(t.status, DownloadStatus::Completed))
            .collect();

        let mut header_row = row![
            icons::icon_download_colored(18.0, theme::ICON_LAVENDER),
            text(format!("Download Queue ({})", active_tasks.len()))
                .size(17)
                .color(theme::TEXT_PRIMARY),
            Space::with_width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        if !completed_tasks.is_empty() {
            header_row = header_row.push(
                button(
                    row![
                        icons::icon_trash_colored(12.0, theme::ICON_INACTIVE),
                        text("Clear Completed").size(11).color(theme::TEXT_SECONDARY),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .style(theme::ghost_button)
                .padding([4, 8])
                .on_press(DownloadsMessage::ClearCompleted),
            );
        }

        let header = header_row;

        let active_section: Element<'_, DownloadsMessage> = if active_tasks.is_empty() && completed_tasks.is_empty() {
            container(
                column![
                    icons::icon_download_colored(36.0, theme::ICON_INACTIVE),
                    Space::with_height(Length::Fixed(12.0)),
                    text("No Active Downloads")
                        .size(16)
                        .color(theme::TEXT_PRIMARY),
                    Space::with_height(Length::Fixed(4.0)),
                    text("Chapters added to download will appear here")
                        .size(12)
                        .color(theme::TEXT_MUTED),
                ]
                .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding([48, 0])
            .into()
        } else if active_tasks.is_empty() {
            container(
                text("Queue is empty — all downloads completed")
                    .size(12)
                    .color(theme::TEXT_MUTED),
            )
            .padding([12, 0])
            .into()
        } else {
            let mut col = column![].spacing(8);
            for task in active_tasks {
                col = col.push(render_download_task(task));
            }
            col.into()
        };

        let completed_section: Element<'_, DownloadsMessage> = if !completed_tasks.is_empty() {
            let mut col = column![
                Space::with_height(Length::Fixed(16.0)),
                text(format!("Completed ({})", completed_tasks.len()))
                    .size(14)
                    .color(theme::TEXT_SECONDARY),
                Space::with_height(Length::Fixed(4.0)),
            ]
            .spacing(6);

            for task in completed_tasks {
                col = col.push(render_completed_task(task));
            }
            col.into()
        } else {
            column![].into()
        };

        let content = column![header, Space::with_height(Length::Fixed(12.0)), active_section, completed_section]
            .spacing(4)
            .padding([16, 24]);

        scrollable(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::celestial_scrollable)
            .into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TaskPrimaryAction {
    Pause,
    Resume,
    None,
}

pub(crate) fn primary_action_for_status(status: &DownloadStatus) -> TaskPrimaryAction {
    match status {
        DownloadStatus::Paused | DownloadStatus::Failed(_) => TaskPrimaryAction::Resume,
        DownloadStatus::Pending | DownloadStatus::Downloading { .. } => TaskPrimaryAction::Pause,
        DownloadStatus::Completed => TaskPrimaryAction::None,
    }
}

fn render_download_task<'a>(task: &'a DownloadTask) -> Element<'a, DownloadsMessage> {
    let task_id = task.id.clone();

    let raw_percent = if task.total_pages > 0 {
        (task.downloaded_pages as f32 / task.total_pages as f32) * 100.0
    } else {
        0.0
    };
    let percent = if raw_percent.is_finite() {
        raw_percent.clamp(0.0, 100.0)
    } else {
        0.0
    };

    let title_line = row![
        text(&task.manga_title)
            .size(13)
            .color(theme::TEXT_PRIMARY),
        text("—").size(12).color(theme::TEXT_MUTED),
        text(format!("Ch. {}", task.chapter_number))
            .size(12)
            .color(theme::ACCENT_LAVENDER),
        Space::with_width(Length::Fill),
        text(format!(
            "{}/{} pages ({:.0}%)",
            task.downloaded_pages, task.total_pages, percent
        ))
        .size(11)
        .color(theme::TEXT_SECONDARY),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let progress = progress_bar(0.0..=100.0, percent)
        .style(theme::celestial_progress)
        .height(Length::Fixed(5.0));

    let status_text = match &task.status {
        DownloadStatus::Pending => text("Pending...").size(11).color(theme::TEXT_MUTED),
        DownloadStatus::Downloading { .. } => text("Downloading...").size(11).color(theme::ACCENT_VIOLET),
        DownloadStatus::Completed => text("Completed").size(11).color(theme::SUCCESS_STAR),
        DownloadStatus::Failed(e) => text(format!("Failed: {}", e)).size(11).color(theme::ACCENT_DANGER),
        DownloadStatus::Paused => text("Paused").size(11).color(theme::TEXT_MUTED),
    };

    let cancel_btn = button(icons::icon_trash(12.0))
        .style(theme::quick_action_button)
        .padding(4)
        .on_press(DownloadsMessage::CancelTask(task_id.clone()));

    let mut action_row = row![status_text, Space::with_width(Length::Fill)]
        .align_y(Alignment::Center);

    match primary_action_for_status(&task.status) {
        TaskPrimaryAction::Resume => {
            let resume_btn = button(icons::icon_play(12.0))
                .style(theme::quick_action_button)
                .padding(4)
                .on_press(DownloadsMessage::ResumeTask(task_id));
            action_row = action_row
                .push(resume_btn)
                .push(Space::with_width(Length::Fixed(4.0)));
        }
        TaskPrimaryAction::Pause => {
            let pause_btn = button(icons::icon_pause(12.0))
                .style(theme::quick_action_button)
                .padding(4)
                .on_press(DownloadsMessage::PauseTask(task_id));
            action_row = action_row
                .push(pause_btn)
                .push(Space::with_width(Length::Fixed(4.0)));
        }
        TaskPrimaryAction::None => {}
    }

    action_row = action_row.push(cancel_btn);

    container(
        column![title_line, progress, action_row]
            .spacing(8)
            .padding([10, 14]),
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

fn render_completed_task<'a>(task: &'a DownloadTask) -> Element<'a, DownloadsMessage> {
    container(
        row![
            icons::icon_check_colored(13.0, theme::SUCCESS_STAR),
            Space::with_width(Length::Fixed(6.0)),
            text(&task.manga_title)
                .size(12)
                .color(theme::TEXT_PRIMARY),
            text(format!("— Ch. {}", task.chapter_number))
                .size(11)
                .color(theme::ACCENT_LAVENDER),
            Space::with_width(Length::Fill),
            text("Saved to Library")
                .size(10)
                .color(theme::SUCCESS_STAR),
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
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::DownloadStatus;

    #[test]
    fn test_downloads_view_empty_renders_safely() {
        let view = DownloadsView::default();
        let _element = view.view();
    }

    #[test]
    fn test_downloads_view_renders_zero_page_tasks_without_panic() {
        let view = DownloadsView {
            tasks: vec![
                DownloadTask {
                    id: "task-zero".into(),
                    manga_id: "m-1".into(),
                    manga_title: "Zero Page Manga".into(),
                    chapter_id: "c-1".into(),
                    chapter_number: "1".into(),
                    total_pages: 0,
                    downloaded_pages: 0,
                    status: DownloadStatus::Downloading {
                        current_page: 0,
                        total_pages: 0,
                    },
                    source_id: "mangadex".into(),
                },
                DownloadTask {
                    id: "task-completed".into(),
                    manga_id: "m-2".into(),
                    manga_title: "Completed Manga".into(),
                    chapter_id: "c-2".into(),
                    chapter_number: "2".into(),
                    total_pages: 15,
                    downloaded_pages: 15,
                    status: DownloadStatus::Completed,
                    source_id: "mangadex".into(),
                },
                DownloadTask {
                    id: "task-paused".into(),
                    manga_id: "m-3".into(),
                    manga_title: "Paused Manga".into(),
                    chapter_id: "c-3".into(),
                    chapter_number: "3".into(),
                    total_pages: 20,
                    downloaded_pages: 5,
                    status: DownloadStatus::Paused,
                    source_id: "mangadex".into(),
                },
            ],
        };

        let _element = view.view();
    }

    #[test]
    fn test_downloads_clear_completed() {
        let mut view = DownloadsView {
            tasks: vec![
                DownloadTask {
                    id: "task-1".into(),
                    manga_id: "m-1".into(),
                    manga_title: "Active".into(),
                    chapter_id: "c-1".into(),
                    chapter_number: "1".into(),
                    total_pages: 10,
                    downloaded_pages: 2,
                    status: DownloadStatus::Pending,
                    source_id: "mangadex".into(),
                },
                DownloadTask {
                    id: "task-2".into(),
                    manga_id: "m-2".into(),
                    manga_title: "Finished".into(),
                    chapter_id: "c-2".into(),
                    chapter_number: "2".into(),
                    total_pages: 10,
                    downloaded_pages: 10,
                    status: DownloadStatus::Completed,
                    source_id: "mangadex".into(),
                },
            ],
        };

        assert_eq!(view.tasks.len(), 2);
        let _ = view.update(DownloadsMessage::ClearCompleted);
        assert_eq!(view.tasks.len(), 1);
        assert_eq!(view.tasks[0].id, "task-1");
    }

    #[test]
    fn test_primary_action_for_download_status() {
        assert_eq!(
            primary_action_for_status(&DownloadStatus::Failed("network error".into())),
            TaskPrimaryAction::Resume
        );
        assert_eq!(
            primary_action_for_status(&DownloadStatus::Paused),
            TaskPrimaryAction::Resume
        );
        assert_eq!(
            primary_action_for_status(&DownloadStatus::Pending),
            TaskPrimaryAction::Pause
        );
        assert_eq!(
            primary_action_for_status(&DownloadStatus::Downloading {
                current_page: 2,
                total_pages: 10,
            }),
            TaskPrimaryAction::Pause
        );
        assert_eq!(
            primary_action_for_status(&DownloadStatus::Completed),
            TaskPrimaryAction::None
        );

        let view = DownloadsView {
            tasks: vec![DownloadTask {
                id: "task-failed".into(),
                manga_id: "m-fail".into(),
                manga_title: "Failed Manga".into(),
                chapter_id: "c-fail".into(),
                chapter_number: "4".into(),
                total_pages: 10,
                downloaded_pages: 3,
                status: DownloadStatus::Failed("timeout".into()),
                source_id: "mangadex".into(),
            }],
        };
        let _element = view.view();
    }
}
