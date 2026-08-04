//! Workspace Browser — a lightweight desktop shell around the OS native
//! webview, organised around isolated workspaces rather than general browsing.
//!
//! # Module map
//!
//! | Module | Responsibility |
//! |---|---|
//! | [`storage`] | SQLite connection and migrations (configuration only) |
//! | [`workspace`] | workspace records and their persistence |
//! | [`profiles`] | isolated browser profiles and the platform matrix behind them |
//! | [`tabs`] | in-memory tab registry and restore stack |
//! | [`webview`] | multi-webview host: placement, navigation, devtools, the content bridge |
//! | [`session`] | explicit JSON session save/load |
//! | [`settings`] | global preferences |
//! | [`metrics`] | subscriber-gated resource sampling |
//! | [`plugins`] | contribution registry for future plugins |
//! | [`window`] | shell window title, geometry, event wiring |
//! | [`commands`] | the IPC adapter layer |
//!
//! # State
//!
//! There are no global mutable statics. [`state::AppState`] is constructed once
//! in [`run`] and handed to Tauri's managed-state container; command handlers
//! borrow it.

pub mod commands;
pub mod error;
pub mod metrics;
pub mod plugins;
pub mod profiles;
pub mod session;
pub mod settings;
pub mod state;
pub mod storage;
pub mod tabs;
pub mod webview;
pub mod window;
pub mod workspace;

use tauri::Manager;

use crate::state::AppState;

/// Builds and runs the application.
pub fn run() {
    init_tracing();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();

            let data_dir = app.path().app_data_dir()?;
            let state = AppState::new(&data_dir)?;

            // Browsing data never outlives an app run. Wiping at startup —
            // before any webview exists — is the guarantee; it covers crashes
            // and anything the engine flushed after the exit-time wipe.
            if let Err(err) = state.wipe_profile_data() {
                tracing::warn!(%err, "startup profile wipe failed");
            }

            app.manage(state);

            // Created hidden; `app_bootstrap` reveals it once React has painted,
            // which is what removes the white flash on cold start.
            let window = handle
                .state::<state::AppState>()
                .webviews
                .create_shell(&handle, crate::window::DEFAULT_TITLE)?;
            crate::window::attach_handlers(&window);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // bootstrap
            commands::system::app_bootstrap,
            commands::system::app_quit,
            // workspaces
            commands::workspaces::workspace_list,
            commands::workspaces::workspace_create,
            commands::workspaces::workspace_update,
            commands::workspaces::workspace_delete,
            commands::workspaces::workspace_duplicate,
            commands::workspaces::workspace_reorder,
            commands::workspaces::workspace_activate,
            commands::workspaces::workspace_export,
            commands::workspaces::workspace_import,
            // profiles
            commands::workspaces::profile_clear_data,
            commands::workspaces::profile_reset,
            commands::workspaces::profile_stats,
            // tabs
            commands::browsing::tab_list,
            commands::browsing::tab_open,
            commands::browsing::tab_close,
            commands::browsing::tab_restore_closed,
            commands::browsing::tab_activate,
            commands::browsing::tab_set_pinned,
            commands::browsing::tab_duplicate,
            commands::browsing::tab_reorder,
            commands::browsing::tab_navigate,
            // navigation
            commands::browsing::nav_back,
            commands::browsing::nav_forward,
            commands::browsing::nav_reload,
            commands::browsing::nav_hard_reload,
            commands::browsing::nav_home,
            // find in page
            commands::browsing::find_start,
            commands::browsing::find_next,
            commands::browsing::find_prev,
            commands::browsing::find_stop,
            // webview host
            commands::browsing::webview_set_layout,
            commands::browsing::webview_set_content_visible,
            commands::browsing::webview_toggle_devtools,
            commands::browsing::webview_set_zoom,
            commands::browsing::webview_focus_chrome,
            // content bridge
            commands::browsing::bridge_keydown,
            commands::browsing::bridge_page_state,
            commands::browsing::bridge_open_url,
            // sessions
            commands::sessions::session_list,
            commands::sessions::session_save,
            commands::sessions::session_load,
            commands::sessions::session_delete,
            commands::sessions::session_export,
            commands::sessions::session_import,
            // settings
            commands::system::settings_get,
            commands::system::settings_update,
            commands::system::settings_reset,
            // metrics
            commands::system::metrics_subscribe,
            commands::system::metrics_unsubscribe,
            // plugins
            commands::system::plugin_list,
            commands::system::plugin_contributions,
            commands::system::plugin_set_enabled,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Workspace Browser")
        .run(|handle, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                // Best effort — the startup wipe is the guarantee. This keeps
                // browsing data from sitting on disk between runs.
                if let Some(state) = handle.try_state::<state::AppState>() {
                    if let Err(err) = state.wipe_profile_data() {
                        tracing::warn!(%err, "exit profile wipe failed");
                    }
                }
            }
        });
}

/// Configures logging. Quiet by default; `WB_LOG=debug` turns it up.
fn init_tracing() {
    use tracing_subscriber::{fmt, EnvFilter};

    let filter = EnvFilter::try_from_env("WB_LOG")
        .unwrap_or_else(|_| EnvFilter::new("workspace_browser_lib=info,warn"));

    // A second initialization (tests, or an embedder calling `run` twice) is
    // not an error worth aborting startup for.
    let _ = fmt().with_env_filter(filter).with_target(false).try_init();
}
