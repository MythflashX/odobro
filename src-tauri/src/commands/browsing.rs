//! Tabs, navigation, and the content-webview bridge.

use tauri::{AppHandle, Manager, State};

use crate::error::{Error, Result};
use crate::state::AppState;
use crate::storage::now_ms;
use crate::tabs::{PageState, TabsSnapshot};
use crate::webview::{events, ContentSpec};
use crate::workspace::repo;

use super::workspaces::{push_tabs, workspace_for_tab};

/* ------------------------------------------------------------------ tabs -- */

#[tauri::command]
pub fn tab_list(state: State<'_, AppState>, workspace_id: String) -> Result<TabsSnapshot> {
    state.tabs.snapshot(&workspace_id)
}

#[tauri::command]
pub fn tab_open(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
    url: Option<String>,
) -> Result<TabsSnapshot> {
    open_tab(&app, &state, &workspace_id, url)
}

/// Body of [`tab_open`], generic over the runtime so backend paths that only
/// hold an `AppHandle<R>` (the download handler opening a PDF) can use it too.
pub(crate) fn open_tab<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    workspace_id: &str,
    url: Option<String>,
) -> Result<TabsSnapshot> {
    let workspace = repo::get(&state.db, workspace_id)?;
    let target = match url {
        Some(raw) => repo::pin_database(&repo::normalize_url(&raw)?, &workspace),
        None => {
            let prefs = crate::settings::get(&state.db)?;
            // A new tab is a blank start page unless an explicit global
            // homepage is configured — never the workspace home. Incognito
            // means nothing loads until the user asks.
            if prefs.default_homepage == crate::tabs::BLANK_URL {
                crate::tabs::BLANK_URL.to_string()
            } else {
                prefs.default_homepage
            }
        }
    };

    let (tab, snapshot) = state.tabs.open(workspace_id, target.clone())?;
    let profile = state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    state.webviews.attach(
        app,
        ContentSpec {
            tab_id: &tab.id,
            url: &target,
            profile: &profile,
            settings: &workspace.settings,
            restore_scroll: None,
            visible: true,
        },
    )?;

    let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
    state.webviews.focus(app, &ids, Some(&tab.id))?;

    push_tabs(app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub fn tab_close(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
) -> Result<TabsSnapshot> {
    let (snapshot, next_active) = state.tabs.close(&tab_id, now_ms())?;
    state.webviews.detach(&app, &tab_id)?;

    let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
    state
        .webviews
        .focus(&app, &ids, next_active.as_deref())?;

    push_tabs(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub fn tab_restore_closed(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<Option<TabsSnapshot>> {
    let Some((tab, snapshot)) = state.tabs.restore_closed(&workspace_id)? else {
        return Ok(None);
    };

    let workspace = repo::get(&state.db, &workspace_id)?;
    let profile = state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    state.webviews.attach(
        &app,
        ContentSpec {
            tab_id: &tab.id,
            url: &tab.url,
            profile: &profile,
            settings: &workspace.settings,
            restore_scroll: None,
            visible: true,
        },
    )?;

    let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
    state.webviews.focus(&app, &ids, Some(&tab.id))?;

    push_tabs(&app, &snapshot);
    Ok(Some(snapshot))
}

#[tauri::command]
pub fn tab_activate(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
) -> Result<TabsSnapshot> {
    let snapshot = state.tabs.activate(&tab_id)?;
    let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
    state.webviews.focus(&app, &ids, Some(&tab_id))?;
    push_tabs(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub fn tab_set_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
    pinned: bool,
) -> Result<TabsSnapshot> {
    let snapshot = state.tabs.set_pinned(&tab_id, pinned)?;
    push_tabs(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub fn tab_duplicate(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
) -> Result<TabsSnapshot> {
    let workspace = workspace_for_tab(&state, &tab_id)?;
    let (copy, snapshot) = state.tabs.duplicate(&tab_id)?;

    let profile = state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    state.webviews.attach(
        &app,
        ContentSpec {
            tab_id: &copy.id,
            url: &copy.url,
            profile: &profile,
            settings: &workspace.settings,
            restore_scroll: None,
            visible: true,
        },
    )?;

    let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
    state.webviews.focus(&app, &ids, Some(&copy.id))?;

    push_tabs(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub fn tab_reorder(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
    ids: Vec<String>,
) -> Result<TabsSnapshot> {
    let snapshot = state.tabs.reorder(&workspace_id, &ids)?;
    push_tabs(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub fn tab_navigate(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
    url: String,
) -> Result<TabsSnapshot> {
    let tab = state.tabs.get(&tab_id)?;
    let workspace = repo::get(&state.db, &tab.workspace_id)?;
    let target = repo::pin_database(&repo::normalize_url(&url)?, &workspace);
    navigate_tab(&app, &state, &tab_id, target)
}

/// Points a tab at `target`, managing the webview's existence along the way.
///
/// Three cases, because a start-page tab has no webview:
/// - to the start page → the tab gives its webview up;
/// - from the start page → the tab gets its first webview, built here;
/// - between real pages → an ordinary navigation.
fn navigate_tab(
    app: &AppHandle,
    state: &AppState,
    tab_id: &str,
    target: String,
) -> Result<TabsSnapshot> {
    let snapshot = state.tabs.set_url(tab_id, target.clone())?;

    if target == crate::tabs::BLANK_URL {
        state.webviews.detach(app, tab_id)?;
    } else if app
        .get_webview(&crate::webview::content_label(tab_id))
        .is_some()
    {
        state.webviews.navigate(app, tab_id, &target)?;
    } else {
        let workspace = workspace_for_tab(state, tab_id)?;
        let profile = state
            .profiles
            .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;
        let active = snapshot.active_tab_id.as_deref() == Some(tab_id);

        state.webviews.attach(
            app,
            ContentSpec {
                tab_id,
                url: &target,
                profile: &profile,
                settings: &workspace.settings,
                restore_scroll: None,
                visible: active,
            },
        )?;

        if active {
            let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
            state.webviews.focus(app, &ids, Some(tab_id))?;
        }
    }

    push_tabs(app, &snapshot);
    Ok(snapshot)
}

/* ------------------------------------------------------------ navigation -- */

#[tauri::command]
pub fn nav_back(app: AppHandle, state: State<'_, AppState>, tab_id: String) -> Result<bool> {
    Ok(state.webviews.traverse(&app, &tab_id, -1)?.is_some())
}

#[tauri::command]
pub fn nav_forward(app: AppHandle, state: State<'_, AppState>, tab_id: String) -> Result<bool> {
    Ok(state.webviews.traverse(&app, &tab_id, 1)?.is_some())
}

#[tauri::command]
pub fn nav_reload(app: AppHandle, state: State<'_, AppState>, tab_id: String) -> Result<()> {
    state.webviews.reload(&app, &tab_id)
}

/// Rebuilds the webview from scratch — see [`crate::webview::WebviewHost::hard_reload`]
/// for why nothing softer actually bypasses the cache.
#[tauri::command]
pub fn nav_hard_reload(app: AppHandle, state: State<'_, AppState>, tab_id: String) -> Result<()> {
    let workspace = workspace_for_tab(&state, &tab_id)?;
    let tab = state.tabs.get(&tab_id)?;
    let profile = state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    state.webviews.hard_reload(
        &app,
        ContentSpec {
            tab_id: &tab.id,
            url: &tab.url,
            profile: &profile,
            settings: &workspace.settings,
            // Deliberately not restoring scroll: a hard reload is a request for
            // a clean slate.
            restore_scroll: None,
            visible: true,
        },
    )
}

/// The home button opens the chrome-rendered start page, not the workspace
/// URL — the workspace home is one click away on that page. "Home" in a
/// browser pointed at dev servers means "neutral ground", not "reload the
/// thing I was escaping".
#[tauri::command]
pub fn nav_home(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
) -> Result<TabsSnapshot> {
    navigate_tab(&app, &state, &tab_id, crate::tabs::BLANK_URL.to_string())
}

/* ---------------------------------------------------------- find in page -- */

/// Starts a search. Results are pushed as [`events::FIND`] — counting is
/// asynchronous in the engine, so there is nothing useful to return here.
#[tauri::command]
pub fn find_start(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
    query: String,
) -> Result<()> {
    state.webviews.find_start(&app, &tab_id, &query)
}

#[tauri::command]
pub fn find_next(app: AppHandle, state: State<'_, AppState>, tab_id: String) -> Result<()> {
    state.webviews.find_step(&app, &tab_id, true)
}

#[tauri::command]
pub fn find_prev(app: AppHandle, state: State<'_, AppState>, tab_id: String) -> Result<()> {
    state.webviews.find_step(&app, &tab_id, false)
}

#[tauri::command]
pub fn find_stop(app: AppHandle, state: State<'_, AppState>, tab_id: String) -> Result<()> {
    state.webviews.find_stop(&app, &tab_id)
}

/* --------------------------------------------------------- webview host -- */

#[tauri::command]
pub fn webview_set_layout(
    app: AppHandle,
    state: State<'_, AppState>,
    insets: crate::webview::ChromeInsets,
) -> Result<()> {
    crate::window::apply_insets(&app, &state.webviews, insets)
}

/// Hides or shows the whole content layer.
///
/// The frontend calls this before opening anything modal, because native
/// content webviews always paint above the chrome webview.
#[tauri::command]
pub fn webview_set_content_visible(
    app: AppHandle,
    state: State<'_, AppState>,
    visible: bool,
) -> Result<()> {
    state.webviews.set_content_visible(&app, visible)?;

    if visible {
        // Restoring visibility must re-assert which single tab is on top.
        if let Some(workspace_id) = state.active_workspace() {
            let snapshot = state.tabs.snapshot(&workspace_id)?;
            let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
            state
                .webviews
                .focus(&app, &ids, snapshot.active_tab_id.as_deref())?;
        }
    }
    Ok(())
}

#[tauri::command]
pub fn webview_toggle_devtools(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
) -> Result<bool> {
    let workspace = workspace_for_tab(&state, &tab_id)?;
    if !workspace.settings.devtools {
        return Err(Error::invalid(
            "devtools are disabled for this workspace — enable them in workspace settings",
        ));
    }
    state.webviews.toggle_devtools(&app, &tab_id)
}

#[tauri::command]
pub fn webview_set_zoom(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
    zoom: f64,
) -> Result<()> {
    state.webviews.set_zoom(&app, &tab_id, zoom)
}

/// Gives the chrome webview native keyboard focus.
///
/// Chrome inputs (find bar, address bar) live in a native *sibling* view of
/// the focused content webview. React's `autoFocus` moves DOM focus inside
/// the chrome document, but the OS keeps delivering keys to the content view
/// until the chrome view itself takes focus — without this, Ctrl+F opened a
/// search box that typed into the page.
#[tauri::command]
pub fn webview_focus_chrome(app: AppHandle) -> Result<()> {
    if let Some(chrome) = app.get_webview(crate::webview::CHROME_WEBVIEW) {
        chrome.set_focus()?;
    }
    Ok(())
}

/* ---------------------------------------------------------------- bridge -- */

/// Forwards a shortcut typed while a content webview had focus.
///
/// Reachable from remote pages, so it validates aggressively: the shortcut must
/// be one the shell declares, and the tab must exist. Anything else is dropped
/// without touching application state.
#[tauri::command]
pub fn bridge_keydown(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
    shortcut: String,
) -> Result<()> {
    dispatch_shortcut(&app, &state, &tab_id, &shortcut);
    Ok(())
}

/// Validates and forwards a shortcut caught on a content view.
///
/// Shared by the injected bridge (`bridge_keydown`) and the native GTK key
/// handler in [`crate::webview::platform`]. Validation is aggressive because
/// the bridge path is reachable from remote pages: the shortcut must be one
/// the shell declares and the tab must exist, so a page cannot make the shell
/// act on a tab in a different workspace.
pub fn dispatch_shortcut<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    state: &AppState,
    tab_id: &str,
    shortcut: &str,
) {
    if !crate::webview::is_known_shortcut(shortcut) {
        tracing::debug!(%shortcut, "ignoring unknown shortcut from content");
        return;
    }
    let Ok(tab) = state.tabs.get(tab_id) else {
        tracing::debug!(%tab_id, "shortcut from a tab that no longer exists");
        return;
    };

    crate::webview::emit_to_chrome(
        app,
        events::SHORTCUT,
        ShortcutEvent {
            shortcut: shortcut.to_string(),
            tab_id: tab.id,
            workspace_id: tab.workspace_id,
        },
    );
}

/// Opens `url` in a new tab of the calling tab's workspace.
///
/// This backs the Vim-keys "open hint in new tab" gesture (`F`). Reachable
/// from remote pages, so it validates like the other bridge commands: the tab
/// must exist (workspace is *derived* from it, never taken from the caller)
/// and the URL must be plain http(s) — no file:, data: or custom schemes can
/// be smuggled into a webview through this path.
#[tauri::command]
pub fn bridge_open_url(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
    url: String,
) -> Result<TabsSnapshot> {
    let tab = state.tabs.get(&tab_id)?;

    let parsed: url::Url = url
        .parse()
        .map_err(|_| Error::invalid(format!("`{url}` is not a valid URL")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(Error::invalid("only http(s) links can open in a new tab"));
    }

    tab_open(app, state, tab.workspace_id, Some(url))
}

/// A shortcut forwarded from content, with the context it came from.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutEvent {
    pub shortcut: String,
    pub tab_id: String,
    pub workspace_id: String,
}

/// Receives scroll/title/URL updates from the injected bridge.
#[tauri::command]
pub fn bridge_page_state(
    app: AppHandle,
    state: State<'_, AppState>,
    tab_id: String,
    page_state: PageState,
) -> Result<()> {
    let snapshot = state.tabs.apply_page_state(&tab_id, page_state)?;
    push_tabs(&app, &snapshot);
    Ok(())
}
