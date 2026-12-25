//! The multi-webview host.
//!
//! # Window composition
//!
//! One OS window (`shell`) contains:
//!
//! ```text
//! ┌──────────────────────────────────────────────┐
//! │ chrome  (local React UI, full window, z=0)   │
//! │ ┌────┬───────────────────────────────────┐   │
//! │ │rail│ content-<tab-id>  (remote, z=1)   │   │
//! │ │    │ content-<tab-id>  (hidden)        │   │
//! │ └────┴───────────────────────────────────┘   │
//! └──────────────────────────────────────────────┘
//! ```
//!
//! Content webviews are **native sibling views**, not iframes, which is what
//! makes real profile isolation possible — each one can be built against its
//! own data store. It also means two things the UI has to respect:
//!
//! 1. They paint *above* the chrome webview, so anything modal in the React UI
//!    requires [`WebviewHost::set_content_visible`] to hide them first.
//! 2. They are positioned by the backend in logical pixels, not by CSS, so the
//!    chrome reports its own insets via `webview_set_layout`. Placement itself
//!    is not portable — see [`place`] and [`gtk_layout`].
//!
//! One tab is one webview. Inactive tabs are hidden rather than destroyed, so
//! switching tabs is instant and does not lose page state.

mod bridge;
pub mod error_page;
#[cfg(target_os = "linux")]
mod gtk_layout;
mod history;
mod layout;
mod platform;

pub use bridge::{is_known_shortcut, script_for, KNOWN_SHORTCUTS};
pub use history::{Availability, NavHistory};
pub use layout::{ChromeInsets, ContentRect};
pub use platform::{supported as native_support, NativeSupport};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use tauri::webview::{PageLoadEvent, WebviewBuilder};
use tauri::{
    AppHandle, Emitter, EventTarget, LogicalPosition, LogicalSize, Manager, Runtime, Window,
    WindowBuilder, WebviewUrl,
};

use crate::error::{Error, Result};
use crate::profiles::ProfileHandle;
use crate::workspace::model::WorkspaceSettings;

/// Label of the single application window.
pub const SHELL_WINDOW: &str = "shell";
/// Label of the trusted local webview rendering the UI.
pub const CHROME_WEBVIEW: &str = "chrome";
/// Prefix for content webviews. Must stay in sync with the `content-*` glob in
/// `capabilities/content.json`.
const CONTENT_PREFIX: &str = "content-";

/// Events pushed to the chrome webview.
pub mod events {
    /// A [`crate::tabs::TabsSnapshot`] after any tab mutation.
    pub const TABS: &str = "wb://tabs";
    /// A shortcut id forwarded from a focused content webview.
    pub const SHORTCUT: &str = "wb://shortcut";
    /// Navigation availability changed for a tab.
    pub const NAV_STATE: &str = "wb://nav-state";
    /// A resource sample from the metrics module.
    pub const METRICS: &str = "wb://metrics";
    /// The active workspace changed.
    pub const WORKSPACE: &str = "wb://workspace";
    /// A non-fatal problem worth surfacing in the status bar.
    pub const NOTICE: &str = "wb://notice";
    /// Find-in-page match count for the active search.
    pub const FIND: &str = "wb://find";

    /// A file download finished (or failed).
    pub const DOWNLOAD: &str = "wb://download";
}

/// Content webview label for a tab.
pub fn content_label(tab_id: &str) -> String {
    format!("{CONTENT_PREFIX}{tab_id}")
}

/// Everything needed to build one tab's webview.
pub struct ContentSpec<'a> {
    pub tab_id: &'a str,
    pub url: &'a str,
    pub profile: &'a ProfileHandle,
    pub settings: &'a WorkspaceSettings,
    /// Scroll offset to restore once the page loads (session restore).
    pub restore_scroll: Option<f64>,
    /// Whether this webview should be visible immediately.
    pub visible: bool,
}

/// Owns webview placement and lifetime.
#[derive(Debug)]
pub struct WebviewHost {
    /// Shared rather than owned because the GTK layout pass reads it directly.
    insets: Arc<RwLock<ChromeInsets>>,
    /// False while a modal, palette or settings pane is covering the content
    /// area. Native content webviews would otherwise paint over the dialog.
    content_visible: AtomicBool,
    history: NavHistory,
}

impl Default for WebviewHost {
    fn default() -> Self {
        Self::new()
    }
}

impl WebviewHost {
    pub fn new() -> Self {
        Self {
            insets: Arc::new(RwLock::new(ChromeInsets::default())),
            content_visible: AtomicBool::new(true),
            history: NavHistory::new(),
        }
    }

    /// Per-tab navigation history (back/forward availability).
    pub fn history(&self) -> &NavHistory {
        &self.history
    }

    /// Builds the shell window and its chrome webview.
    ///
    /// The window is created hidden and revealed by the frontend once it has
    /// painted, which is what keeps startup from flashing a white rectangle.
    pub fn create_shell<R: Runtime>(&self, app: &AppHandle<R>, title: &str) -> Result<Window<R>> {
        let window = WindowBuilder::new(app, SHELL_WINDOW)
            .title(title)
            .inner_size(1280.0, 820.0)
            .min_inner_size(760.0, 480.0)
            .visible(false)
            .build()?;

        let (width, height) = Self::logical_size(&window)?;
        let chrome = window.add_child(
            WebviewBuilder::new(CHROME_WEBVIEW, WebviewUrl::App("index.html".into()))
                .auto_resize()
                .zoom_hotkeys_enabled(false),
            LogicalPosition::new(0.0, 0.0),
            LogicalSize::new(width, height),
        )?;

        // Elsewhere `auto_resize` keeps the chrome matched to the window. Under
        // GTK it does nothing, and the chrome has to be moved onto the canvas
        // before a page can be drawn over it at all — see `gtk_layout`.
        #[cfg(target_os = "linux")]
        gtk_layout::attach(&chrome, gtk_layout::Role::Chrome, self.insets.clone())?;
        #[cfg(not(target_os = "linux"))]
        let _ = chrome;

        Ok(window)
    }

    fn window<R: Runtime>(app: &AppHandle<R>) -> Result<Window<R>> {
        app.get_window(SHELL_WINDOW)
            .ok_or_else(|| Error::not_found("window", SHELL_WINDOW))
    }

    /// Current window size in logical pixels.
    fn logical_size<R: Runtime>(window: &Window<R>) -> Result<(f64, f64)> {
        let physical = window.inner_size()?;
        let scale = window.scale_factor()?;
        Ok((
            physical.width as f64 / scale,
            physical.height as f64 / scale,
        ))
    }

    fn rect<R: Runtime>(&self, window: &Window<R>) -> Result<ContentRect> {
        let (width, height) = Self::logical_size(window)?;
        let insets = *self.insets.read()?;
        Ok(insets.content_rect(width, height))
    }

    /// Records the chrome's measured insets and re-lays-out every content
    /// webview.
    pub fn set_insets<R: Runtime>(&self, app: &AppHandle<R>, insets: ChromeInsets) -> Result<()> {
        {
            let mut guard = self.insets.write()?;
            let sanitized = insets.sanitized();
            if *guard == sanitized {
                return Ok(()); // no-op; avoids pointless native calls on every render
            }
            *guard = sanitized;
        }
        self.relayout(app)
    }

    /// Repositions every content webview into the current content rectangle.
    ///
    /// Called on window resize and whenever the chrome reports new insets.
    pub fn relayout<R: Runtime>(&self, app: &AppHandle<R>) -> Result<()> {
        // GTK runs its own layout pass off the canvas allocation, so all this
        // has to do there is prompt one; the rectangle it would compute from
        // the window size would be wrong anyway, being a title bar too tall.
        #[cfg(target_os = "linux")]
        if let Some(chrome) = app.get_webview(CHROME_WEBVIEW) {
            gtk_layout::relayout(&chrome, self.insets.clone())?;
        }

        #[cfg(not(target_os = "linux"))]
        {
            let window = Self::window(app)?;
            let rect = self.rect(&window)?;
            tracing::debug!(?rect, "relayout");

            for (label, webview) in app.webviews() {
                if !label.starts_with(CONTENT_PREFIX) {
                    continue;
                }
                // A webview can be torn down concurrently with a resize; a
                // failure to move one that no longer exists is not an error.
                let _ = webview.set_position(LogicalPosition::new(rect.x, rect.y));
                let _ = webview.set_size(LogicalSize::new(rect.width, rect.height));
            }
        }

        Ok(())
    }

    /// Shows or hides the whole content layer.
    ///
    /// Required before rendering anything modal in the chrome webview, because
    /// native content views always paint above it.
    pub fn set_content_visible<R: Runtime>(&self, app: &AppHandle<R>, visible: bool) -> Result<()> {
        if self.content_visible.swap(visible, Ordering::SeqCst) == visible {
            return Ok(());
        }
        for (label, webview) in app.webviews() {
            if !label.starts_with(CONTENT_PREFIX) {
                continue;
            }
            let _ = if visible { webview.show() } else { webview.hide() };
        }
        Ok(())
    }

    /// Whether the content layer is currently shown.
    pub fn is_content_visible(&self) -> bool {
        self.content_visible.load(Ordering::SeqCst)
    }

    /// Creates the webview for a tab.
    ///
    /// The profile is bound here and cannot be changed afterwards, which is why
    /// switching a workspace's profile requires recreating its webviews.
    ///
    /// A tab at [`crate::tabs::BLANK_URL`] is deliberately left without a
    /// webview: the start page is rendered by the chrome, and a native view
    /// would only paint a white rectangle over it. Every caller — activation,
    /// session restore, duplicate — goes through here, so this one guard is
    /// the whole policy.
    pub fn attach<R: Runtime>(&self, app: &AppHandle<R>, spec: ContentSpec<'_>) -> Result<()> {
        if spec.url == crate::tabs::BLANK_URL {
            return Ok(());
        }
        let window = Self::window(app)?;
        let rect = self.rect(&window)?;
        let label = content_label(spec.tab_id);

        if app.get_webview(&label).is_some() {
            return Err(Error::Conflict(format!(
                "a webview for tab `{}` already exists",
                spec.tab_id
            )));
        }

        let url: url::Url = spec.url.parse()?;
        let tab_id = spec.tab_id.to_string();

        let mut builder = WebviewBuilder::new(&label, WebviewUrl::External(url))
            .initialization_script(script_for(spec.tab_id, spec.restore_scroll, spec.settings.vim_keys))
            .devtools(spec.settings.devtools)
            .zoom_hotkeys_enabled(true)
            .incognito(spec.settings.is_ephemeral())
            .on_navigation({
                let app = app.clone();
                let tab_id = tab_id.clone();
                move |url| {
                    on_navigation(&app, &tab_id, url.as_str());
                    true
                }
            })
            .on_page_load({
                let app = app.clone();
                let tab_id = tab_id.clone();
                move |_webview, payload| {
                    on_page_load(&app, &tab_id, payload.url().as_str(), payload.event());
                }
            })
            .on_document_title_changed({
                let app = app.clone();
                let tab_id = tab_id.clone();
                move |_webview, title| {
                    on_title_changed(&app, &tab_id, title);
                }
            })
            .on_download({
                let app = app.clone();
                let tab_id = tab_id.clone();
                move |_webview, event| {
                    match event {
                        tauri::webview::DownloadEvent::Requested { url, destination } => {
                            // wry proposes `~/Downloads/<suggested name>` and
                            // already dedupes with " (n)" suffixes; accepting
                            // it is the conventional browser behaviour.
                            tracing::info!(
                                %url,
                                destination = %destination.display(),
                                "download requested"
                            );
                        }
                        tauri::webview::DownloadEvent::Finished { url, path, success } => {
                            on_download_finished(&app, &tab_id, url.as_str(), path, success);
                        }
                        _ => {}
                    }
                    true
                }
            });

        // Profile binding — see `crate::profiles` for the platform matrix.
        //
        // Ephemeral tabs (the default: `TabMode::Isolated`) get no directory at
        // all. `incognito` above makes the engine build a private in-memory
        // context *per webview*, which is what turns every tab into its own
        // incognito window — two tabs on `localhost:9019` and `localhost:9017`
        // cannot see each other's `session_id`.
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            if spec.profile.persistence.is_persistent() && !spec.settings.is_ephemeral() {
                builder = builder.data_directory(spec.profile.dir.clone());
            }
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            if spec.profile.persistence.is_persistent() && !spec.settings.is_ephemeral() {
                builder = builder.data_store_identifier(spec.profile.data_store_identifier());
            }
        }

        if let Some(ua) = &spec.settings.user_agent {
            builder = builder.user_agent(ua);
        }

        // WebView2 is the only backend with a notion of browser arguments.
        #[cfg(target_os = "windows")]
        if !spec.settings.launch_args.is_empty() {
            builder = builder.additional_browser_args(&spec.settings.launch_args.join(" "));
        }

        let webview = window.add_child(
            builder,
            LogicalPosition::new(rect.x, rect.y),
            LogicalSize::new(rect.width, rect.height),
        )?;

        // `add_child`'s geometry is honoured everywhere except GTK, where the
        // page has to be moved onto the canvas to overlap the chrome at all.
        #[cfg(target_os = "linux")]
        gtk_layout::attach(&webview, gtk_layout::Role::Content, self.insets.clone())?;

        platform::apply(&webview, spec.settings)?;
        platform::wire_find(&webview, spec.tab_id)?;
        platform::wire_keys(&webview, spec.tab_id)?;
        platform::wire_error_page(&webview)?;

        if (spec.settings.zoom - 1.0).abs() > f64::EPSILON {
            let _ = webview.set_zoom(spec.settings.zoom);
        }

        if !spec.visible || !self.is_content_visible() {
            let _ = webview.hide();
        }

        self.history.reset(spec.tab_id, spec.url);
        Ok(())
    }

    /// Destroys a tab's webview and forgets its history.
    pub fn detach<R: Runtime>(&self, app: &AppHandle<R>, tab_id: &str) -> Result<()> {
        if let Some(webview) = app.get_webview(&content_label(tab_id)) {
            webview.close()?;
        }
        self.history.forget(tab_id);
        Ok(())
    }

    /// Shows `active` and hides every other tab in `siblings`.
    pub fn focus<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        siblings: &[String],
        active: Option<&str>,
    ) -> Result<()> {
        let content_visible = self.is_content_visible();

        for tab_id in siblings {
            let Some(webview) = app.get_webview(&content_label(tab_id)) else {
                continue;
            };
            let should_show = content_visible && Some(tab_id.as_str()) == active;
            let _ = if should_show {
                webview.show()
            } else {
                webview.hide()
            };
        }

        if content_visible {
            match active.and_then(|id| app.get_webview(&content_label(id))) {
                Some(webview) => {
                    let _ = webview.set_focus();
                }
                // Nothing native to focus: a start-page tab owns no webview,
                // and a workspace may have no tabs at all. Focus has to be
                // handed back to the chrome explicitly, because otherwise the
                // *previous* workspace's content view — now hidden — keeps
                // keyboard focus, and every shell shortcut silently stops
                // working. Switching to a fresh workspace and pressing Ctrl+L
                // did nothing at all until this branch existed.
                None => {
                    if let Some(chrome) = app.get_webview(CHROME_WEBVIEW) {
                        let _ = chrome.set_focus();
                    }
                }
            }
        }
        Ok(())
    }

    /// Hides every content webview belonging to `tab_ids`.
    ///
    /// Used when switching workspaces: the outgoing workspace's pages keep
    /// running (so returning to it is instant) but stop painting.
    pub fn hide_all<R: Runtime>(&self, app: &AppHandle<R>, tab_ids: &[String]) -> Result<()> {
        for tab_id in tab_ids {
            if let Some(webview) = app.get_webview(&content_label(tab_id)) {
                let _ = webview.hide();
            }
        }
        Ok(())
    }

    fn require<R: Runtime>(app: &AppHandle<R>, tab_id: &str) -> Result<tauri::webview::Webview<R>> {
        app.get_webview(&content_label(tab_id))
            .ok_or_else(|| Error::not_found("webview for tab", tab_id))
    }

    /// Navigates a tab to a new URL.
    pub fn navigate<R: Runtime>(&self, app: &AppHandle<R>, tab_id: &str, url: &str) -> Result<()> {
        let webview = Self::require(app, tab_id)?;
        webview.navigate(url.parse()?)?;
        Ok(())
    }

    /// Soft reload — reuses cache, keeps history.
    pub fn reload<R: Runtime>(&self, app: &AppHandle<R>, tab_id: &str) -> Result<()> {
        let webview = Self::require(app, tab_id)?;
        // `location.reload()` rather than re-navigating: it preserves the
        // page's own history entry instead of pushing a duplicate.
        webview.eval("location.reload()")?;
        Ok(())
    }

    /// Hard reload — discards the in-memory cache and the back/forward stack.
    ///
    /// Neither WebKitGTK nor WebView2 exposes a "reload ignoring cache" call
    /// through wry, and `location.reload(true)` has been a no-op in every
    /// engine for years. Destroying and rebuilding the webview is the only
    /// approach that genuinely guarantees a fresh document, an empty memory
    /// cache and no bfcache — which is what a developer pressing
    /// `Ctrl+Shift+R` actually wants.
    ///
    /// The profile (and therefore cookies and logins) is preserved.
    pub fn hard_reload<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        spec: ContentSpec<'_>,
    ) -> Result<()> {
        self.detach(app, spec.tab_id)?;
        self.attach(app, spec)
    }

    /// Steps backwards or forwards in a tab's history.
    ///
    /// Returns the resulting availability, or `None` when the move was not
    /// possible (in which case no navigation is attempted).
    pub fn traverse<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        tab_id: &str,
        delta: i64,
    ) -> Result<Option<Availability>> {
        let Some(availability) = self.history.expect_traversal(tab_id, delta) else {
            return Ok(None);
        };
        let webview = Self::require(app, tab_id)?;
        webview.eval(format!("history.go({delta})"))?;
        Ok(Some(availability))
    }

    /// Opens or closes devtools for a tab. Returns the new state.
    pub fn toggle_devtools<R: Runtime>(&self, app: &AppHandle<R>, tab_id: &str) -> Result<bool> {
        let webview = Self::require(app, tab_id)?;
        if webview.is_devtools_open() {
            webview.close_devtools();
            Ok(false)
        } else {
            webview.open_devtools();
            Ok(true)
        }
    }

    /// Sets the zoom factor for a tab.
    pub fn set_zoom<R: Runtime>(&self, app: &AppHandle<R>, tab_id: &str, zoom: f64) -> Result<()> {
        let webview = Self::require(app, tab_id)?;
        webview.set_zoom(zoom.clamp(0.25, 5.0))?;
        Ok(())
    }

    /// Starts find-in-page on a tab. Match counts arrive as [`events::FIND`].
    pub fn find_start<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        tab_id: &str,
        query: &str,
    ) -> Result<()> {
        platform::find_start(&Self::require(app, tab_id)?, query)
    }

    /// Steps the find selection forwards or backwards.
    pub fn find_step<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        tab_id: &str,
        forward: bool,
    ) -> Result<()> {
        platform::find_step(&Self::require(app, tab_id)?, forward)
    }

    /// Ends find-in-page and clears the highlights.
    pub fn find_stop<R: Runtime>(&self, app: &AppHandle<R>, tab_id: &str) -> Result<()> {
        platform::find_stop(&Self::require(app, tab_id)?)
    }

    /// Asks the platform to drop everything the tab's profile has stored.
    ///
    /// This is the in-process complement to deleting the profile directory: it
    /// makes the running webview forget cookies and storage immediately instead
    /// of at next launch.
    pub fn clear_browsing_data<R: Runtime>(&self, app: &AppHandle<R>, tab_id: &str) -> Result<()> {
        let webview = Self::require(app, tab_id)?;
        webview.clear_all_browsing_data()?;
        Ok(())
    }

    /// Reads the tab ids of every live content webview.
    pub fn live_tab_ids<R: Runtime>(app: &AppHandle<R>) -> Vec<String> {
        app.webviews()
            .keys()
            .filter_map(|label| label.strip_prefix(CONTENT_PREFIX).map(str::to_string))
            .collect()
    }
}

/* ------------------------------------------------------------- callbacks -- */

fn emit<R: Runtime, T: serde::Serialize + Clone>(app: &AppHandle<R>, event: &str, payload: T) {
    // Emitting is best-effort: during shutdown the chrome webview may already
    // be gone, and a failed UI notification must never abort a navigation.
    if let Err(err) = app.emit_to(EventTarget::webview(CHROME_WEBVIEW), event, payload) {
        tracing::debug!(%err, event, "could not emit to chrome");
    }
}

fn on_navigation<R: Runtime>(app: &AppHandle<R>, tab_id: &str, url: &str) {
    let state = app.state::<crate::state::AppState>();
    let availability = state.webviews.history().record(tab_id, url);

    if let Ok(snapshot) = state.tabs.apply_page_state(
        tab_id,
        crate::tabs::PageState {
            url: Some(url.to_string()),
            loading: Some(true),
            can_go_back: Some(availability.can_go_back),
            can_go_forward: Some(availability.can_go_forward),
            ..Default::default()
        },
    ) {
        emit(app, events::TABS, snapshot);
    }
}

fn on_page_load<R: Runtime>(app: &AppHandle<R>, tab_id: &str, url: &str, event: PageLoadEvent) {
    let state = app.state::<crate::state::AppState>();
    let loading = matches!(event, PageLoadEvent::Started);
    let availability = state.webviews.history().availability(tab_id);

    if let Ok(snapshot) = state.tabs.apply_page_state(
        tab_id,
        crate::tabs::PageState {
            url: Some(url.to_string()),
            loading: Some(loading),
            can_go_back: Some(availability.can_go_back),
            can_go_forward: Some(availability.can_go_forward),
            ..Default::default()
        },
    ) {
        emit(app, events::TABS, snapshot);
    }
}

fn on_title_changed<R: Runtime>(app: &AppHandle<R>, tab_id: &str, title: String) {
    let state = app.state::<crate::state::AppState>();
    if let Ok(snapshot) = state.tabs.apply_page_state(
        tab_id,
        crate::tabs::PageState {
            title: Some(title),
            ..Default::default()
        },
    ) {
        emit(app, events::TABS, snapshot);
    }
}

/// Emits an event to the chrome webview. Public so command handlers can push
/// state without reaching for `Emitter` themselves.
pub fn emit_to_chrome<R: Runtime, T: serde::Serialize + Clone>(
    app: &AppHandle<R>,
    event: &str,
    payload: T,
) {
    emit(app, event, payload);
}

/// Outcome of a finished download, pushed to the chrome for a notice.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStatus {
    pub url: String,
    pub path: Option<String>,
    pub success: bool,
    pub opened_in_tab: bool,
}

/// Reports a finished download. PDFs open in a new tab of the originating
/// workspace — WebKitGTK ships a PDF.js viewer, and "generate an invoice PDF
/// and look at it" is the whole reason downloads exist here. Everything else
/// just lands in the download folder: handing files to the OS opener meant
/// whatever browser owns the mime type popped up over this one.
fn on_download_finished<R: Runtime>(
    app: &AppHandle<R>,
    tab_id: &str,
    url: &str,
    path: Option<std::path::PathBuf>,
    success: bool,
) {
    let mut opened_in_tab = false;
    if success {
        if let Some(path) = &path {
            let is_pdf = path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
            if is_pdf {
                opened_in_tab = open_pdf_in_tab(app, tab_id, path);
            }
        }
    } else {
        tracing::warn!(%url, "download failed");
    }

    emit_to_chrome(
        app,
        events::DOWNLOAD,
        DownloadStatus {
            url: url.to_string(),
            path: path.map(|p| p.display().to_string()),
            success,
            opened_in_tab,
        },
    );
}

/// Opens a downloaded PDF in a new tab of the workspace it came from.
fn open_pdf_in_tab<R: Runtime>(app: &AppHandle<R>, tab_id: &str, path: &std::path::Path) -> bool {
    let Ok(file_url) = url::Url::from_file_path(path) else {
        tracing::warn!(path = %path.display(), "downloaded pdf path is not absolute");
        return false;
    };
    let state = app.state::<crate::state::AppState>();
    let Ok(tab) = state.tabs.get(tab_id) else {
        tracing::warn!(tab_id, "download finished for a tab that no longer exists");
        return false;
    };
    match crate::commands::browsing::open_tab(
        app,
        &state,
        &tab.workspace_id,
        Some(file_url.to_string()),
    ) {
        Ok(_) => true,
        Err(err) => {
            tracing::warn!(%err, path = %path.display(), "could not open pdf in a tab");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_labels_match_the_capability_glob() {
        let label = content_label("2f1c-aaaa");
        assert!(label.starts_with(CONTENT_PREFIX));
        assert_eq!(label.strip_prefix(CONTENT_PREFIX).unwrap(), "2f1c-aaaa");
    }

    #[test]
    fn chrome_label_is_not_matched_by_the_content_glob() {
        assert!(!CHROME_WEBVIEW.starts_with(CONTENT_PREFIX));
    }

    #[test]
    fn host_starts_with_content_visible() {
        let host = WebviewHost::new();
        assert!(host.is_content_visible());
    }

    #[test]
    fn insets_default_to_the_design_system_chrome() {
        let host = WebviewHost::new();
        let insets = *host.insets.read().unwrap();
        assert_eq!(insets, ChromeInsets::default());
    }
}
