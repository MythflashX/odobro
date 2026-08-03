//! Native webview settings that Tauri's portable API does not expose.
//!
//! `WorkspaceSettings` offers a few switches — JavaScript, hardware
//! acceleration, page cache — that have no portable Tauri equivalent. They are
//! applied here against the platform handle obtained from
//! [`tauri::webview::Webview::with_webview`].
//!
//! Coverage is deliberately explicit rather than silently partial;
//! [`supported`] reports what the running platform can actually enforce so the
//! settings UI can disable the controls it cannot honour instead of showing a
//! toggle that does nothing.

use serde::Serialize;
use tauri::Runtime;

use crate::error::Result;
use crate::workspace::model::WorkspaceSettings;

/// Which native toggles the current platform can enforce.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeSupport {
    pub javascript_toggle: bool,
    pub hardware_acceleration_toggle: bool,
    pub page_cache_toggle: bool,
    /// Extra browser arguments (`--flag`) — WebView2 only.
    pub launch_args: bool,
    /// `Ctrl+F` find-in-page, via the engine's own highlighter.
    pub find_in_page: bool,
}

/// Capability report for the running platform.
pub const fn supported() -> NativeSupport {
    #[cfg(target_os = "linux")]
    {
        NativeSupport {
            javascript_toggle: true,
            hardware_acceleration_toggle: true,
            page_cache_toggle: true,
            launch_args: false,
            find_in_page: true,
        }
    }
    #[cfg(target_os = "windows")]
    {
        // WebView2's Find API (`ICoreWebView2Find`) postdates the SDK that
        // webview2-com 0.38 wraps; wire it up when the pin moves.
        NativeSupport {
            javascript_toggle: true,
            hardware_acceleration_toggle: false,
            page_cache_toggle: false,
            launch_args: true,
            find_in_page: false,
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        // WKWebView exposes `allowsContentJavaScript` only on the per-navigation
        // `WKWebpagePreferences`, which wry owns; there is no hook for it today.
        NativeSupport {
            javascript_toggle: false,
            hardware_acceleration_toggle: false,
            page_cache_toggle: false,
            launch_args: false,
            find_in_page: false,
        }
    }
}

/// Applies the platform-specific subset of `settings` to a live webview.
///
/// Best-effort: a failure to reach the native handle downgrades a workspace
/// preference, which is worth a warning but never worth failing the navigation
/// the user asked for.
pub fn apply<R: Runtime>(webview: &tauri::webview::Webview<R>, settings: &WorkspaceSettings) -> Result<()> {
    let javascript = settings.javascript_enabled;
    let hardware = settings.hardware_acceleration;
    let cache = settings.cache_enabled;
    let devtools = settings.devtools;

    let _ = (javascript, hardware, cache, devtools);

    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt, WebViewExt};

        webview.with_webview(move |platform| {
            let inner = platform.inner();
            let Some(settings) = WebViewExt::settings(&inner) else {
                tracing::warn!("webkit webview reported no settings object");
                return;
            };
            settings.set_enable_javascript(javascript);
            settings.set_enable_page_cache(cache);
            settings.set_enable_developer_extras(devtools);
            settings.set_hardware_acceleration_policy(if hardware {
                HardwareAccelerationPolicy::OnDemand
            } else {
                HardwareAccelerationPolicy::Never
            });
        })?;
    }

    #[cfg(target_os = "windows")]
    {
        webview.with_webview(move |platform| unsafe {
            let controller = platform.controller();
            let Ok(core) = controller.CoreWebView2() else {
                tracing::warn!("could not reach CoreWebView2");
                return;
            };
            let Ok(settings) = core.Settings() else {
                tracing::warn!("could not reach CoreWebView2 settings");
                return;
            };
            let _ = settings.SetIsScriptEnabled(javascript.into());
            let _ = settings.SetAreDevToolsEnabled(devtools.into());
        })?;
    }

    Ok(())
}

/* ------------------------------------------------------------ find in page -- */

/// Match count for the active search, pushed as [`crate::webview::events::FIND`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FindStatus {
    pub tab_id: String,
    pub matches: u32,
}

/// Connects the engine's find signals so match counts reach the UI.
///
/// Called once per webview, right after construction. Counting is asynchronous
/// in WebKit — the result arrives by signal, never by return value — which is
/// why the whole feature is event-shaped.
#[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
pub fn wire_find<R: Runtime>(webview: &tauri::webview::Webview<R>, tab_id: &str) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use tauri::Manager;
        use webkit2gtk::{FindControllerExt, WebViewExt};

        let app = webview.app_handle().clone();
        let tab = tab_id.to_string();
        webview.with_webview(move |platform| {
            let Some(finder) = WebViewExt::find_controller(&platform.inner()) else {
                tracing::warn!("webview has no find controller");
                return;
            };
            {
                let app = app.clone();
                let tab = tab.clone();
                finder.connect_counted_matches(move |_, count| {
                    crate::webview::emit_to_chrome(
                        &app,
                        crate::webview::events::FIND,
                        FindStatus {
                            tab_id: tab.clone(),
                            matches: count,
                        },
                    );
                });
            }
            finder.connect_failed_to_find_text(move |_| {
                crate::webview::emit_to_chrome(
                    &app,
                    crate::webview::events::FIND,
                    FindStatus {
                        tab_id: tab.clone(),
                        matches: 0,
                    },
                );
            });
        })?;
    }
    Ok(())
}

/// Starts (or restarts) a search — case-insensitive and wrapping, the defaults
/// every browser ships.
pub fn find_start<R: Runtime>(webview: &tauri::webview::Webview<R>, query: &str) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{FindControllerExt, FindOptions, WebViewExt};

        let query = query.to_string();
        webview.with_webview(move |platform| {
            if let Some(finder) = WebViewExt::find_controller(&platform.inner()) {
                let options = (FindOptions::CASE_INSENSITIVE | FindOptions::WRAP_AROUND).bits();
                finder.search(&query, options, u32::MAX);
                finder.count_matches(&query, options, u32::MAX);
            }
        })?;
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (webview, query);
        Err(find_unsupported())
    }
}

/// Moves the selection to the next or previous match.
pub fn find_step<R: Runtime>(webview: &tauri::webview::Webview<R>, forward: bool) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{FindControllerExt, WebViewExt};

        webview.with_webview(move |platform| {
            if let Some(finder) = WebViewExt::find_controller(&platform.inner()) {
                if forward {
                    finder.search_next();
                } else {
                    finder.search_previous();
                }
            }
        })?;
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (webview, forward);
        Err(find_unsupported())
    }
}

/// Ends the search and clears every highlight.
pub fn find_stop<R: Runtime>(webview: &tauri::webview::Webview<R>) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{FindControllerExt, WebViewExt};

        webview.with_webview(move |platform| {
            if let Some(finder) = WebViewExt::find_controller(&platform.inner()) {
                finder.search_finish();
            }
        })?;
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = webview;
        Err(find_unsupported())
    }
}

#[cfg(not(target_os = "linux"))]
fn find_unsupported() -> crate::error::Error {
    crate::error::Error::invalid("find in page is not supported on this platform yet")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_report_matches_the_build_target() {
        let s = supported();
        if cfg!(target_os = "linux") {
            assert!(s.javascript_toggle);
            assert!(s.hardware_acceleration_toggle);
            assert!(s.find_in_page, "WebKitGTK has a FindController");
            assert!(!s.launch_args, "browser args are a WebView2 concept");
        }
        if cfg!(target_os = "macos") {
            assert!(
                !s.javascript_toggle,
                "WKWebView exposes no hook for this today — do not claim it"
            );
        }
    }
}
