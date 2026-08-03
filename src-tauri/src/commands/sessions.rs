//! Explicit session commands.
//!
//! Nothing in this file runs without a user gesture. There is no autosave, no
//! save-on-quit and no save-on-switch — see [`crate::session`] for why that is
//! a structural property rather than a convention.

use std::path::PathBuf;

use tauri::{AppHandle, State};

use crate::error::Result;
use crate::session::{to_tabs, SavedSession, SessionSummary, WindowState};
use crate::state::AppState;
use crate::tabs::TabsSnapshot;
use crate::webview::ContentSpec;
use crate::workspace::repo;

use super::workspaces::push_tabs;

#[tauri::command]
pub fn session_list(state: State<'_, AppState>, workspace_id: String) -> Result<Vec<SessionSummary>> {
    state.sessions.list(&workspace_id)
}

/// Captures the workspace's open tabs under a name.
#[tauri::command]
pub fn session_save(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
    name: String,
    tab_ids: Option<Vec<String>>,
) -> Result<SavedSession> {
    let snapshot = state.tabs.snapshot(&workspace_id)?;

    // `tab_ids` narrows the session to the tabs the user picked; absent means
    // everything. Selection is the point — a session is a *chosen* set.
    let tabs: Vec<_> = match &tab_ids {
        Some(ids) => snapshot
            .tabs
            .iter()
            .filter(|t| ids.contains(&t.id))
            .cloned()
            .collect(),
        None => snapshot.tabs.clone(),
    };
    if tabs.is_empty() {
        return Err(crate::error::Error::invalid(
            "a session needs at least one tab",
        ));
    }

    let active = snapshot
        .active_tab_id
        .as_deref()
        .filter(|id| tabs.iter().any(|t| t.id == *id));

    let window = crate::window::shell(&app)
        .and_then(|w| crate::window::capture_state(&w).ok())
        .unwrap_or_default();

    let session = SavedSession::capture(&workspace_id, name.trim(), &tabs, active, window);
    state.sessions.save(&session)
}

/// Replaces the workspace's tabs with a saved session.
///
/// The current tabs are discarded outright — they were never persisted, and
/// silently merging two sets of tabs would be worse than either outcome. The
/// frontend confirms first when the workspace has unsaved tabs.
#[tauri::command]
pub fn session_load(
    app: AppHandle,
    state: State<'_, AppState>,
    workspace_id: String,
    session_id: String,
) -> Result<TabsSnapshot> {
    let session = state.sessions.load(&workspace_id, &session_id)?;
    let workspace = repo::get(&state.db, &workspace_id)?;

    for tab_id in state.tabs.clear_workspace(&workspace_id)? {
        let _ = state.webviews.detach(&app, &tab_id);
    }

    let (tabs, active) = to_tabs(&session);
    let snapshot = state.tabs.replace(&workspace_id, tabs, active)?;

    let profile = state
        .profiles
        .ensure(&workspace.profile_id, workspace.settings.is_ephemeral())?;

    for tab in &snapshot.tabs {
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

    let ids: Vec<String> = snapshot.tabs.iter().map(|t| t.id.clone()).collect();
    state
        .webviews
        .focus(&app, &ids, snapshot.active_tab_id.as_deref())?;

    if let Some(window) = crate::window::shell(&app) {
        let _ = crate::window::restore_state(&window, &session.window);
    }

    push_tabs(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
pub fn session_delete(
    state: State<'_, AppState>,
    workspace_id: String,
    session_id: String,
) -> Result<()> {
    state.sessions.delete(&workspace_id, &session_id)
}

#[tauri::command]
pub fn session_export(
    state: State<'_, AppState>,
    workspace_id: String,
    session_id: String,
    path: String,
) -> Result<String> {
    let session = state.sessions.load(&workspace_id, &session_id)?;
    let path = PathBuf::from(path);
    state.sessions.export_to(&session, &path)?;
    Ok(path.display().to_string())
}

#[tauri::command]
pub fn session_import(
    state: State<'_, AppState>,
    workspace_id: String,
    path: String,
) -> Result<SavedSession> {
    state
        .sessions
        .import_from(&PathBuf::from(path), &workspace_id)
}

/// Geometry helper used by the frontend before saving, so a session records the
/// window the user is actually looking at.
pub fn current_window_state(app: &AppHandle) -> WindowState {
    crate::window::shell(app)
        .and_then(|w| crate::window::capture_state(&w).ok())
        .unwrap_or_default()
}
