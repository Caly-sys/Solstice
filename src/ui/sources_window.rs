//! Native Pop-Out WebView2 Sources Window Controller
//!
//! Spawns a dedicated STA OS thread hosting a `tao` window + `wry` WebView2
//! surface rendering the embedded HakuNeko-style Connector Library UI
//! (`assets/sources_window/index.html`). Communicates asynchronously with the
//! main Iced application over typed IPC DTOs (`SourcesWindowCommand` / `SourcesWindowEvent`),
//! never exposing raw stored credentials to JavaScript.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::types::{
    CustomSourceConfig, SourceAuth, SourceCatalogIndex, SourceKind,
};

#[cfg(target_os = "windows")]
const SOURCES_WINDOW_HTML: &str = include_str!("../../assets/sources_window/index.html");

/// Safe view of an installed custom source pushed to the WebView UI.
/// Never contains raw passwords, bearer tokens, or API key secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledSourceDto {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    pub kind_label: String,
    pub base_url: String,
    pub enabled: bool,
    pub is_primary: bool,
    pub auth_kind: String,
    pub has_credentials: bool,
    pub manifest_json: Option<String>,
}

impl InstalledSourceDto {
    pub fn from_config(cfg: &CustomSourceConfig) -> Self {
        let (auth_kind, has_credentials) = match &cfg.auth {
            SourceAuth::None => ("none".to_string(), false),
            SourceAuth::Basic { .. } => ("basic".to_string(), true),
            SourceAuth::Bearer { .. } => ("bearer".to_string(), true),
            SourceAuth::ApiKey { .. } => ("api_key".to_string(), true),
        };
        Self {
            id: cfg.id.clone(),
            name: cfg.name.clone(),
            kind: cfg.kind,
            kind_label: cfg.kind.display_label().to_string(),
            base_url: cfg.base_url.clone(),
            enabled: cfg.enabled,
            is_primary: cfg.id == crate::sources::PRIMARY_SOURCE_ID
                || cfg.kind == SourceKind::MangaDex,
            auth_kind,
            has_credentials,
            manifest_json: cfg.manifest_json.clone(),
        }
    }
}

/// Sanitized connection test status displayed per card inside the Sources window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceTestResultDto {
    pub is_testing: bool,
    pub ok: Option<bool>,
    pub message: String,
}

/// Complete state snapshot synchronized from Rust into the WebView2 UI.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcesWindowStateDto {
    pub active_source_id: String,
    pub installed_sources: Vec<InstalledSourceDto>,
    pub catalog: SourceCatalogIndex,
    pub catalog_repo_url: String,
    pub is_syncing_catalog: bool,
    pub sync_status: Option<String>,
    pub sync_error: Option<String>,
    pub test_results: HashMap<String, SourceTestResultDto>,
    pub status_banner: Option<String>,
    pub error_banner: Option<String>,
}

/// Commands sent from the main Iced app to the WebView2 window thread.
#[derive(Debug, Clone)]
pub enum SourcesWindowCommand {
    OpenOrFocus,
    Hide,
    UpdateState(Box<SourcesWindowStateDto>),
    Shutdown,
}

/// Events posted from JavaScript (`window.ipc.postMessage`) into Rust.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SourcesWindowEvent {
    SelectSource {
        source_id: String,
        #[serde(default)]
        close_window: bool,
    },
    InstallCatalogSource {
        entry_id: String,
    },
    ToggleSourceEnabled {
        source_id: String,
        enabled: bool,
    },
    DeleteSource {
        source_id: String,
    },
    TestSource {
        source_id_or_entry_id: String,
        #[serde(default)]
        is_catalog: bool,
    },
    SaveCustomSource {
        #[serde(default)]
        id: Option<String>,
        name: String,
        kind: SourceKind,
        base_url: String,
        #[serde(default)]
        auth: Option<SourceAuth>,
        #[serde(default)]
        manifest_json: Option<String>,
        #[serde(default)]
        activate: bool,
        #[serde(default)]
        close_window: bool,
    },
    SyncCatalogRepo {
        repo_url: String,
    },
    RequestRefresh,
}

/// Parses an incoming IPC JSON message string into a typed `SourcesWindowEvent`.
pub fn parse_ipc_event(raw: &str) -> Result<SourcesWindowEvent> {
    serde_json::from_str::<SourcesWindowEvent>(raw)
        .map_err(|e| anyhow::anyhow!("Invalid Sources window IPC payload: {e}"))
}

/// Serializes `SourcesWindowStateDto` into a safe JS invocation targeting `__SOLSTICE_SET_STATE__`.
pub fn build_push_state_script(state: &SourcesWindowStateDto) -> Result<String> {
    let json = serde_json::to_string(state)?;
    Ok(format!(
        "if (typeof window.__SOLSTICE_SET_STATE__ === 'function') {{ window.__SOLSTICE_SET_STATE__({json}); }}"
    ))
}

pub struct SourcesWindowController {
    webview_data_dir: PathBuf,
    event_tx: UnboundedSender<SourcesWindowEvent>,
    event_rx: Option<UnboundedReceiver<SourcesWindowEvent>>,
    #[cfg(target_os = "windows")]
    command_proxy: Option<tao::event_loop::EventLoopProxy<SourcesWindowCommand>>,
    #[cfg(not(target_os = "windows"))]
    command_proxy: Option<()>,
    thread_handle: Option<std::thread::JoinHandle<()>>,
    latest_state: Option<SourcesWindowStateDto>,
}

impl SourcesWindowController {
    pub fn new(webview_data_dir: PathBuf) -> Self {
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        Self {
            webview_data_dir,
            event_tx,
            event_rx: Some(event_rx),
            command_proxy: None,
            thread_handle: None,
            latest_state: None,
        }
    }

    /// Takes ownership of the event receiver once during app Subscription startup.
    pub fn take_event_receiver(&mut self) -> Option<UnboundedReceiver<SourcesWindowEvent>> {
        self.event_rx.take()
    }

    /// Returns `true` if the background WebView2 window thread has been spawned and appears active.
    pub fn is_spawned(&self) -> bool {
        self.command_proxy.is_some()
    }

    /// Pushes updated state to the WebView2 window if currently alive, storing it for initial sync too.
    pub fn push_state(&mut self, state: SourcesWindowStateDto) {
        self.latest_state = Some(state.clone());
        #[cfg(target_os = "windows")]
        if let Some(ref proxy) = self.command_proxy {
            if proxy
                .send_event(SourcesWindowCommand::UpdateState(Box::new(state)))
                .is_err()
            {
                self.command_proxy = None;
                self.join_worker_if_finished();
            }
        }
    }

    /// Hides the pop-out Sources window without terminating the WebView2 thread.
    pub fn hide(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(ref proxy) = self.command_proxy {
            let _ = proxy.send_event(SourcesWindowCommand::Hide);
        }
    }

    /// Lazily spawns the dedicated WebView2 window thread (if needed) and brings the window to front.
    pub fn open_or_focus(&mut self) -> Result<()> {
        #[cfg(not(target_os = "windows"))]
        {
            anyhow::bail!(
                "Pop-out WebView2 Sources window is currently supported on Windows; opening built-in Sources settings."
            );
        }

        #[cfg(target_os = "windows")]
        {
            if let Some(ref proxy) = self.command_proxy {
                if let Some(ref state) = self.latest_state {
                    let _ = proxy.send_event(SourcesWindowCommand::UpdateState(Box::new(
                        state.clone(),
                    )));
                }
                if proxy.send_event(SourcesWindowCommand::OpenOrFocus).is_ok() {
                    return Ok(());
                }
                self.command_proxy = None;
                self.join_worker_if_finished();
            }

            self.spawn_webview_thread()
        }
    }

    /// Shuts down the dedicated WebView2 window thread cleanly so no background process lingers.
    pub fn shutdown(&mut self) {
        #[cfg(target_os = "windows")]
        if let Some(proxy) = self.command_proxy.take() {
            let _ = proxy.send_event(SourcesWindowCommand::Shutdown);
        }
        if let Some(handle) = self.thread_handle.take() {
            let _ = handle.join();
        }
    }

    #[cfg(target_os = "windows")]
    fn join_worker_if_finished(&mut self) {
        if self
            .thread_handle
            .as_ref()
            .is_some_and(|h| h.is_finished())
        {
            if let Some(handle) = self.thread_handle.take() {
                let _ = handle.join();
            }
        }
    }

    #[cfg(target_os = "windows")]
    fn spawn_webview_thread(&mut self) -> Result<()> {
        let data_dir = self.webview_data_dir.clone();
        let event_tx = self.event_tx.clone();
        let initial_state = self.latest_state.clone();
        let (init_tx, init_rx) =
            std::sync::mpsc::sync_channel::<Result<tao::event_loop::EventLoopProxy<SourcesWindowCommand>, String>>(1);

        let handle = std::thread::Builder::new()
            .name("solstice-sources-webview".to_string())
            .spawn(move || {
                run_windows_webview_loop(data_dir, event_tx, initial_state, init_tx);
            })
            .map_err(|e| anyhow::anyhow!("Failed to spawn WebView2 window thread: {e}"))?;

        match init_rx.recv() {
            Ok(Ok(proxy)) => {
                self.command_proxy = Some(proxy);
                self.thread_handle = Some(handle);
                Ok(())
            }
            Ok(Err(err_msg)) => {
                let _ = handle.join();
                anyhow::bail!("WebView2 initialization failed: {err_msg}");
            }
            Err(_) => {
                let _ = handle.join();
                anyhow::bail!("WebView2 initialization channel closed unexpectedly");
            }
        }
    }
}

impl Drop for SourcesWindowController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(target_os = "windows")]
fn load_window_icon() -> Option<tao::window::Icon> {
    let bytes = include_bytes!("../../assets/icon_256.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    tao::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

#[cfg(target_os = "windows")]
fn run_windows_webview_loop(
    data_dir: PathBuf,
    event_tx: UnboundedSender<SourcesWindowEvent>,
    initial_state: Option<SourcesWindowStateDto>,
    init_tx: std::sync::mpsc::SyncSender<
        Result<tao::event_loop::EventLoopProxy<SourcesWindowCommand>, String>,
    >,
) {
    use tao::dpi::{LogicalSize, PhysicalPosition};
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::platform::run_return::EventLoopExtRunReturn;
    use tao::platform::windows::{EventLoopBuilderExtWindows, WindowBuilderExtWindows};
    use tao::window::{Theme, WindowBuilder};
    use wry::{NewWindowResponse, WebContext, WebViewBuilder};

    let _ = std::fs::create_dir_all(&data_dir);

    let mut event_loop = EventLoopBuilder::<SourcesWindowCommand>::with_user_event()
        .with_any_thread(true)
        .with_dpi_aware(false)
        .with_theme(Some(Theme::Dark))
        .build();
    let proxy = event_loop.create_proxy();

    let mut wb = WindowBuilder::new()
        // Prevent colliding with iced/winit's default "Window Class" on HINSTANCE,
        // which would otherwise route tao's WM_NCCREATE into winit's WndProc.
        .with_window_classname("SolsticeSourcesWebView")
        .with_title("Solstice — Sources")
        .with_inner_size(LogicalSize::new(980.0_f64, 680.0_f64))
        .with_min_inner_size(LogicalSize::new(720.0_f64, 520.0_f64))
        .with_resizable(true)
        .with_theme(Some(Theme::Dark))
        .with_visible(true);
    if let Some(icon) = load_window_icon() {
        wb = wb.with_window_icon(Some(icon));
    }

    let window = match wb.build(&event_loop) {
        Ok(win) => win,
        Err(e) => {
            let _ = init_tx.send(Err(format!("Failed to create window: {e}")));
            return;
        }
    };

    if let Some(monitor) = window.primary_monitor() {
        let mon_pos = monitor.position();
        let mon_size = monitor.size();
        let win_size = window.outer_size();
        let x = mon_pos.x + ((mon_size.width as i32 - win_size.width as i32) / 2).max(0);
        let y = mon_pos.y + ((mon_size.height as i32 - win_size.height as i32) / 2).max(0);
        window.set_outer_position(PhysicalPosition::new(x, y));
    }

    let mut web_context = WebContext::new(Some(data_dir));
    let ipc_sender = event_tx.clone();
    let allow_initial_html = std::sync::atomic::AtomicBool::new(true);
    let webview_res = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_background_color((11, 10, 16, 255))
        .with_devtools(cfg!(debug_assertions))
        .with_html(SOURCES_WINDOW_HTML)
        .with_navigation_handler(move |url| {
            // WebView2 NavigateToString navigates via a data:text/html URI on initial load;
            // allow only that one-shot document load plus in-document about:blank anchors.
            if url == "about:blank" || url.starts_with("about:blank#") {
                return true;
            }
            if url.starts_with("data:text/html") {
                return allow_initial_html.swap(false, std::sync::atomic::Ordering::AcqRel);
            }
            false
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |req| {
            if let Ok(parsed) = parse_ipc_event(req.body()) {
                let _ = ipc_sender.send(parsed);
            }
        })
        .build(&window);

    let webview = match webview_res {
        Ok(wv) => wv,
        Err(e) => {
            let _ = init_tx.send(Err(format!("Failed to initialize WebView2: {e}")));
            return;
        }
    };

    if init_tx.send(Ok(proxy)).is_err() {
        return;
    }

    window.set_focus();
    let _ = webview.focus();

    let mut latest_state = initial_state;
    let target_window_id = window.id();

    let _ = event_loop.run_return(|event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } if window_id == target_window_id => {
                // Hide instead of destroying so reopening stays instantaneous.
                window.set_visible(false);
            }
            Event::UserEvent(cmd) => match cmd {
                SourcesWindowCommand::OpenOrFocus => {
                    if window.is_minimized() {
                        window.set_minimized(false);
                    }
                    window.set_visible(true);
                    window.set_focus();
                    let _ = webview.set_visible(true);
                    let _ = webview.focus();
                    if let Some(ref state) = latest_state {
                        if let Ok(script) = build_push_state_script(state) {
                            let _ = webview.evaluate_script(&script);
                        }
                    }
                }
                SourcesWindowCommand::Hide => {
                    window.set_visible(false);
                }
                SourcesWindowCommand::UpdateState(state) => {
                    if let Ok(script) = build_push_state_script(&state) {
                        let _ = webview.evaluate_script(&script);
                    }
                    latest_state = Some(*state);
                }
                SourcesWindowCommand::Shutdown => {
                    window.set_visible(false);
                    *control_flow = ControlFlow::Exit;
                }
            },
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_state_dto_never_serializes_raw_credentials() {
        let secret_pw = "ultra_secret_password_987";
        let secret_tok = "tok_live_secret_xyz123";
        let secret_key = "api_key_secret_abc456";

        let configs = [
            CustomSourceConfig {
                id: "suw-1".to_string(),
                name: "Private Suwayomi".to_string(),
                kind: SourceKind::Suwayomi,
                base_url: "http://127.0.0.1:4567".to_string(),
                auth: SourceAuth::Basic {
                    username: "admin".to_string(),
                    password: secret_pw.to_string(),
                },
                manifest_json: None,
                enabled: true,
            },
            CustomSourceConfig {
                id: "opds-1".to_string(),
                name: "Private OPDS".to_string(),
                kind: SourceKind::Opds,
                base_url: "https://opds.example.com".to_string(),
                auth: SourceAuth::Bearer {
                    token: secret_tok.to_string(),
                },
                manifest_json: None,
                enabled: true,
            },
            CustomSourceConfig {
                id: "json-1".to_string(),
                name: "Keyed JSON".to_string(),
                kind: SourceKind::JsonManifest,
                base_url: "https://api.example.com".to_string(),
                auth: SourceAuth::ApiKey {
                    header_name: "X-API-Key".to_string(),
                    value: secret_key.to_string(),
                },
                manifest_json: None,
                enabled: true,
            },
        ];

        let state = SourcesWindowStateDto {
            active_source_id: "mangadex".to_string(),
            installed_sources: configs
                .iter()
                .map(InstalledSourceDto::from_config)
                .collect(),
            ..Default::default()
        };

        assert_eq!(state.installed_sources[0].auth_kind, "basic");
        assert!(state.installed_sources[0].has_credentials);
        assert_eq!(state.installed_sources[1].auth_kind, "bearer");
        assert!(state.installed_sources[1].has_credentials);
        assert_eq!(state.installed_sources[2].auth_kind, "api_key");
        assert!(state.installed_sources[2].has_credentials);

        let serialized = serde_json::to_string(&state).expect("serialize state");
        assert!(!serialized.contains(secret_pw));
        assert!(!serialized.contains(secret_tok));
        assert!(!serialized.contains(secret_key));
        assert!(!serialized.contains("\"admin\""));

        let js = build_push_state_script(&state).expect("js script");
        assert!(!js.contains(secret_pw));
        assert!(!js.contains(secret_tok));
        assert!(!js.contains(secret_key));
    }

    #[test]
    fn test_ipc_event_json_roundtrip_all_variants() {
        let samples = [
            r#"{"type":"select_source","source_id":"mangadex","close_window":true}"#,
            r#"{"type":"install_catalog_source","entry_id":"komga-opds"}"#,
            r#"{"type":"toggle_source_enabled","source_id":"komga-opds","enabled":false}"#,
            r#"{"type":"delete_source","source_id":"komga-opds"}"#,
            r#"{"type":"test_source","source_id_or_entry_id":"madara-starter","is_catalog":true}"#,
            r#"{"type":"sync_catalog_repo","repo_url":"https://example.org/catalog.json"}"#,
            r#"{"type":"request_refresh"}"#,
            r#"{"type":"save_custom_source","id":null,"name":"Madara Site","kind":"HtmlTemplate","base_url":"https://site.example.org","auth":{"Bearer":{"token":"t1"}},"manifest_json":"{\"preset\":\"WordPressMadara\"}","activate":true,"close_window":false}"#,
            r#"{"type":"save_custom_source","id":"existing-1","name":"Updated Site","kind":"html_template","base_url":"https://site.example.org","auth":null,"manifest_json":null}"#,
        ];

        for raw in samples {
            let parsed = parse_ipc_event(raw).unwrap_or_else(|e| {
                panic!("Failed to parse IPC payload `{raw}`: {e}");
            });
            let round = serde_json::to_string(&parsed).expect("reserialize");
            assert!(parse_ipc_event(&round).is_ok());
        }
    }
}
