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
    let cookies = settings.cookies_enabled;

    let _ = (javascript, hardware, cache, devtools, cookies);

    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{
            CookieAcceptPolicy, CookieManagerExt, HardwareAccelerationPolicy, SettingsExt,
            WebViewExt, WebsiteDataManagerExt,
        };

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

            // "Cookies off" used to mean only "do not write them to disk":
            // the profile was forced non-persistent and the engine went on
            // accepting cookies in memory for the life of the run. A user who
            // turns cookies off to stop two Odoo instances sharing a
            // `session_id` got no such protection. Refuse them for real.
            if !cookies {
                match WebViewExt::website_data_manager(&inner).and_then(|dm| dm.cookie_manager()) {
                    Some(manager) => manager.set_accept_policy(CookieAcceptPolicy::Never),
                    None => tracing::warn!("no cookie manager; cannot honour cookies-off"),
                }
            }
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
/// Intercepts the shell's keyboard chords at the GTK level, before WebKit
/// forwards the event to the page.
///
/// The injected bridge does the same job from inside the page, but injected
/// scripts never run on WebKit error pages — a "Connection refused" page used
/// to swallow every shortcut. The native handler works no matter what the
/// page is doing, and when it consumes a chord the page (and therefore the
/// bridge) never sees the event, so the two paths cannot double-fire.
pub fn wire_keys<R: Runtime>(webview: &tauri::webview::Webview<R>, tab_id: &str) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::WidgetExt;
        use tauri::Manager;

        let app = webview.app_handle().clone();
        let tab = tab_id.to_string();
        webview.with_webview(move |platform| {
            platform.inner().connect_key_press_event(move |_, event| {
                let Some(id) = shortcut_for(event) else {
                    return gtk::glib::Propagation::Proceed;
                };
                let state = app.state::<crate::state::AppState>();
                crate::commands::browsing::dispatch_shortcut(&app, &state, &tab, id);
                gtk::glib::Propagation::Stop
            });
        })?;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (webview, tab_id);
    }
    Ok(())
}

/// Replaces WebKit's stock error page with the app's own (see
/// [`crate::webview::error_page`]) whenever a load fails.
///
/// Two failure kinds are deliberately left alone: cancellations (the user
/// navigated away mid-load) and policy interruptions — the latter fire every
/// time a download starts, and painting an error page over a tab that just
/// successfully started a download would be exactly wrong.
pub fn wire_error_page<R: Runtime>(webview: &tauri::webview::Webview<R>) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::WebViewExt;

        webview.with_webview(|platform| {
            platform.inner().connect_load_failed(|view, _event, uri, error| {
                if error.matches(webkit2gtk::NetworkError::Cancelled)
                    || error.matches(webkit2gtk::PolicyError::FrameLoadInterruptedByPolicyChange)
                {
                    return false;
                }
                tracing::debug!(%uri, error = %error, "load failed, showing error page");
                view.load_alternate_html(&crate::webview::error_page::render(uri, error.message()), uri, Some(uri));
                true
            });
        })?;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = webview;
    }
    Ok(())
}

/// Maps a GTK key event to a shortcut id the shell knows, mirroring the
/// bridge's table. Returns `None` for anything the page should keep.
#[cfg(target_os = "linux")]
fn shortcut_for(event: &gtk::gdk::EventKey) -> Option<&'static str> {
    use gtk::gdk::keys::constants as key;
    use gtk::gdk::ModifierType;

    let state = event.state();
    if !state.contains(ModifierType::CONTROL_MASK) || state.contains(ModifierType::MOD1_MASK) {
        return None;
    }
    let shift = state.contains(ModifierType::SHIFT_MASK);

    // Ctrl+Tab arrives as `Tab`; Ctrl+Shift+Tab arrives as `ISO_Left_Tab`.
    let keyval = event.keyval();
    if keyval == key::Tab || keyval == key::KP_Tab || keyval == key::ISO_Left_Tab {
        return Some(if shift { "prev-tab" } else { "next-tab" });
    }

    // Keypad zoom keys have their own keyvals that `to_unicode` may not map.
    if keyval == key::KP_Add {
        return Some("zoom-in");
    }
    if keyval == key::KP_Subtract {
        return Some("zoom-out");
    }
    if keyval == key::KP_0 || keyval == key::KP_Insert {
        return Some("zoom-reset");
    }

    let ch = keyval.to_unicode()?.to_ascii_lowercase();
    let id = match (ch, shift) {
        ('t', false) => "new-tab",
        ('t', true) => "restore-tab",
        ('w', false) => "close-tab",
        ('l', false) => "focus-address",
        ('r', false) => "reload",
        ('r', true) => "hard-reload",
        ('i', true) => "toggle-devtools",
        ('k', false) => "command-palette",
        (',', false) => "workspace-settings",
        ('b', false) => "toggle-sidebar",
        ('.', false) => "toggle-debug",
        ('f', false) => "find",
        ('1', false) => "workspace-1",
        ('2', false) => "workspace-2",
        ('3', false) => "workspace-3",
        ('4', false) => "workspace-4",
        ('5', false) => "workspace-5",
        ('6', false) => "workspace-6",
        ('7', false) => "workspace-7",
        ('8', false) => "workspace-8",
        ('9', false) => "workspace-9",
        // `+` is Shift+`=` on most layouts, so both spellings zoom in; `0`
        // resets. Consuming these keeps browser-standard zoom chords from
        // leaking into the page as bare keydowns.
        ('+', _) => "zoom-in",
        ('=', false) => "zoom-in",
        ('-', false) => "zoom-out",
        ('0', false) => "zoom-reset",
        _ => return None,
    };
    Some(id)
}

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
