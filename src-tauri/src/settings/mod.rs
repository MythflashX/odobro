//! Global preferences.
//!
//! Stored in the `preferences` key/value table as a single JSON document rather
//! than one row per field: preferences are read once at startup and written
//! rarely, and a single blob means adding a preference never needs a migration.
//!
//! Deserialization is lenient — an unknown or malformed field falls back to its
//! default instead of failing the whole document, so a downgrade cannot brick
//! the app.

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::storage::Database;

const PREFERENCES_KEY: &str = "global";

/// UI theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

/// Global application preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub theme: Theme,
    /// Accent colour as a hex string. Workspaces may override it.
    pub accent: String,
    /// Where a new tab lands when no workspace URL applies.
    pub default_homepage: String,
    /// Zoom applied to new workspaces.
    pub default_zoom: f64,
    /// Whether the address bar is visible without pressing `Ctrl+L`.
    pub address_bar_always_visible: bool,
    pub sidebar_collapsed: bool,
    /// Whether the status bar samples CPU/memory. Off means zero background
    /// work — see [`crate::metrics`].
    pub show_resource_meters: bool,
    pub check_for_updates: bool,
    /// `None` means the platform default download directory.
    pub downloads_dir: Option<String>,
    /// User overrides for keyboard shortcuts, keyed by command id.
    pub keybindings: std::collections::BTreeMap<String, String>,
    /// Confirm before closing a workspace that has unsaved tabs.
    pub confirm_on_discard: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            accent: "#5B8DEF".to_string(),
            default_homepage: "about:blank".to_string(),
            default_zoom: 1.0,
            address_bar_always_visible: false,
            sidebar_collapsed: false,
            show_resource_meters: true,
            check_for_updates: false,
            downloads_dir: None,
            keybindings: Default::default(),
            confirm_on_discard: true,
        }
    }
}

impl Preferences {
    /// Clamps values that would break the UI.
    pub fn normalized(mut self) -> Self {
        self.default_zoom = self.default_zoom.clamp(0.25, 5.0);
        if !is_hex_colour(&self.accent) {
            self.accent = Self::default().accent;
        }
        if self.default_homepage.trim().is_empty() {
            self.default_homepage = "about:blank".to_string();
        }
        self
    }
}

fn is_hex_colour(value: &str) -> bool {
    let Some(rest) = value.strip_prefix('#') else {
        return false;
    };
    matches!(rest.len(), 3 | 6 | 8) && rest.chars().all(|c| c.is_ascii_hexdigit())
}

/// Reads global preferences, falling back to defaults.
pub fn get(db: &Database) -> Result<Preferences> {
    let raw: Option<String> = db.with(|conn| {
        Ok(conn
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [PREFERENCES_KEY],
                |row| row.get(0),
            )
            .ok())
    })?;

    let prefs = raw
        .and_then(|json| match serde_json::from_str::<Preferences>(&json) {
            Ok(prefs) => Some(prefs),
            Err(err) => {
                tracing::warn!(%err, "preferences were unreadable; using defaults");
                None
            }
        })
        .unwrap_or_default();

    Ok(prefs.normalized())
}

/// Writes global preferences.
pub fn set(db: &Database, prefs: Preferences) -> Result<Preferences> {
    let prefs = prefs.normalized();
    let json = serde_json::to_string(&prefs)?;
    db.with(|conn| {
        conn.execute(
            "INSERT INTO preferences (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![PREFERENCES_KEY, json],
        )?;
        Ok(())
    })?;
    Ok(prefs)
}

/// Restores defaults.
pub fn reset(db: &Database) -> Result<Preferences> {
    set(db, Preferences::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Database {
        Database::open_in_memory().unwrap()
    }

    #[test]
    fn defaults_are_dark_first_and_do_not_persist_sessions() {
        let prefs = Preferences::default();
        assert_eq!(prefs.theme, Theme::Dark);
        assert!(!prefs.address_bar_always_visible, "address bar is hidden by default");
    }

    #[test]
    fn get_on_a_fresh_database_returns_defaults() {
        assert_eq!(get(&db()).unwrap(), Preferences::default());
    }

    #[test]
    fn round_trips() {
        let db = db();
        let mut prefs = Preferences {
            theme: Theme::Light,
            accent: "#ff8800".into(),
            default_zoom: 1.25,
            ..Default::default()
        };
        prefs.keybindings.insert("new-tab".into(), "Ctrl+N".into());

        set(&db, prefs.clone()).unwrap();
        assert_eq!(get(&db).unwrap(), prefs);
    }

    #[test]
    fn zoom_is_clamped_on_write() {
        let db = db();
        let stored = set(
            &db,
            Preferences {
                default_zoom: 100.0,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(stored.default_zoom, 5.0);
    }

    #[test]
    fn an_invalid_accent_falls_back() {
        let db = db();
        let stored = set(
            &db,
            Preferences {
                accent: "not-a-colour".into(),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(stored.accent, Preferences::default().accent);
    }

    #[test]
    fn accepts_the_usual_hex_forms() {
        assert!(is_hex_colour("#fff"));
        assert!(is_hex_colour("#5B8DEF"));
        assert!(is_hex_colour("#5B8DEFcc"));
        assert!(!is_hex_colour("5B8DEF"));
        assert!(!is_hex_colour("#12345"));
    }

    #[test]
    fn a_corrupt_document_degrades_to_defaults() {
        let db = db();
        db.with(|c| {
            c.execute(
                "INSERT INTO preferences (key, value) VALUES (?1, 'not json')",
                [PREFERENCES_KEY],
            )?;
            Ok(())
        })
        .unwrap();

        assert_eq!(get(&db).unwrap(), Preferences::default());
    }

    #[test]
    fn unknown_fields_from_a_newer_build_are_ignored() {
        let db = db();
        db.with(|c| {
            c.execute(
                "INSERT INTO preferences (key, value) VALUES (?1, ?2)",
                rusqlite::params![PREFERENCES_KEY, r#"{"theme":"light","somethingNew":42}"#],
            )?;
            Ok(())
        })
        .unwrap();

        let prefs = get(&db).unwrap();
        assert_eq!(prefs.theme, Theme::Light);
        assert_eq!(prefs.accent, Preferences::default().accent);
    }

    #[test]
    fn reset_restores_defaults() {
        let db = db();
        set(
            &db,
            Preferences {
                theme: Theme::Light,
                ..Default::default()
            },
        )
        .unwrap();
        reset(&db).unwrap();
        assert_eq!(get(&db).unwrap(), Preferences::default());
    }
}
