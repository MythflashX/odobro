//! Bootstrap, preferences, metrics and plugin commands.

use tauri::{AppHandle, Manager, State};

use crate::error::Result;
use crate::plugins::{Contributions, PluginRecord};
use crate::settings::Preferences;
use crate::state::AppState;
use crate::webview::native_support;
use crate::workspace::repo;

use super::{Bootstrap, PlatformInfo};

/// Single round trip that returns everything needed to paint the first frame.
///
/// Also reveals the shell window: it is created hidden so the user never sees
/// an unpainted rectangle, and this is the first moment we know React is alive.
#[tauri::command]
pub fn app_bootstrap(app: AppHandle, state: State<'_, AppState>) -> Result<Bootstrap> {
    reveal_shell(&app);

    Ok(Bootstrap {
        workspaces: repo::list(&state.db)?,
        active_workspace_id: state.active_workspace(),
        preferences: crate::settings::get(&state.db)?,
        contributions: state.plugins.contributions()?,
        native_support: native_support(),
        platform: PlatformInfo::current(),
    })
}

#[tauri::command]
pub fn app_quit(app: AppHandle) {
    app.exit(0);
}

/* ----------------------------------------------------------- preferences -- */

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> Result<Preferences> {
    crate::settings::get(&state.db)
}

#[tauri::command]
pub fn settings_update(
    app: AppHandle,
    state: State<'_, AppState>,
    preferences: Preferences,
) -> Result<Preferences> {
    let stored = crate::settings::set(&state.db, preferences)?;

    // Turning the meters off must actually stop the sampler, not just hide the
    // readout — otherwise the "no background polling" promise is cosmetic.
    if !stored.show_resource_meters {
        state.metrics.reset();
    }

    let _ = app;
    Ok(stored)
}

#[tauri::command]
pub fn settings_reset(state: State<'_, AppState>) -> Result<Preferences> {
    crate::settings::reset(&state.db)
}

/* --------------------------------------------------------------- metrics -- */

/// Starts resource sampling. Idempotent per subscriber.
#[tauri::command]
pub fn metrics_subscribe(app: AppHandle, state: State<'_, AppState>) -> Result<()> {
    if !crate::settings::get(&state.db)?.show_resource_meters {
        return Ok(());
    }
    if state.metrics.subscribe() {
        crate::metrics::spawn(app, state.metrics.clone());
    }
    Ok(())
}

#[tauri::command]
pub fn metrics_unsubscribe(state: State<'_, AppState>) {
    state.metrics.unsubscribe();
}

/* --------------------------------------------------------------- plugins -- */

#[tauri::command]
pub fn plugin_list(state: State<'_, AppState>) -> Result<Vec<PluginRecord>> {
    state.plugins.list()
}

#[tauri::command]
pub fn plugin_contributions(state: State<'_, AppState>) -> Result<Contributions> {
    state.plugins.contributions()
}

#[tauri::command]
pub fn plugin_set_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> Result<PluginRecord> {
    state.plugins.set_enabled(&state.db, &id, enabled)
}

/// Reveals the shell window once the frontend has painted.
///
/// Creating the window hidden and showing it here is what removes the white
/// flash that every naive webview app opens with.
pub fn reveal_shell(app: &AppHandle) {
    if let Some(window) = app.get_window(crate::webview::SHELL_WINDOW) {
        let _ = window.show();
        let _ = window.set_focus();
    }
}
