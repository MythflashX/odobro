//! Shared application state.
//!
//! There is no global mutable state in this crate: everything lives in one
//! `AppState` handed to Tauri's managed-state container, and command handlers
//! receive it by reference. Interior mutability is confined to the individual
//! components, each of which picks the narrowest lock it can (`AtomicBool` for
//! a flag, `RwLock` for read-heavy maps, `Mutex` only for the SQLite handle).

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::error::Result;
use crate::metrics::MetricsCollector;
use crate::plugins::PluginRegistry;
use crate::profiles::ProfileManager;
use crate::session::SessionStore;
use crate::storage::Database;
use crate::tabs::TabRegistry;
use crate::webview::WebviewHost;

/// Filename of the metadata database inside the app data directory.
const DATABASE_FILE: &str = "workspaces.db";

/// Everything the backend needs, assembled once at startup.
pub struct AppState {
    pub db: Arc<Database>,
    pub profiles: ProfileManager,
    pub sessions: SessionStore,
    pub tabs: Arc<TabRegistry>,
    pub webviews: Arc<WebviewHost>,
    pub plugins: Arc<PluginRegistry>,
    pub metrics: Arc<MetricsCollector>,
    /// Workspace currently shown. `None` before the first activation.
    active_workspace: RwLock<Option<String>>,
    data_dir: PathBuf,
}

impl AppState {
    /// Builds state rooted at the platform app-data directory.
    ///
    /// Configuration (`workspaces.db`, `sessions/`) and browser data
    /// (`profiles/`) are siblings but never interleaved, so a user can delete
    /// every profile without losing their workspace setup — the "Reset
    /// workspace" guarantee, at the filesystem level.
    pub fn new(data_dir: impl AsRef<Path>) -> Result<Self> {
        let data_dir = data_dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&data_dir)?;

        let db = Arc::new(Database::open(data_dir.join(DATABASE_FILE))?);
        let plugins = Arc::new(PluginRegistry::new());
        plugins.load(&db)?;

        Ok(Self {
            db,
            profiles: ProfileManager::new(&data_dir),
            sessions: SessionStore::new(&data_dir),
            tabs: Arc::new(TabRegistry::new()),
            webviews: Arc::new(WebviewHost::new()),
            plugins,
            metrics: Arc::new(MetricsCollector::new()),
            active_workspace: RwLock::new(None),
            data_dir,
        })
    }

    /// Root of everything this app writes.
    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    /// The workspace currently displayed.
    pub fn active_workspace(&self) -> Option<String> {
        self.active_workspace
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Records the displayed workspace, returning the previous one.
    pub fn set_active_workspace(&self, id: Option<String>) -> Result<Option<String>> {
        let mut guard = self.active_workspace.write()?;
        Ok(std::mem::replace(&mut *guard, id))
    }

    /// Deletes every profile directory no workspace refers to.
    ///
    /// Runs at startup: orphans accumulate from "Reset workspace" and from a
    /// crash between deleting a workspace row and removing its directory.
    pub fn sweep_orphan_profiles(&self) -> Result<usize> {
        let live: Vec<String> = crate::workspace::repo::list(&self.db)?
            .into_iter()
            .map(|w| w.profile_id)
            .collect();
        let removed = self.profiles.collect_orphans(&live)?;
        if !removed.is_empty() {
            tracing::info!(count = removed.len(), "removed orphaned profiles");
        }
        Ok(removed.len())
    }

    /// Deletes every profile directory: browsing data never outlives a run.
    ///
    /// Called at startup — which covers crashes and anything the engine
    /// flushed to disk after the exit-time wipe — and again when the app
    /// exits, so data does not sit on disk between runs.
    pub fn wipe_profile_data(&self) -> Result<usize> {
        let removed = self.profiles.wipe_all()?;
        if !removed.is_empty() {
            tracing::info!(count = removed.len(), "wiped all profile data");
        }
        Ok(removed.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_creates_the_data_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("nested/app-data");
        let state = AppState::new(&root).unwrap();

        assert!(root.is_dir());
        assert!(root.join(DATABASE_FILE).exists());
        assert_eq!(state.data_dir(), root);
    }

    #[test]
    fn active_workspace_starts_empty_and_returns_the_previous_value() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::new(tmp.path()).unwrap();

        assert_eq!(state.active_workspace(), None);
        assert_eq!(state.set_active_workspace(Some("a".into())).unwrap(), None);
        assert_eq!(
            state.set_active_workspace(Some("b".into())).unwrap(),
            Some("a".into())
        );
        assert_eq!(state.active_workspace(), Some("b".into()));
    }

    #[test]
    fn profiles_and_configuration_are_separate_trees() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::new(tmp.path()).unwrap();

        assert!(state.profiles.root().starts_with(state.data_dir()));
        assert!(state.sessions.root().starts_with(state.data_dir()));
        assert_ne!(state.profiles.root(), state.sessions.root());
    }

    #[test]
    fn sweep_removes_profiles_with_no_workspace() {
        let tmp = tempfile::tempdir().unwrap();
        let state = AppState::new(tmp.path()).unwrap();

        let kept = crate::workspace::repo::create(
            &state.db,
            crate::workspace::model::NewWorkspace {
                name: "Keep".into(),
                icon: None,
                accent: None,
                base_url: None,
                settings: None,
            },
        )
        .unwrap();
        state.profiles.ensure(&kept.profile_id, false).unwrap();

        let orphan = uuid::Uuid::new_v4().to_string();
        state.profiles.ensure(&orphan, false).unwrap();

        assert_eq!(state.sweep_orphan_profiles().unwrap(), 1);
        assert!(state.profiles.root().join(&kept.profile_id).exists());
        assert!(!state.profiles.root().join(&orphan).exists());
    }
}
