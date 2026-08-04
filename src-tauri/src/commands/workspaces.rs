//! Workspace lifecycle and activation.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};

use crate::error::{Error, Result};
use crate::profiles::ProfileStats;
use crate::state::AppState;
use crate::storage::now_ms;
use crate::tabs::TabsSnapshot;
use crate::webview::{events, ContentSpec};
use crate::workspace::model::{
    NewWorkspace, Workspace, WorkspaceExport, WorkspacePatch, EXPORT_FORMAT,
};
use crate::workspace::repo;

#[tauri::command]
pub fn workspace_list(state: State<'_, AppState>) -> Result<Vec<Workspace>> {
    repo::list(&state.db)
}

#[tauri::command]
pub fn workspace_create(state: State<'_, AppState>, input: NewWorkspace) -> Result<Workspace> {
    let workspace = repo::create(&state.db, input)?;
    // Materialize the profile directory eagerly so the settings pane can report
    // a real path the moment the workspace exists.
    state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;
    Ok(workspace)
}

#[tauri::command]
pub fn workspace_update(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    patch: WorkspacePatch,
) -> Result<Workspace> {
    let before = repo::get(&state.db, &id)?;
    let after = repo::update(&state.db, &id, patch)?;

    // Settings that are bound at webview construction cannot be applied to
    // live webviews. Rebuilding them is the only way to honour the change, so
    // do it now rather than leaving the UI out of sync with reality.
    let needs_rebuild = before.settings.user_agent != after.settings.user_agent
        || before.settings.is_ephemeral() != after.settings.is_ephemeral()
        || before.settings.launch_args != after.settings.launch_args;

    if state.active_workspace().as_deref() == Some(id.as_str()) {
        if needs_rebuild {
            rebuild_workspace_webviews(&app, &state, &after)?;
        } else {
            // Zoom and the native toggles can be applied in place.
            let snapshot = state.tabs.snapshot(&id)?;
            for tab in &snapshot.tabs {
                let _ = state.webviews.set_zoom(&app, &tab.id, after.settings.zoom);
            }
        }

        if let Some(window) = crate::window::shell(&app) {
            crate::window::set_title(
                &window,
                Some(&after.name),
                after.settings.window_title.as_deref(),
            )?;
        }
    }

    Ok(after)
}

#[tauri::command]
pub fn workspace_delete(app: AppHandle, state: State<'_, AppState>, id: String) -> Result<()> {
    // Order matters: tear down webviews before touching the profile directory,
    // or the still-running engine will rewrite files as we delete them.
    for tab_id in state.tabs.clear_workspace(&id)? {
        let _ = state.webviews.detach(&app, &tab_id);
    }

    let workspace = repo::delete(&state.db, &id)?;
    state.profiles.purge(&workspace.profile_id)?;
    state.sessions.purge_workspace(&id)?;

    if state.active_workspace().as_deref() == Some(id.as_str()) {
        state.set_active_workspace(None)?;
    }
    Ok(())
}

#[tauri::command]
pub fn workspace_duplicate(state: State<'_, AppState>, id: String) -> Result<Workspace> {
    let copy = repo::duplicate(&state.db, &id)?;
    state
        .profiles
        .ensure(&copy.profile_id, copy.settings.is_ephemeral())?;
    Ok(copy)
}

#[tauri::command]
pub fn workspace_reorder(state: State<'_, AppState>, ids: Vec<String>) -> Result<Vec<Workspace>> {
    repo::reorder(&state.db, &ids)
}

/// Switches to a workspace, building any missing webviews.
///
/// The previous workspace's pages keep running but stop painting, so switching
/// back is instant and does not reload anything.
#[tauri::command]
pub fn workspace_activate(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<TabsSnapshot> {
    let workspace = repo::get(&state.db, &id)?;

    if let Some(previous) = state.active_workspace() {
        if previous != id {
            let previous_tabs: Vec<String> = state
                .tabs
                .snapshot(&previous)?
                .tabs
                .into_iter()
                .map(|t| t.id)
                .collect();
            state.webviews.hide_all(&app, &previous_tabs)?;
        }
    }

    let profile = state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    // A workspace is never shown empty, but what it shows is a blank start
    // page — the home URL only loads when the user asks for it. Auto-loading
    // would fire requests (and receive cookies) the user never initiated.
    let mut snapshot = state.tabs.snapshot(&id)?;
    if snapshot.tabs.is_empty() {
        let (_, fresh) = state.tabs.open(&id, crate::tabs::BLANK_URL.to_string())?;
        snapshot = fresh;
    }

    for tab in &snapshot.tabs {
        if app
            .get_webview(&crate::webview::content_label(&tab.id))
            .is_some()
        {
            continue;
        }
        state.webviews.attach(
            &app,
            ContentSpec {
                tab_id: &tab.id,
                url: &tab.url,
                profile: &profile,
                settings: &workspace.settings,
                restore_scroll: (tab.scroll_y > 0.0).then_some(tab.scroll_y),
                visible: Some(tab.id.as_str()) == snapshot.active_tab_id.as_deref(),
            },
        )?;
    }

    let sibling_ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
    state
        .webviews
        .focus(&app, &sibling_ids, snapshot.active_tab_id.as_deref())?;

    if let Some(window) = crate::window::shell(&app) {
        crate::window::set_title(
            &window,
            Some(&workspace.name),
            workspace.settings.window_title.as_deref(),
        )?;
    }

    state.set_active_workspace(Some(id.clone()))?;
    crate::webview::emit_to_chrome(&app, events::WORKSPACE, &id);
    Ok(snapshot)
}

#[tauri::command]
pub fn workspace_export(state: State<'_, AppState>, id: String, path: String) -> Result<String> {
    let workspace = repo::get(&state.db, &id)?;
    let export = WorkspaceExport::from_workspace(&workspace, now_ms());
    let json = serde_json::to_string_pretty(&export)?;

    let path = PathBuf::from(path);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, json)?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn workspace_import(state: State<'_, AppState>, path: String) -> Result<Workspace> {
    let raw = std::fs::read_to_string(&path)?;
    let export: WorkspaceExport = serde_json::from_str(&raw)?;

    if export.format > EXPORT_FORMAT {
        return Err(Error::invalid(format!(
            "this workspace file was written by a newer version (format {}, this build reads {EXPORT_FORMAT})",
            export.format
        )));
    }

    // An import always creates a *new* profile — the export never contained
    // one, so the imported workspace starts logged out.
    let workspace = repo::create(
        &state.db,
        NewWorkspace {
            name: export.name,
            icon: Some(export.icon),
            accent: export.accent,
            base_url: Some(export.base_url),
            settings: Some(export.settings),
        },
    )?;
    state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;
    Ok(workspace)
}

/* -------------------------------------------------------------- profiles -- */

#[tauri::command]
pub fn profile_stats(state: State<'_, AppState>, workspace_id: String) -> Result<ProfileStats> {
    let workspace = repo::get(&state.db, &workspace_id)?;
    state
        .profiles
        .stats(&workspace.profile_id, workspace.settings.is_ephemeral())
}

/// The erase button: as effective as quitting the browser and reopening an
/// incognito window.
///
/// Order matters here.
///
/// 1. Ask the live engines to forget, while they still exist — this reaches
///    the data the platform holds outside the profile directory.
/// 2. Destroy every webview. The web processes die with them, taking session
///    cookies, service workers and every in-memory cache — the state that
///    survives a mere "clear data" in an ordinary browser until restart.
/// 3. Wipe the profile directory. Anything recreated after this belongs to a
///    session that no longer exists.
/// 4. Leave one fresh start-page tab, exactly like a new incognito window.
///
/// The closed-tab stack goes too: `Ctrl+Shift+T` resurrecting the session you
/// just erased would defeat the point.
#[tauri::command]
pub fn profile_clear_data(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<TabsSnapshot> {
    let live = state.tabs.snapshot(&workspace_id)?;
    for tab in &live.tabs {
        // Start-page tabs have no webview to clear; skipping them is correct.
        let _ = state.webviews.clear_browsing_data(&app, &tab.id);
    }

    for tab_id in state.tabs.clear_workspace(&workspace_id)? {
        let _ = state.webviews.detach(&app, &tab_id);
    }

    let workspace = repo::get(&state.db, &workspace_id)?;
    state.profiles.purge(&workspace.profile_id)?;
    state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    let (_, snapshot) = state
        .tabs
        .open(&workspace_id, crate::tabs::BLANK_URL.to_string())?;
    push_tabs(&app, &snapshot);
    Ok(snapshot)
}

/// Discards the profile entirely and rebuilds the workspace on a clean one.
///
/// Unlike `profile_clear_data`, this rotates to a brand new profile id, which
/// is the only way to be certain nothing survives — a data store the engine
/// still holds open cannot be fully emptied in place.
#[tauri::command]
pub fn profile_reset(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
) -> Result<TabsSnapshot> {
    for tab_id in state.tabs.clear_workspace(&workspace_id)? {
        let _ = state.webviews.detach(&app, &tab_id);
    }

    let (old_profile, workspace) = repo::rotate_profile(&state.db, &workspace_id)?;
    state.profiles.purge(&old_profile)?;
    state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    if state.active_workspace().as_deref() == Some(workspace_id.as_str()) {
        workspace_activate(app, state, workspace_id)
    } else {
        state.tabs.snapshot(&workspace_id)
    }
}

/* --------------------------------------------------------------- helpers -- */

/// Destroys and recreates every webview of a workspace, preserving its tabs.
///
/// Needed whenever a setting bound at construction time changes (user agent,
/// persistence mode, browser arguments).
pub(crate) fn rebuild_workspace_webviews(
    app: &AppHandle,
    state: &AppState,
    workspace: &Workspace,
) -> Result<()> {
    let snapshot = state.tabs.snapshot(&workspace.id)?;
    let profile = state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    for tab in &snapshot.tabs {
        state.webviews.detach(app, &tab.id)?;
        state.webviews.attach(
            app,
            ContentSpec {
                tab_id: &tab.id,
                url: &tab.url,
                profile: &profile,
                settings: &workspace.settings,
                restore_scroll: (tab.scroll_y > 0.0).then_some(tab.scroll_y),
                visible: Some(tab.id.as_str()) == snapshot.active_tab_id.as_deref(),
            },
        )?;
    }

    let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
    state
        .webviews
        .focus(app, &ids, snapshot.active_tab_id.as_deref())?;
    Ok(())
}

/// Resolves the workspace a tab belongs to along with its profile.
pub(crate) fn workspace_for_tab(state: &AppState, tab_id: &str) -> Result<Workspace> {
    let tab = state.tabs.get(tab_id)?;
    repo::get(&state.db, &tab.workspace_id)
}

/// Emits the current tab snapshot for a workspace.
pub(crate) fn push_tabs<R: tauri::Runtime>(app: &AppHandle<R>, snapshot: &TabsSnapshot) {
    crate::webview::emit_to_chrome(app, events::TABS, snapshot.clone());
}
