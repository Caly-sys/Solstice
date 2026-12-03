//! Solstice Settings View
//!
//! Provides reader preferences:
//! - Download directory path picker (with rfd dialog)
//! - MangaDex preferred language ("en", "ja", "es", "fr", "de")
//! - Default reading direction (Right to Left / Left to Right)
//! - Concurrent page download limit (1..=8)

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};

use crate::sources::{json_manifest, validate_source_url, PRIMARY_SOURCE_ID};
use crate::types::{CustomSourceConfig, ReadingDirection, SourceAuth, SourceKind};
use crate::ui::icons;
use crate::ui::theme;

pub const DEFAULT_JSON_MANIFEST_TEMPLATE: &str = r#"{
  "name": "Custom Catalog",
  "base_url": "https://example.org/api",
  "endpoints": {
    "popular": "/popular?page={page}",
    "search": "/search?q={query}&page={page}",
    "chapters": "/manga/{manga_id}/chapters",
    "pages": "/chapters/{chapter_id}/pages"
  },
  "selectors": {
    "items_path": "items",
    "id_path": "id",
    "title_path": "title",
    "cover_path": "cover"
  }
}"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceAuthKind {
    #[default]
    None,
    Basic,
    Bearer,
    ApiKey,
}

impl SourceAuthKind {
    pub fn label(self) -> &'static str {
        match self {
            SourceAuthKind::None => "None",
            SourceAuthKind::Basic => "Basic Auth",
            SourceAuthKind::Bearer => "Bearer Token",
            SourceAuthKind::ApiKey => "API Key",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SourceFormState {
    pub is_open: bool,
    pub editing_id: Option<String>,
    pub kind: SourceKind,
    pub name: String,
    pub base_url: String,
    pub auth_kind: SourceAuthKind,
    pub username: String,
    pub password: String,
    pub token: String,
    pub api_key_header: String,
    pub api_key_value: String,
    pub manifest_json: String,
    pub testing: bool,
    pub test_result: Option<Result<String, String>>,
    pub validation_error: Option<String>,
}

impl Default for SourceFormState {
    fn default() -> Self {
        Self {
            is_open: false,
            editing_id: None,
            kind: SourceKind::Suwayomi,
            name: String::new(),
            base_url: String::new(),
            auth_kind: SourceAuthKind::None,
            username: String::new(),
            password: String::new(),
            token: String::new(),
            api_key_header: String::new(),
            api_key_value: String::new(),
            manifest_json: String::new(),
            testing: false,
            test_result: None,
            validation_error: None,
        }
    }
}

impl SourceFormState {
    pub fn open_new() -> Self {
        Self {
            is_open: true,
            kind: SourceKind::Suwayomi,
            api_key_header: "X-API-Key".to_string(),
            manifest_json: DEFAULT_JSON_MANIFEST_TEMPLATE.to_string(),
            ..Default::default()
        }
    }

    pub fn from_config(cfg: &CustomSourceConfig) -> Self {
        let (auth_kind, username, password, token, api_key_header, api_key_value) = match &cfg.auth
        {
            SourceAuth::None => (
                SourceAuthKind::None,
                String::new(),
                String::new(),
                String::new(),
                "X-API-Key".to_string(),
                String::new(),
            ),
            SourceAuth::Basic { username, password } => (
                SourceAuthKind::Basic,
                username.clone(),
                password.clone(),
                String::new(),
                "X-API-Key".to_string(),
                String::new(),
            ),
            SourceAuth::Bearer { token } => (
                SourceAuthKind::Bearer,
                String::new(),
                String::new(),
                token.clone(),
                "X-API-Key".to_string(),
                String::new(),
            ),
            SourceAuth::ApiKey { header_name, value } => (
                SourceAuthKind::ApiKey,
                String::new(),
                String::new(),
                String::new(),
                header_name.clone(),
                value.clone(),
            ),
        };

        Self {
            is_open: true,
            editing_id: Some(cfg.id.clone()),
            kind: if cfg.kind == SourceKind::MangaDex {
                SourceKind::Suwayomi
            } else {
                cfg.kind
            },
            name: cfg.name.clone(),
            base_url: cfg.base_url.clone(),
            auth_kind,
            username,
            password,
            token,
            api_key_header,
            api_key_value,
            manifest_json: cfg
                .manifest_json
                .clone()
                .unwrap_or_else(|| DEFAULT_JSON_MANIFEST_TEMPLATE.to_string()),
            testing: false,
            test_result: None,
            validation_error: None,
        }
    }

    /// Validates form inputs and constructs a `CustomSourceConfig`.
    pub fn build_config(
        &self,
        existing_sources: &[CustomSourceConfig],
    ) -> Result<CustomSourceConfig, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Source name is required".to_string());
        }
        if self.kind == SourceKind::MangaDex {
            return Err("MangaDex is already configured as the built-in primary source".to_string());
        }

        let normalized_url =
            validate_source_url(&self.base_url).map_err(|e| e.to_string())?;

        let auth = match self.auth_kind {
            SourceAuthKind::None => SourceAuth::None,
            SourceAuthKind::Basic => {
                if self.username.trim().is_empty() {
                    return Err("Username is required for Basic auth".to_string());
                }
                if self.username.chars().any(char::is_control)
                    || self.password.chars().any(char::is_control)
                {
                    return Err("Credentials cannot contain control characters".to_string());
                }
                SourceAuth::Basic {
                    username: self.username.trim().to_string(),
                    password: self.password.clone(),
                }
            }
            SourceAuthKind::Bearer => {
                let tok = self.token.trim();
                if tok.is_empty() {
                    return Err("Bearer token cannot be empty".to_string());
                }
                if tok.chars().any(char::is_control) {
                    return Err("Bearer token contains invalid control characters".to_string());
                }
                SourceAuth::Bearer {
                    token: tok.to_string(),
                }
            }
            SourceAuthKind::ApiKey => {
                let header = self.api_key_header.trim();
                let val = self.api_key_value.trim();
                if header.is_empty() || val.is_empty() {
                    return Err("Both header name and API key value are required".to_string());
                }
                if header.chars().any(|c| c.is_control() || c == ':' || c.is_whitespace()) {
                    return Err("Invalid HTTP header name for API key".to_string());
                }
                if val.chars().any(char::is_control) {
                    return Err("API key contains invalid control characters".to_string());
                }
                SourceAuth::ApiKey {
                    header_name: header.to_string(),
                    value: val.to_string(),
                }
            }
        };

        let manifest_json = if self.kind == SourceKind::JsonManifest {
            let trimmed = self.manifest_json.trim();
            if trimmed.is_empty() {
                return Err("JSON manifest definition is required".to_string());
            }
            let _ = json_manifest::parse_and_validate_manifest(trimmed)
                .map_err(|e| e.to_string())?;
            Some(trimmed.to_string())
        } else {
            None
        };

        let id = if let Some(ref existing) = self.editing_id {
            existing.clone()
        } else {
            generate_source_slug(name, existing_sources)
        };

        let enabled = self
            .editing_id
            .as_ref()
            .and_then(|eid| existing_sources.iter().find(|s| &s.id == eid).map(|s| s.enabled))
            .unwrap_or(true);

        Ok(CustomSourceConfig {
            id,
            name: name.to_string(),
            kind: self.kind,
            base_url: normalized_url,
            auth,
            manifest_json,
            enabled,
        })
    }
}

fn generate_source_slug(name: &str, existing: &[CustomSourceConfig]) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let base = slug.trim_matches('-');
    let base = if base.is_empty() || base == PRIMARY_SOURCE_ID {
        "custom-source"
    } else {
        base
    };

    let used: HashSet<&str> = existing.iter().map(|s| s.id.as_str()).collect();
    if !used.contains(base) && base != PRIMARY_SOURCE_ID {
        return base.to_string();
    }
    for n in 2..=1000 {
        let candidate = format!("{base}-{n}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(1001);
    format!("{base}-{ts}")
}

#[derive(Debug, Clone)]
pub enum SettingsMessage {
    PickDownloadDir,
    DownloadDirSelected(PathBuf),
    DownloadDirCancelled,
    SetLanguage(String),
    SetReadingDirection(ReadingDirection),
    SetConcurrentDownloads(usize),
    SetInvertArrowKeys(bool),

    // Custom Sources management
    OpenAddSourceForm,
    EditCustomSource(String),
    CancelSourceForm,
    SetFormKind(SourceKind),
    SetFormName(String),
    SetFormBaseUrl(String),
    SetFormAuthKind(SourceAuthKind),
    SetFormUsername(String),
    SetFormPassword(String),
    SetFormToken(String),
    SetFormApiKeyHeader(String),
    SetFormApiKeyValue(String),
    SetFormManifestJson(String),
    TestFormSource,
    SaveFormSource,
    TestSavedSource(String),
    ToggleCustomSourceEnabled { id: String, enabled: bool },
    DeleteCustomSource(String),
    SourceTestCompleted {
        source_id: Option<String>,
        result: Result<String, String>,
    },
}

pub struct SettingsView {
    pub download_dir: PathBuf,
    pub preferred_language: String,
    pub default_direction: ReadingDirection,
    pub concurrent_downloads: usize,
    pub invert_arrow_keys: bool,
    pub custom_sources: Vec<CustomSourceConfig>,
    pub source_form: SourceFormState,
    pub source_test_results: HashMap<String, Result<String, String>>,
    pub testing_sources: HashSet<String>,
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
            custom_sources: Vec::new(),
            source_form: SourceFormState::default(),
            source_test_results: HashMap::new(),
            testing_sources: HashSet::new(),
            status_message: None,
        }
    }

    pub fn with_custom_sources(mut self, sources: Vec<CustomSourceConfig>) -> Self {
        self.custom_sources = sources;
        self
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
                self.status_message = Some("Concurrent page download limit updated".to_string());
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
            SettingsMessage::OpenAddSourceForm => {
                self.source_form = SourceFormState::open_new();
                Task::none()
            }
            SettingsMessage::EditCustomSource(id) => {
                if let Some(cfg) = self.custom_sources.iter().find(|s| s.id == id) {
                    self.source_form = SourceFormState::from_config(cfg);
                }
                Task::none()
            }
            SettingsMessage::CancelSourceForm => {
                self.source_form = SourceFormState::default();
                Task::none()
            }
            SettingsMessage::SetFormKind(kind) => {
                self.source_form.kind = kind;
                self.source_form.validation_error = None;
                self.source_form.test_result = None;
                if kind == SourceKind::JsonManifest
                    && self.source_form.manifest_json.trim().is_empty()
                {
                    self.source_form.manifest_json = DEFAULT_JSON_MANIFEST_TEMPLATE.to_string();
                }
                Task::none()
            }
            SettingsMessage::SetFormName(v) => {
                self.source_form.name = v;
                self.source_form.validation_error = None;
                Task::none()
            }
            SettingsMessage::SetFormBaseUrl(v) => {
                self.source_form.base_url = v;
                self.source_form.validation_error = None;
                self.source_form.test_result = None;
                Task::none()
            }
            SettingsMessage::SetFormAuthKind(kind) => {
                self.source_form.auth_kind = kind;
                self.source_form.validation_error = None;
                self.source_form.test_result = None;
                Task::none()
            }
            SettingsMessage::SetFormUsername(v) => {
                self.source_form.username = v;
                self.source_form.validation_error = None;
                Task::none()
            }
            SettingsMessage::SetFormPassword(v) => {
                self.source_form.password = v;
                self.source_form.validation_error = None;
                Task::none()
            }
            SettingsMessage::SetFormToken(v) => {
                self.source_form.token = v;
                self.source_form.validation_error = None;
                Task::none()
            }
            SettingsMessage::SetFormApiKeyHeader(v) => {
                self.source_form.api_key_header = v;
                self.source_form.validation_error = None;
                Task::none()
            }
            SettingsMessage::SetFormApiKeyValue(v) => {
                self.source_form.api_key_value = v;
                self.source_form.validation_error = None;
                Task::none()
            }
            SettingsMessage::SetFormManifestJson(v) => {
                self.source_form.manifest_json = v;
                self.source_form.validation_error = None;
                Task::none()
            }
            SettingsMessage::TestFormSource => {
                match self.source_form.build_config(&self.custom_sources) {
                    Ok(_) => {
                        self.source_form.validation_error = None;
                        self.source_form.testing = true;
                        self.source_form.test_result = None;
                    }
                    Err(e) => {
                        self.source_form.validation_error = Some(e);
                        self.source_form.testing = false;
                    }
                }
                Task::none()
            }
            SettingsMessage::SaveFormSource => {
                match self.source_form.build_config(&self.custom_sources) {
                    Ok(cfg) => {
                        self.source_form.validation_error = None;
                        if let Some(pos) = self.custom_sources.iter().position(|s| s.id == cfg.id) {
                            self.custom_sources[pos] = cfg;
                            self.status_message = Some("Custom source updated".to_string());
                        } else {
                            self.custom_sources.push(cfg);
                            self.status_message = Some("Custom source added".to_string());
                        }
                        self.source_form = SourceFormState::default();
                    }
                    Err(e) => {
                        self.source_form.validation_error = Some(e);
                    }
                }
                Task::none()
            }
            SettingsMessage::TestSavedSource(id) => {
                self.testing_sources.insert(id.clone());
                self.source_test_results.remove(&id);
                Task::none()
            }
            SettingsMessage::ToggleCustomSourceEnabled { id, enabled } => {
                if let Some(src) = self.custom_sources.iter_mut().find(|s| s.id == id) {
                    src.enabled = enabled;
                    self.status_message = Some(if enabled {
                        format!("Enabled source '{}'", src.name)
                    } else {
                        format!("Disabled source '{}'", src.name)
                    });
                }
                Task::none()
            }
            SettingsMessage::DeleteCustomSource(id) => {
                self.custom_sources.retain(|s| s.id != id);
                self.source_test_results.remove(&id);
                self.testing_sources.remove(&id);
                if self.source_form.editing_id.as_deref() == Some(id.as_str()) {
                    self.source_form = SourceFormState::default();
                }
                self.status_message = Some("Custom source removed".to_string());
                Task::none()
            }
            SettingsMessage::SourceTestCompleted { source_id, result } => {
                if let Some(id) = source_id {
                    self.testing_sources.remove(&id);
                    self.source_test_results.insert(id, result);
                } else {
                    self.source_form.testing = false;
                    self.source_form.test_result = Some(result);
                }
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

        // Card 4: Concurrent Page Downloads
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
            text(format!("{} simultaneous pages", count))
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
            "Concurrent Page Downloads",
            "Maximum number of page images downloaded simultaneously per active chapter",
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

        let sources_card = render_card(
            "Manga & Catalog Sources",
            "MangaDex is pinned as your built-in primary source. Add custom Suwayomi, OPDS, or JSON servers below.",
            self.render_sources_section(),
        );

        let content = column![
            header,
            Space::with_height(Length::Fixed(16.0)),
            sources_card,
            Space::with_height(Length::Fixed(12.0)),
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

    fn render_sources_section(&self) -> Element<'_, SettingsMessage> {
        let mut col = column![].spacing(10).width(Length::Fill);

        // Pinned Primary MangaDex Row
        let primary_row = container(
            row![
                container(icons::icon_globe_colored(15.0, theme::ACCENT_LAVENDER)),
                column![
                    row![
                        text("MangaDex")
                            .size(13)
                            .color(theme::TEXT_PRIMARY),
                        source_badge("Primary", true),
                        source_badge("Built-in", false),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text("https://api.mangadex.org")
                        .size(11)
                        .color(theme::TEXT_MUTED),
                ]
                .spacing(3),
                Space::with_width(Length::Fill),
                container(icons::icon_check_colored(13.0, theme::SUCCESS_STAR)),
                text("Always Active")
                    .size(11)
                    .color(theme::TEXT_SECONDARY),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([10, 12])
        .style(|_t| container::Style {
            background: Some(Background::Color(theme::BG_DEEP)),
            border: Border {
                color: theme::from_hex_alpha(0xA78BFA, 0.35),
                width: 1.0,
                radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
            },
            text_color: Some(theme::TEXT_PRIMARY),
            shadow: iced::Shadow::default(),
        });

        col = col.push(primary_row);

        // Saved Custom Sources List
        for src in &self.custom_sources {
            let is_testing = self.testing_sources.contains(&src.id);
            let test_res = self.source_test_results.get(&src.id);

            let mut info_col = column![
                row![
                    text(&src.name)
                        .size(13)
                        .color(if src.enabled {
                            theme::TEXT_PRIMARY
                        } else {
                            theme::TEXT_MUTED
                        })
                        .shaping(text::Shaping::Advanced),
                    source_badge(src.kind.display_label(), true),
                    if !src.enabled {
                        source_badge("Disabled", false)
                    } else {
                        source_badge("Enabled", false)
                    },
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text(&src.base_url)
                    .size(11)
                    .color(theme::TEXT_MUTED)
                    .shaping(text::Shaping::Advanced),
            ]
            .spacing(3);

            if is_testing {
                info_col = info_col.push(
                    text("Testing connection...")
                        .size(11)
                        .color(theme::ACCENT_LAVENDER),
                );
            } else if let Some(res) = test_res {
                match res {
                    Ok(ok_msg) => {
                        info_col = info_col.push(
                            text(ok_msg)
                                .size(11)
                                .color(theme::SUCCESS_STAR)
                                .shaping(text::Shaping::Advanced),
                        );
                    }
                    Err(err_msg) => {
                        info_col = info_col.push(
                            text(err_msg)
                                .size(11)
                                .color(theme::ACCENT_DANGER)
                                .shaping(text::Shaping::Advanced),
                        );
                    }
                }
            }

            let toggle_btn = button(
                text(if src.enabled { "Disable" } else { "Enable" })
                    .size(11)
                    .color(theme::TEXT_PRIMARY),
            )
            .style(theme::celestial_button)
            .padding([5, 10])
            .on_press(SettingsMessage::ToggleCustomSourceEnabled {
                id: src.id.clone(),
                enabled: !src.enabled,
            });

            let test_btn = button(
                row![
                    container(icons::icon_refresh_colored(11.0, theme::TEXT_PRIMARY)),
                    text(if is_testing { "Testing..." } else { "Test" })
                        .size(11)
                        .color(theme::TEXT_PRIMARY),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .style(theme::celestial_button)
            .padding([5, 10])
            .on_press_maybe((!is_testing).then_some(SettingsMessage::TestSavedSource(src.id.clone())));

            let edit_btn = button(
                row![
                    container(icons::icon_sliders_colored(11.0, theme::TEXT_PRIMARY)),
                    text("Edit").size(11).color(theme::TEXT_PRIMARY),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .style(theme::celestial_button)
            .padding([5, 10])
            .on_press(SettingsMessage::EditCustomSource(src.id.clone()));

            let del_btn = button(
                container(icons::icon_trash_2_colored(12.0, theme::ACCENT_DANGER)),
            )
            .style(theme::ghost_button)
            .padding([5, 8])
            .on_press(SettingsMessage::DeleteCustomSource(src.id.clone()));

            let item_box = container(
                row![
                    info_col,
                    Space::with_width(Length::Fill),
                    toggle_btn,
                    test_btn,
                    edit_btn,
                    del_btn,
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([10, 12])
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::BG_DEEP)),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                },
                text_color: Some(theme::TEXT_PRIMARY),
                shadow: iced::Shadow::default(),
            });

            col = col.push(item_box);
        }

        // Add Custom Source trigger or Inline Add/Edit Form
        if !self.source_form.is_open {
            col = col.push(
                button(
                    row![
                        container(icons::icon_plus_colored(13.0, Color::WHITE)),
                        text("Add Custom Source").size(12).color(Color::WHITE),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .style(theme::primary_button)
                .padding([7, 14])
                .on_press(SettingsMessage::OpenAddSourceForm),
            );
        } else {
            col = col.push(self.render_source_form());
        }

        col.into()
    }

    fn render_source_form(&self) -> Element<'_, SettingsMessage> {
        let f = &self.source_form;
        let heading = if f.editing_id.is_some() {
            "Edit Custom Source"
        } else {
            "Add Custom Source"
        };

        let mut kind_row = row![text("Kind:").size(12).color(theme::TEXT_SECONDARY)]
            .spacing(8)
            .align_y(Alignment::Center);
        for k in [
            SourceKind::Suwayomi,
            SourceKind::Opds,
            SourceKind::JsonManifest,
        ] {
            let active = f.kind == k;
            kind_row = kind_row.push(
                button(text(k.display_label()).size(11).color(if active {
                    Color::WHITE
                } else {
                    theme::TEXT_SECONDARY
                }))
                .style(if active {
                    theme::primary_button
                } else {
                    theme::ghost_button
                })
                .padding([5, 10])
                .on_press(SettingsMessage::SetFormKind(k)),
            );
        }

        let name_input = text_input("e.g. Home Suwayomi / Komga OPDS", &f.name)
            .on_input(SettingsMessage::SetFormName)
            .style(theme::celestial_input)
            .width(Length::Fill)
            .padding([6, 10]);

        let url_input = text_input("https://... or http://127.0.0.1:4567", &f.base_url)
            .on_input(SettingsMessage::SetFormBaseUrl)
            .style(theme::celestial_input)
            .width(Length::Fill)
            .padding([6, 10]);

        let mut auth_row = row![text("Auth:").size(12).color(theme::TEXT_SECONDARY)]
            .spacing(8)
            .align_y(Alignment::Center);
        for ak in [
            SourceAuthKind::None,
            SourceAuthKind::Basic,
            SourceAuthKind::Bearer,
            SourceAuthKind::ApiKey,
        ] {
            let active = f.auth_kind == ak;
            auth_row = auth_row.push(
                button(text(ak.label()).size(11).color(if active {
                    Color::WHITE
                } else {
                    theme::TEXT_SECONDARY
                }))
                .style(if active {
                    theme::primary_button
                } else {
                    theme::ghost_button
                })
                .padding([5, 10])
                .on_press(SettingsMessage::SetFormAuthKind(ak)),
            );
        }

        let mut form_col = column![
            text(heading).size(13).color(theme::TEXT_PRIMARY),
            kind_row,
            row![
                column![
                    text("Name").size(11).color(theme::TEXT_MUTED),
                    name_input,
                ]
                .spacing(4)
                .width(Length::FillPortion(2)),
                column![
                    text("Base URL (http:// or https://)").size(11).color(theme::TEXT_MUTED),
                    url_input,
                ]
                .spacing(4)
                .width(Length::FillPortion(3)),
            ]
            .spacing(10),
            auth_row,
        ]
        .spacing(10);

        match f.auth_kind {
            SourceAuthKind::None => {}
            SourceAuthKind::Basic => {
                form_col = form_col.push(
                    row![
                        column![
                            text("Username").size(11).color(theme::TEXT_MUTED),
                            text_input("Username", &f.username)
                                .on_input(SettingsMessage::SetFormUsername)
                                .style(theme::celestial_input)
                                .padding([6, 10]),
                        ]
                        .spacing(4)
                        .width(Length::Fill),
                        column![
                            text("Password").size(11).color(theme::TEXT_MUTED),
                            text_input("Password", &f.password)
                                .secure(true)
                                .on_input(SettingsMessage::SetFormPassword)
                                .style(theme::celestial_input)
                                .padding([6, 10]),
                        ]
                        .spacing(4)
                        .width(Length::Fill),
                    ]
                    .spacing(10),
                );
            }
            SourceAuthKind::Bearer => {
                form_col = form_col.push(
                    column![
                        text("Bearer Token").size(11).color(theme::TEXT_MUTED),
                        text_input("Paste bearer token", &f.token)
                            .secure(true)
                            .on_input(SettingsMessage::SetFormToken)
                            .style(theme::celestial_input)
                            .padding([6, 10]),
                    ]
                    .spacing(4),
                );
            }
            SourceAuthKind::ApiKey => {
                form_col = form_col.push(
                    row![
                        column![
                            text("Header Name").size(11).color(theme::TEXT_MUTED),
                            text_input("X-API-Key", &f.api_key_header)
                                .on_input(SettingsMessage::SetFormApiKeyHeader)
                                .style(theme::celestial_input)
                                .padding([6, 10]),
                        ]
                        .spacing(4)
                        .width(Length::FillPortion(2)),
                        column![
                            text("API Key Value").size(11).color(theme::TEXT_MUTED),
                            text_input("API key secret", &f.api_key_value)
                                .secure(true)
                                .on_input(SettingsMessage::SetFormApiKeyValue)
                                .style(theme::celestial_input)
                                .padding([6, 10]),
                        ]
                        .spacing(4)
                        .width(Length::FillPortion(3)),
                    ]
                    .spacing(10),
                );
            }
        }

        if f.kind == SourceKind::JsonManifest {
            form_col = form_col.push(
                column![
                    text("JSON Manifest (name, base_url, endpoints, selectors)")
                        .size(11)
                        .color(theme::TEXT_MUTED),
                    text_input("Paste JSON manifest", &f.manifest_json)
                        .on_input(SettingsMessage::SetFormManifestJson)
                        .style(theme::celestial_input)
                        .width(Length::Fill)
                        .padding([6, 10]),
                ]
                .spacing(4),
            );
        }

        if let Some(ref err) = f.validation_error {
            form_col = form_col.push(
                text(err)
                    .size(11)
                    .color(theme::ACCENT_DANGER)
                    .shaping(text::Shaping::Advanced),
            );
        } else if f.testing {
            form_col = form_col.push(
                text("Testing source endpoint...")
                    .size(11)
                    .color(theme::ACCENT_LAVENDER),
            );
        } else if let Some(ref res) = f.test_result {
            match res {
                Ok(msg) => {
                    form_col = form_col.push(
                        text(msg)
                            .size(11)
                            .color(theme::SUCCESS_STAR)
                            .shaping(text::Shaping::Advanced),
                    );
                }
                Err(msg) => {
                    form_col = form_col.push(
                        text(msg)
                            .size(11)
                            .color(theme::ACCENT_DANGER)
                            .shaping(text::Shaping::Advanced),
                    );
                }
            }
        }

        let actions = row![
            button(
                text(if f.testing {
                    "Testing..."
                } else {
                    "Test Connection"
                })
                .size(12)
                .color(theme::TEXT_PRIMARY),
            )
            .style(theme::celestial_button)
            .padding([7, 12])
            .on_press_maybe((!f.testing).then_some(SettingsMessage::TestFormSource)),
            button(text("Save Source").size(12).color(Color::WHITE))
                .style(theme::primary_button)
                .padding([7, 14])
                .on_press(SettingsMessage::SaveFormSource),
            button(text("Cancel").size(12).color(theme::TEXT_SECONDARY))
                .style(theme::ghost_button)
                .padding([7, 12])
                .on_press(SettingsMessage::CancelSourceForm),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        form_col = form_col.push(actions);

        container(form_col)
            .width(Length::Fill)
            .padding([12, 14])
            .style(|_t| container::Style {
                background: Some(Background::Color(theme::BG_SURFACE)),
                border: Border {
                    color: theme::BORDER_SUBTLE,
                    width: 1.0,
                    radius: iced::border::Radius::from(theme::RADIUS_BUTTON),
                },
                text_color: Some(theme::TEXT_PRIMARY),
                shadow: iced::Shadow::default(),
            })
            .into()
    }
}

fn source_badge<'a>(label: &'a str, accent: bool) -> Element<'a, SettingsMessage> {
    container(
        text(label).size(10).color(if accent {
            theme::ACCENT_LAVENDER
        } else {
            theme::TEXT_MUTED
        }),
    )
    .padding([2, 6])
    .style(move |_t| container::Style {
        background: Some(Background::Color(if accent {
            theme::from_hex_alpha(0x7C3AED, 0.20)
        } else {
            theme::from_hex_alpha(0x18181B, 0.85)
        })),
        border: Border {
            color: if accent {
                theme::from_hex_alpha(0xA78BFA, 0.45)
            } else {
                theme::BORDER_SUBTLE
            },
            width: 1.0,
            radius: iced::border::Radius::from(4.0),
        },
        text_color: Some(if accent {
            theme::ACCENT_LAVENDER
        } else {
            theme::TEXT_MUTED
        }),
        shadow: iced::Shadow::default(),
    })
    .into()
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
        assert_eq!(
            view.status_message.as_deref(),
            Some("Concurrent page download limit updated")
        );

        let _ = view.update(SettingsMessage::SetInvertArrowKeys(true));
        assert!(view.invert_arrow_keys);

        let _ = view.update(SettingsMessage::DownloadDirSelected(PathBuf::from("/custom/path")));
        assert_eq!(view.download_dir, PathBuf::from("/custom/path"));
    }

    #[test]
    fn test_settings_source_form_validation_and_view_rendering() {
        let mut view = SettingsView::new(
            PathBuf::from("/downloads"),
            "en".into(),
            ReadingDirection::RightToLeft,
            4,
            false,
        );

        // Open form and test invalid scheme rejection
        let _ = view.update(SettingsMessage::OpenAddSourceForm);
        assert!(view.source_form.is_open);
        let _ = view.update(SettingsMessage::SetFormName("My Suwayomi".into()));
        let _ = view.update(SettingsMessage::SetFormBaseUrl("ftp://bad-host".into()));
        let _ = view.update(SettingsMessage::SaveFormSource);
        assert!(view.source_form.validation_error.is_some());
        assert!(view.custom_sources.is_empty());

        // Fix URL + add Basic auth + render form with secret inputs -> save succeeds
        let _ = view.update(SettingsMessage::SetFormBaseUrl("http://127.0.0.1:4567/".into()));
        let _ = view.update(SettingsMessage::SetFormAuthKind(SourceAuthKind::Basic));
        let _ = view.update(SettingsMessage::SetFormUsername("reader".into()));
        let _ = view.update(SettingsMessage::SetFormPassword("supersecret".into()));
        {
            let _el = view.view();
        }
        let _ = view.update(SettingsMessage::SaveFormSource);
        assert!(!view.source_form.is_open);
        assert_eq!(view.custom_sources.len(), 1);
        assert_eq!(view.custom_sources[0].id, "my-suwayomi");
        assert_eq!(view.custom_sources[0].base_url, "http://127.0.0.1:4567");
        assert!(matches!(
            view.custom_sources[0].auth,
            SourceAuth::Basic { .. }
        ));

        // Render saved custom sources list + delete
        {
            let _el = view.view();
        }
        let _ = view.update(SettingsMessage::ToggleCustomSourceEnabled {
            id: "my-suwayomi".into(),
            enabled: false,
        });
        assert!(!view.custom_sources[0].enabled);
        let _ = view.update(SettingsMessage::DeleteCustomSource("my-suwayomi".into()));
        assert!(view.custom_sources.is_empty());
    }

    #[test]
    fn test_default_json_manifest_template_parses_and_uses_valid_placeholders() {
        let manifest = json_manifest::parse_and_validate_manifest(DEFAULT_JSON_MANIFEST_TEMPLATE)
            .expect("DEFAULT_JSON_MANIFEST_TEMPLATE should parse cleanly");
        let chapters = manifest
            .endpoints
            .chapters
            .as_deref()
            .expect("chapters endpoint should be present");
        let pages = manifest
            .endpoints
            .pages
            .as_deref()
            .expect("pages endpoint should be present");
        assert!(
            chapters.contains("{manga_id}"),
            "chapters endpoint must contain {{manga_id}}, got: {chapters}"
        );
        assert!(
            pages.contains("{chapter_id}"),
            "pages endpoint must contain {{chapter_id}}, got: {pages}"
        );
    }
}
