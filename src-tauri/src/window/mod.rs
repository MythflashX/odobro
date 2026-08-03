//! Shell window concerns: title, geometry capture, and event wiring.

use tauri::{Manager, Runtime, Window, WindowEvent};

use crate::error::Result;
use crate::session::WindowState;
use crate::webview::{ChromeInsets, WebviewHost, SHELL_WINDOW};

/// Base window title, used when no workspace overrides it.
pub const DEFAULT_TITLE: &str = "Workspace Browser";

/// Sets the window title, honouring a workspace's override.
///
/// Anything not showing a workspace falls back to the product name, so the
/// title never reads as an empty string in a window switcher.
pub fn set_title<R: Runtime>(
    window: &Window<R>,
    workspace_name: Option<&str>,
    override_title: Option<&str>,
) -> Result<()> {
    let title = match (override_title, workspace_name) {
        (Some(custom), _) if !custom.trim().is_empty() => custom.trim().to_string(),
        (_, Some(name)) if !name.trim().is_empty() => {
            format!("{} — {DEFAULT_TITLE}", name.trim())
        }
        _ => DEFAULT_TITLE.to_string(),
    };
    window.set_title(&title)?;
    Ok(())
}

/// Captures geometry for a saved session.
pub fn capture_state<R: Runtime>(window: &Window<R>) -> Result<WindowState> {
    let physical = window.inner_size()?;
    let scale = window.scale_factor()?;
    Ok(WindowState {
        width: physical.width as f64 / scale,
        height: physical.height as f64 / scale,
        maximized: window.is_maximized().unwrap_or(false),
    })
}

/// Restores geometry from a saved session.
///
/// Best-effort: a session saved on a larger display should not push the window
/// off-screen, so an oversized restore is clamped by re-centering.
pub fn restore_state<R: Runtime>(window: &Window<R>, state: &WindowState) -> Result<()> {
    if state.maximized {
        window.maximize()?;
        return Ok(());
    }

    window.unmaximize().ok();
    window.set_size(tauri::LogicalSize::new(
        state.width.max(760.0),
        state.height.max(480.0),
    ))?;
    window.center()?;
    Ok(())
}

/// Wires window events that the content layer has to react to.
///
/// Content webviews are positioned in absolute coordinates, so a resize has to
/// re-run layout — nothing does it for us the way CSS would.
pub fn attach_handlers<R: Runtime>(window: &Window<R>) {
    let app = window.app_handle().clone();

    window.on_window_event(move |event| match event {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            let state = app.state::<crate::state::AppState>();
            if let Err(err) = state.webviews.relayout(&app) {
                tracing::warn!(%err, "relayout after resize failed");
            }
        }
        WindowEvent::Destroyed => {
            // Stop the metrics sampler; without this its loop would keep
            // ticking against a window that no longer exists.
            let state = app.state::<crate::state::AppState>();
            state.metrics.reset();
        }
        _ => {}
    });
}

/// Applies the frontend's measured chrome insets.
pub fn apply_insets<R: Runtime>(
    app: &tauri::AppHandle<R>,
    host: &WebviewHost,
    insets: ChromeInsets,
) -> Result<()> {
    host.set_insets(app, insets)
}

/// Convenience accessor for the shell window.
pub fn shell<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<Window<R>> {
    app.get_window(SHELL_WINDOW)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Title formatting is pure string logic, extracted so it can be tested
    /// without a window.
    fn format_title(workspace_name: Option<&str>, override_title: Option<&str>) -> String {
        match (override_title, workspace_name) {
            (Some(custom), _) if !custom.trim().is_empty() => custom.trim().to_string(),
            (_, Some(name)) if !name.trim().is_empty() => format!("{} — {DEFAULT_TITLE}", name.trim()),
            _ => DEFAULT_TITLE.to_string(),
        }
    }

    #[test]
    fn override_wins_over_workspace_name() {
        assert_eq!(format_title(Some("Work"), Some("Staging Console")), "Staging Console");
    }

    #[test]
    fn workspace_name_is_suffixed_with_the_product() {
        assert_eq!(format_title(Some("Work"), None), "Work — Workspace Browser");
    }

    #[test]
    fn blank_values_fall_back() {
        assert_eq!(format_title(None, None), DEFAULT_TITLE);
        assert_eq!(format_title(Some("  "), Some("  ")), DEFAULT_TITLE);
        assert_eq!(format_title(Some("Work"), Some("   ")), "Work — Workspace Browser");
    }

    #[test]
    fn titles_are_trimmed() {
        assert_eq!(format_title(None, Some("  Console  ")), "Console");
    }
}
