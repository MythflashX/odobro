//! Workspace domain types.

use serde::{Deserialize, Serialize};

/// A workspace is the unit of isolation: a name, a home page, and a browser
/// profile that no other workspace can observe.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: String,
    pub name: String,
    /// Icon identifier. Either a `lucide:` name or a literal emoji — the
    /// frontend decides how to render it, the backend just stores the string.
    pub icon: String,
    /// Optional per-workspace accent override (hex). Falls back to the global
    /// accent when `None`, which is what makes workspace switching legible at a
    /// glance without adding chrome.
    pub accent: Option<String>,
    pub base_url: String,
    /// Identifies the isolated profile. On Linux/Windows this names a directory;
    /// on macOS its bytes are the `WKWebsiteDataStore` identifier.
    pub profile_id: String,
    pub position: i64,
    pub settings: WorkspaceSettings,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Per-workspace webview configuration.
///
/// Stored as a JSON blob rather than columns so that adding a knob does not
/// require a migration. Unknown fields from a newer version are dropped on read
/// rather than failing the whole record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkspaceSettings {
    /// How tabs relate to each other — see [`TabMode`]. The default is
    /// [`TabMode::Isolated`]: every tab is its own incognito world.
    pub tab_mode: TabMode,
    /// Overrides the platform default user agent when set.
    pub user_agent: Option<String>,
    /// Extra browser arguments. **Windows/WebView2 only** — WebKitGTK and
    /// WKWebView have no equivalent, so these are ignored elsewhere.
    pub launch_args: Vec<String>,
    /// When false the profile is created in incognito/non-persistent mode, so
    /// nothing reaches disk in the first place.
    pub cache_enabled: bool,
    /// Cookies are cleared on workspace teardown when false.
    pub cookies_enabled: bool,
    pub javascript_enabled: bool,
    pub hardware_acceleration: bool,
    /// Replaces the window title while this workspace is active.
    pub window_title: Option<String>,
    pub zoom: f64,
    /// Whether the devtools toggle is available for this workspace's webviews.
    pub devtools: bool,
    /// Vimium-style keyboard control in pages: `f`/`F` link hints, `j`/`k`/
    /// `d`/`u`/`gg`/`G` scrolling. Off when a site needs those letters itself.
    #[serde(default = "default_true")]
    pub vim_keys: bool,
    /// Database to pin for multi-db servers (Odoo's `?db=` convention).
    ///
    /// Tabs here are cookieless by design, and a multi-db Odoo with a filter
    /// answers a bare URL with the database selector (or a 500 on `/web/
    /// login`). When set, navigations that target the workspace's own host
    /// get `db=<name>` appended so every fresh tab lands on the right
    /// database. `None` (or blank) pins nothing.
    #[serde(default)]
    pub database: Option<String>,
}

/// serde's `default` on the container gives `bool::default()` (false); this
/// exists so settings blobs written before `vimKeys` adopt **on**, not off.
fn default_true() -> bool {
    true
}

/// What a tab shares with its neighbours.
///
/// This exists because HTTP cookies ignore ports: `localhost:9019` and
/// `localhost:9017` are the *same* cookie domain, and two Odoo instances both
/// call their cookie `session_id` — so any two tabs sharing a jar log each
/// other out. Isolated tabs make the collision impossible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TabMode {
    /// Every tab is its own incognito context: private in-memory cookies,
    /// cache and storage, all destroyed when the tab closes. Nothing touches
    /// disk, and no tab can see another's session.
    #[default]
    Isolated,
    /// All tabs share the workspace's persistent profile — the conventional
    /// browser model, for when staying signed in across tabs matters more
    /// than isolation.
    Shared,
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            tab_mode: TabMode::default(),
            user_agent: None,
            launch_args: Vec::new(),
            cache_enabled: true,
            cookies_enabled: true,
            javascript_enabled: true,
            hardware_acceleration: true,
            window_title: None,
            zoom: 1.0,
            devtools: true,
            vim_keys: true,
            database: None,
        }
    }
}

impl WorkspaceSettings {
    /// Clamps values that would otherwise put the webview in a bad state.
    pub fn normalized(mut self) -> Self {
        self.zoom = self.zoom.clamp(0.25, 5.0);
        if let Some(ua) = &self.user_agent {
            if ua.trim().is_empty() {
                self.user_agent = None;
            }
        }
        self.launch_args.retain(|a| !a.trim().is_empty());
        self
    }

    /// True when the profile should never persist to disk.
    ///
    /// Disabling *either* cache or cookies puts the whole profile in
    /// non-persistent mode, because the platform webviews expose one
    /// persistence switch, not per-store toggles.
    ///
    /// Non-persistent is *not* the same as off, and this must not be read as
    /// if it were: it governs where data lives, never whether it is collected.
    /// Refusing cookies outright is a separate, engine-level act — see the
    /// accept-policy branch in [`crate::webview::platform::apply`].
    pub fn is_ephemeral(&self) -> bool {
        self.tab_mode == TabMode::Isolated || !self.cache_enabled || !self.cookies_enabled
    }
}

/// Fields accepted when creating a workspace. Everything except `name` is
/// optional so the "new workspace" flow can be a single text field.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewWorkspace {
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub settings: Option<WorkspaceSettings>,
}

/// Partial update. `None` means "leave unchanged"; note that clearing an
/// optional field like `accent` uses `Some(None)` via the double option.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspacePatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default, with = "double_option")]
    pub accent: Option<Option<String>>,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub settings: Option<WorkspaceSettings>,
}

/// The portable representation written by "Export workspace".
///
/// Contains configuration only — never cookies or cache. Importing an export
/// therefore gives you the *setup*, not the logged-in state, which is the
/// intended semantic: exports are safe to commit to a repo or share.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceExport {
    /// Format version, so a future importer can migrate old files.
    pub format: u32,
    pub exported_at: i64,
    pub name: String,
    pub icon: String,
    pub accent: Option<String>,
    pub base_url: String,
    pub settings: WorkspaceSettings,
}

/// Current export format version.
pub const EXPORT_FORMAT: u32 = 1;

impl WorkspaceExport {
    pub fn from_workspace(ws: &Workspace, exported_at: i64) -> Self {
        Self {
            format: EXPORT_FORMAT,
            exported_at,
            name: ws.name.clone(),
            icon: ws.icon.clone(),
            accent: ws.accent.clone(),
            base_url: ws.base_url.clone(),
            settings: ws.settings.clone(),
        }
    }
}

/// `serde` helper letting a JSON `null` mean "clear this field" while an absent
/// key means "leave it alone".
mod double_option {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        Option::<T>::deserialize(deserializer).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_is_clamped() {
        let s = WorkspaceSettings {
            zoom: 99.0,
            ..Default::default()
        }
        .normalized();
        assert_eq!(s.zoom, 5.0);
    }

    #[test]
    fn blank_user_agent_becomes_none() {
        let s = WorkspaceSettings {
            user_agent: Some("   ".into()),
            ..Default::default()
        }
        .normalized();
        assert!(s.user_agent.is_none());
    }

    #[test]
    fn disabling_cookies_makes_profile_ephemeral() {
        let s = WorkspaceSettings {
            tab_mode: TabMode::Shared,
            cookies_enabled: false,
            ..Default::default()
        };
        assert!(s.is_ephemeral());
    }

    /// The default is the product's whole point: every tab is incognito, so
    /// two Odoo instances on different localhost ports can never collide on
    /// the `session_id` cookie.
    #[test]
    fn tabs_are_isolated_by_default() {
        let s = WorkspaceSettings::default();
        assert_eq!(s.tab_mode, TabMode::Isolated);
        assert!(s.is_ephemeral(), "isolated tabs must never persist");
    }

    /// Settings written before `tabMode` existed adopt the isolated default.
    #[test]
    fn old_settings_blobs_become_isolated() {
        let s: WorkspaceSettings = serde_json::from_str(r#"{"cacheEnabled":true}"#).unwrap();
        assert_eq!(s.tab_mode, TabMode::Isolated);
    }

    /// Settings written before `vimKeys` existed adopt it as on.
    #[test]
    fn old_settings_blobs_get_vim_keys() {
        let s: WorkspaceSettings = serde_json::from_str(r#"{"cacheEnabled":true}"#).unwrap();
        assert!(s.vim_keys);
    }

    #[test]
    fn shared_mode_with_storage_on_is_persistent() {
        let s = WorkspaceSettings {
            tab_mode: TabMode::Shared,
            ..Default::default()
        };
        assert!(!s.is_ephemeral());
    }

    #[test]
    fn patch_distinguishes_absent_from_null() {
        let absent: WorkspacePatch = serde_json::from_str(r#"{"name":"x"}"#).unwrap();
        assert_eq!(absent.accent, None);

        let cleared: WorkspacePatch = serde_json::from_str(r#"{"accent":null}"#).unwrap();
        assert_eq!(cleared.accent, Some(None));

        let set: WorkspacePatch = serde_json::from_str(r##"{"accent":"#ff0000"}"##).unwrap();
        assert_eq!(set.accent, Some(Some("#ff0000".into())));
    }

    #[test]
    fn export_omits_runtime_fields() {
        let ws = Workspace {
            id: "id".into(),
            name: "Work".into(),
            icon: "globe".into(),
            accent: None,
            base_url: "https://example.com".into(),
            profile_id: "secret-profile".into(),
            position: 0,
            settings: WorkspaceSettings::default(),
            created_at: 1,
            updated_at: 2,
        };
        let json = serde_json::to_value(WorkspaceExport::from_workspace(&ws, 5)).unwrap();
        assert!(json.get("profileId").is_none(), "profile must not be exported");
        assert!(json.get("id").is_none(), "id must not be exported");
        assert_eq!(json["format"], 1);
    }
}
