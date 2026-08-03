//! IPC boundary.
//!
//! Commands are thin adapters: they validate the request, call into a domain
//! module, push the resulting snapshot to the chrome webview and return. All
//! behaviour lives in the modules they delegate to, which is what keeps the
//! domain logic unit-testable without a running window.
//!
//! Every command listed here must also appear in `build.rs`, which generates
//! its ACL permission. A command missing from that list is unreachable — the
//! macro strips it from the handler at compile time.

pub mod browsing;
pub mod sessions;
pub mod system;
pub mod workspaces;

use serde::Serialize;

use crate::plugins::Contributions;
use crate::profiles::Persistence;
use crate::settings::Preferences;
use crate::webview::NativeSupport;
use crate::workspace::model::Workspace;

/// Everything the frontend needs to render its first frame.
///
/// Returned by a single `app_bootstrap` call rather than five round trips —
/// the cold-start budget is 300ms and each IPC hop costs real milliseconds.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub workspaces: Vec<Workspace>,
    pub active_workspace_id: Option<String>,
    pub preferences: Preferences,
    pub contributions: Contributions,
    /// What the running platform can actually enforce, so the settings UI can
    /// disable controls it cannot honour instead of lying.
    pub native_support: NativeSupport,
    pub platform: PlatformInfo,
}

/// Static facts about the host, resolved once.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformInfo {
    pub os: &'static str,
    /// Human-readable name of the webview engine in use.
    pub engine: &'static str,
    /// Whether profiles survive a restart on this platform.
    pub profile_persistence: Persistence,
    pub app_version: &'static str,
}

impl PlatformInfo {
    pub fn current() -> Self {
        let engine = if cfg!(target_os = "windows") {
            "WebView2"
        } else if cfg!(target_os = "macos") {
            "WKWebView"
        } else {
            "WebKitGTK"
        };

        Self {
            os: std::env::consts::OS,
            engine,
            profile_persistence: if crate::profiles::platform_supports_persistent_profiles() {
                Persistence::Persistent
            } else {
                Persistence::EphemeralByPlatform
            },
            app_version: env!("CARGO_PKG_VERSION"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_info_names_the_right_engine() {
        let info = PlatformInfo::current();
        if cfg!(target_os = "linux") {
            assert_eq!(info.engine, "WebKitGTK");
            assert_eq!(info.profile_persistence, Persistence::Persistent);
        }
        assert!(!info.app_version.is_empty());
    }
}
