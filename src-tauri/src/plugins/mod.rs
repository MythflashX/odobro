//! Plugin contribution registry.
//!
//! # Design
//!
//! The core never imports a plugin. Plugins declare *contributions* in a
//! manifest; the core reads manifests, stores enablement, and hands the merged
//! contribution set to the frontend, which renders them into the slots it
//! already owns. Adding a toolbar button therefore touches no core file.
//!
//! Contribution points, mirroring the UI surfaces that exist:
//!
//! | Point | Rendered into |
//! |---|---|
//! | `commands` | command palette, and the target of every other contribution |
//! | `toolbarItems` | the toolbar, right of the built-in actions |
//! | `contextMenuItems` | tab and workspace context menus |
//! | `sidebarPanels` | the left rail, below the workspace list |
//! | `statusItems` | the status bar |
//! | `keybindings` | the shortcut layer |
//!
//! Every contribution ultimately invokes a **command id**, so a plugin defines
//! behaviour once and surfaces it in as many places as it likes.
//!
//! # Execution model
//!
//! This module is the registry half, and it is complete: manifests are parsed,
//! validated, namespaced and persisted. The *host* half — actually running
//! plugin code — is deliberately not implemented here. The intended shape is a
//! sandboxed webview per plugin communicating over the same IPC bridge that
//! content webviews use, which is why `PluginManifest::entry` records an entry
//! point that nothing loads yet. Commands whose id is not claimed by a loaded
//! host are reported as inert rather than silently doing nothing.

use std::collections::HashMap;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::storage::{now_ms, Database};

/// Where a toolbar or status contribution wants to sit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Placement {
    #[default]
    Primary,
    Secondary,
    Overflow,
}

/// A command a plugin exposes. Everything else references one of these by id.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandContribution {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    /// A boolean expression over UI context keys (`hasActiveTab`,
    /// `contentVisible`, …) evaluated by the frontend.
    #[serde(default)]
    pub when: Option<String>,
}

/// A button in the toolbar.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolbarContribution {
    pub command: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub tooltip: Option<String>,
    #[serde(default)]
    pub placement: Placement,
    #[serde(default)]
    pub when: Option<String>,
}

/// Which context menu a plugin wants to extend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MenuTarget {
    Tab,
    Workspace,
    Page,
}

/// An entry in a context menu.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextMenuContribution {
    pub command: String,
    pub target: MenuTarget,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub when: Option<String>,
}

/// A panel docked into the sidebar.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SidebarPanelContribution {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// Relative path inside the plugin bundle rendered in the panel.
    pub entry: String,
}

/// A segment in the status bar.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusItemContribution {
    pub id: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub placement: Placement,
    #[serde(default)]
    pub tooltip: Option<String>,
}

/// A keyboard shortcut bound to a command.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeybindingContribution {
    pub command: String,
    /// Accelerator in the app's own notation, e.g. `Ctrl+Shift+P`.
    pub key: String,
    #[serde(default)]
    pub when: Option<String>,
}

/// Everything a plugin contributes.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Contributions {
    pub commands: Vec<CommandContribution>,
    pub toolbar_items: Vec<ToolbarContribution>,
    pub context_menu_items: Vec<ContextMenuContribution>,
    pub sidebar_panels: Vec<SidebarPanelContribution>,
    pub status_items: Vec<StatusItemContribution>,
    pub keybindings: Vec<KeybindingContribution>,
}

impl Contributions {
    fn is_empty(&self) -> bool {
        self.commands.is_empty()
            && self.toolbar_items.is_empty()
            && self.context_menu_items.is_empty()
            && self.sidebar_panels.is_empty()
            && self.status_items.is_empty()
            && self.keybindings.is_empty()
    }
}

/// A plugin manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    /// Reverse-DNS-ish identifier, used to namespace every contribution.
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    /// Entry point loaded by the (not yet implemented) plugin host.
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub contributes: Contributions,
}

/// A plugin plus its runtime state.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRecord {
    pub manifest: PluginManifest,
    pub enabled: bool,
    pub installed_at: i64,
    /// False until a plugin host can execute the manifest's entry point.
    /// Contributions still render, but the UI marks them inert rather than
    /// pretending they work.
    pub executable: bool,
}

/// Valid id: lowercase alphanumerics, dots and dashes. Keeps namespacing
/// unambiguous and prevents an id from colliding with a core command.
fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

/// Core command ids that a plugin may not shadow.
const RESERVED_PREFIXES: &[&str] = &["core.", "workspace.", "tab.", "session.", "nav."];

impl PluginManifest {
    /// Validates and namespaces a manifest.
    ///
    /// Every command id is rewritten to `<plugin-id>.<command-id>` unless it is
    /// already prefixed, and every reference is rewritten to match, so two
    /// plugins can both define a command called `refresh` without colliding.
    pub fn normalized(mut self) -> Result<Self> {
        if !is_valid_id(&self.id) {
            return Err(Error::invalid(format!(
                "plugin id `{}` must be lowercase alphanumerics, dots or dashes",
                self.id
            )));
        }
        if RESERVED_PREFIXES.iter().any(|p| self.id.starts_with(p)) {
            return Err(Error::invalid(format!(
                "plugin id `{}` uses a reserved prefix",
                self.id
            )));
        }
        if self.name.trim().is_empty() {
            return Err(Error::invalid("plugin name cannot be empty"));
        }

        let namespace = format!("{}.", self.id);
        let qualify = |id: &str| -> String {
            if id.starts_with(&namespace) {
                id.to_string()
            } else {
                format!("{namespace}{id}")
            }
        };

        let declared: Vec<String> = self
            .contributes
            .commands
            .iter()
            .map(|c| qualify(&c.id))
            .collect();

        for command in &mut self.contributes.commands {
            command.id = qualify(&command.id);
        }
        for item in &mut self.contributes.toolbar_items {
            item.command = qualify(&item.command);
        }
        for item in &mut self.contributes.context_menu_items {
            item.command = qualify(&item.command);
        }
        for item in &mut self.contributes.status_items {
            item.id = qualify(&item.id);
            if let Some(command) = &item.command {
                item.command = Some(qualify(command));
            }
        }
        for panel in &mut self.contributes.sidebar_panels {
            panel.id = qualify(&panel.id);
        }
        for binding in &mut self.contributes.keybindings {
            binding.command = qualify(&binding.command);
        }

        // A contribution pointing at a command the plugin never declared would
        // render a dead button, so reject the manifest instead.
        let mut referenced: Vec<&String> = Vec::new();
        referenced.extend(self.contributes.toolbar_items.iter().map(|i| &i.command));
        referenced.extend(self.contributes.context_menu_items.iter().map(|i| &i.command));
        referenced.extend(self.contributes.keybindings.iter().map(|i| &i.command));
        referenced.extend(self.contributes.status_items.iter().filter_map(|i| i.command.as_ref()));

        for command in referenced {
            if !declared.contains(command) {
                return Err(Error::invalid(format!(
                    "`{command}` is contributed but never declared in `commands`"
                )));
            }
        }

        Ok(self)
    }
}

/// In-memory view of installed plugins, backed by the `plugins` table.
#[derive(Debug, Default)]
pub struct PluginRegistry {
    records: RwLock<HashMap<String, PluginRecord>>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads persisted plugins from the database.
    pub fn load(&self, db: &Database) -> Result<()> {
        let rows: Vec<(String, bool, String, i64)> = db.with(|conn| {
            let mut stmt = conn.prepare("SELECT id, enabled, manifest, installed_at FROM plugins")?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)? != 0,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;

        let mut map = self.records.write()?;
        map.clear();
        for (id, enabled, manifest_json, installed_at) in rows {
            match serde_json::from_str::<PluginManifest>(&manifest_json) {
                Ok(manifest) => {
                    map.insert(
                        id,
                        PluginRecord {
                            manifest,
                            enabled,
                            installed_at,
                            executable: false,
                        },
                    );
                }
                Err(err) => tracing::warn!(%id, %err, "ignoring plugin with unreadable manifest"),
            }
        }
        Ok(())
    }

    /// Installs or upgrades a plugin.
    pub fn install(&self, db: &Database, manifest: PluginManifest) -> Result<PluginRecord> {
        let manifest = manifest.normalized()?;
        let installed_at = now_ms();
        let json = serde_json::to_string(&manifest)?;

        db.with(|conn| {
            conn.execute(
                "INSERT INTO plugins (id, enabled, manifest, installed_at) VALUES (?1, 1, ?2, ?3)
                 ON CONFLICT(id) DO UPDATE SET manifest = excluded.manifest",
                rusqlite::params![manifest.id, json, installed_at],
            )?;
            Ok(())
        })?;

        let record = PluginRecord {
            manifest,
            enabled: true,
            installed_at,
            executable: false,
        };
        self.records
            .write()?
            .insert(record.manifest.id.clone(), record.clone());
        Ok(record)
    }

    /// Enables or disables a plugin.
    pub fn set_enabled(&self, db: &Database, id: &str, enabled: bool) -> Result<PluginRecord> {
        let changed = db.with(|conn| {
            Ok(conn.execute(
                "UPDATE plugins SET enabled = ?2 WHERE id = ?1",
                rusqlite::params![id, i64::from(enabled)],
            )?)
        })?;
        if changed == 0 {
            return Err(Error::not_found("plugin", id));
        }

        let mut map = self.records.write()?;
        let record = map
            .get_mut(id)
            .ok_or_else(|| Error::not_found("plugin", id))?;
        record.enabled = enabled;
        Ok(record.clone())
    }

    /// Every installed plugin, enabled or not.
    pub fn list(&self) -> Result<Vec<PluginRecord>> {
        let map = self.records.read()?;
        let mut records: Vec<_> = map.values().cloned().collect();
        records.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
        Ok(records)
    }

    /// The merged contributions of every **enabled** plugin, which is what the
    /// frontend renders.
    pub fn contributions(&self) -> Result<Contributions> {
        let map = self.records.read()?;
        let mut merged = Contributions::default();

        let mut enabled: Vec<_> = map.values().filter(|r| r.enabled).collect();
        // Deterministic order so the toolbar does not shuffle between launches.
        enabled.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));

        for record in enabled {
            let c = &record.manifest.contributes;
            merged.commands.extend(c.commands.iter().cloned());
            merged.toolbar_items.extend(c.toolbar_items.iter().cloned());
            merged
                .context_menu_items
                .extend(c.context_menu_items.iter().cloned());
            merged
                .sidebar_panels
                .extend(c.sidebar_panels.iter().cloned());
            merged.status_items.extend(c.status_items.iter().cloned());
            merged.keybindings.extend(c.keybindings.iter().cloned());
        }

        Ok(merged)
    }

    /// True when no enabled plugin contributes anything — lets the UI skip
    /// rendering plugin slots entirely.
    pub fn is_empty(&self) -> Result<bool> {
        Ok(self.contributions()?.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str) -> PluginManifest {
        PluginManifest {
            id: id.into(),
            name: "Test".into(),
            version: "1.0.0".into(),
            description: None,
            author: None,
            entry: Some("index.js".into()),
            contributes: Contributions {
                commands: vec![CommandContribution {
                    id: "refresh".into(),
                    title: "Refresh".into(),
                    category: None,
                    icon: None,
                    when: None,
                }],
                toolbar_items: vec![ToolbarContribution {
                    command: "refresh".into(),
                    icon: Some("rotate".into()),
                    tooltip: None,
                    placement: Placement::Primary,
                    when: None,
                }],
                ..Default::default()
            },
        }
    }

    #[test]
    fn contributions_are_namespaced_by_plugin_id() {
        let m = manifest("acme.tools").normalized().unwrap();
        assert_eq!(m.contributes.commands[0].id, "acme.tools.refresh");
        assert_eq!(m.contributes.toolbar_items[0].command, "acme.tools.refresh");
    }

    #[test]
    fn namespacing_is_idempotent() {
        let m = manifest("acme.tools").normalized().unwrap();
        let again = m.clone().normalized().unwrap();
        assert_eq!(again.contributes.commands[0].id, "acme.tools.refresh");
    }

    #[test]
    fn two_plugins_can_declare_the_same_command_name() {
        let a = manifest("alpha").normalized().unwrap();
        let b = manifest("beta").normalized().unwrap();
        assert_ne!(a.contributes.commands[0].id, b.contributes.commands[0].id);
    }

    #[test]
    fn a_contribution_pointing_at_an_undeclared_command_is_rejected() {
        let mut m = manifest("acme");
        m.contributes.toolbar_items[0].command = "does-not-exist".into();
        assert_eq!(m.normalized().unwrap_err().kind(), "invalid");
    }

    #[test]
    fn reserved_prefixes_are_refused() {
        for id in ["core.thing", "tab.extra", "workspace.x"] {
            let mut m = manifest("ok");
            m.id = id.into();
            assert!(m.normalized().is_err(), "accepted reserved id {id}");
        }
    }

    #[test]
    fn malformed_ids_are_refused() {
        for id in ["", "Has Caps", "with space", "sym!bol"] {
            let mut m = manifest("ok");
            m.id = id.into();
            assert!(m.normalized().is_err(), "accepted malformed id {id:?}");
        }
    }

    #[test]
    fn install_persists_and_lists() {
        let db = Database::open_in_memory().unwrap();
        let registry = PluginRegistry::new();
        registry.install(&db, manifest("acme")).unwrap();

        assert_eq!(registry.list().unwrap().len(), 1);

        // A fresh registry reading the same database sees it.
        let reloaded = PluginRegistry::new();
        reloaded.load(&db).unwrap();
        assert_eq!(reloaded.list().unwrap()[0].manifest.id, "acme");
    }

    #[test]
    fn disabled_plugins_contribute_nothing() {
        let db = Database::open_in_memory().unwrap();
        let registry = PluginRegistry::new();
        registry.install(&db, manifest("acme")).unwrap();
        assert_eq!(registry.contributions().unwrap().toolbar_items.len(), 1);

        registry.set_enabled(&db, "acme", false).unwrap();
        assert!(registry.contributions().unwrap().toolbar_items.is_empty());
        assert!(registry.is_empty().unwrap());

        // …but they are still listed, so the user can turn them back on.
        assert_eq!(registry.list().unwrap().len(), 1);
    }

    #[test]
    fn enabling_an_unknown_plugin_is_not_found() {
        let db = Database::open_in_memory().unwrap();
        let registry = PluginRegistry::new();
        assert_eq!(
            registry.set_enabled(&db, "ghost", true).unwrap_err().kind(),
            "not_found"
        );
    }

    #[test]
    fn merged_contributions_are_deterministically_ordered() {
        let db = Database::open_in_memory().unwrap();
        let registry = PluginRegistry::new();
        registry.install(&db, manifest("zeta")).unwrap();
        registry.install(&db, manifest("alpha")).unwrap();

        let first = registry.contributions().unwrap();
        let second = registry.contributions().unwrap();
        let ids: Vec<_> = first.commands.iter().map(|c| c.id.clone()).collect();

        assert_eq!(ids, vec!["alpha.refresh", "zeta.refresh"]);
        assert_eq!(
            ids,
            second.commands.iter().map(|c| c.id.clone()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_plugin_with_no_contributions_is_valid() {
        let m = PluginManifest {
            id: "empty".into(),
            name: "Empty".into(),
            version: "0.1.0".into(),
            description: None,
            author: None,
            entry: None,
            contributes: Contributions::default(),
        };
        assert!(m.normalized().is_ok());
    }

    #[test]
    fn records_are_marked_inert_until_a_host_exists() {
        let db = Database::open_in_memory().unwrap();
        let registry = PluginRegistry::new();
        let record = registry.install(&db, manifest("acme")).unwrap();
        assert!(
            !record.executable,
            "no plugin host is implemented yet — the UI must not imply otherwise"
        );
    }
}
