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

/// Entries at the app-data root that belong to *us* and survive a wipe.
///
/// Everything here is configuration or is wiped by its own owner; anything
/// else found at the root is engine litter. See [`AppState::wipe_engine_litter`]
/// for why this is a keep-list.
const ROOT_KEEP: &[&str] = &[
    DATABASE_FILE,
    // SQLite's sidecars. Dropping these loses committed data: this app's own
    // WAL has gone months without a checkpoint, so it is not a spare copy.
    "workspaces.db-wal",
    "workspaces.db-shm",
    // Saved sessions are configuration the user asked for explicitly.
    "sessions",
    // The chrome's own theme preference, not page data.
    "localstorage",
    // Owned by `ProfileManager::wipe_all`, which runs just before this.
    "profiles",
];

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
        self.wipe_engine_litter();
        Ok(removed.len())
    }

    /// Removes everything the engine leaves at the app-data *root*.
    ///
    /// The chrome webview has no dedicated profile directory, so WebKit's
    /// default data manager writes its caches beside our database, and none of
    /// it is covered by the per-profile wipe.
    ///
    /// This is a keep-list rather than a list of things to delete, and that
    /// direction is the whole point. WebKit invents new storage between
    /// releases: 2.54 writes `hsts-storage.sqlite`, a plain *file*, which the
    /// previous directory-only delete-list missed entirely — it survived every
    /// wipe since July. Forgetting an entry on a delete-list means browsing
    /// data silently outliving a run, which is the one thing this app promises
    /// cannot happen. Forgetting one on a keep-list means the engine rebuilds
    /// a cache. Only the second failure is acceptable, so unknown entries are
    /// treated as litter.
    fn wipe_engine_litter(&self) {
        let entries = match std::fs::read_dir(&self.data_dir) {
            Ok(entries) => entries,
            Err(err) => {
                tracing::warn!(%err, "could not read app-data root to wipe engine litter");
                return;
            }
        };

        for entry in entries.flatten() {
            let name = entry.file_name();
            if ROOT_KEEP.contains(&name.to_string_lossy().as_ref()) {
                continue;
            }
            let path = entry.path();
            let removed = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if let Err(err) = removed {
                tracing::warn!(%err, path = %path.display(), "engine litter wipe failed");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wipe_removes_engine_litter_but_spares_chrome_storage() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("app-data");
        let state = AppState::new(&root).unwrap();

        for dir in ["WebKitCache/Version 17", "CacheStorage", "storage", "mediakeys"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::create_dir_all(root.join("localstorage")).unwrap();
        std::fs::write(root.join("localstorage/wb.theme"), b"dark").unwrap();

        state.wipe_profile_data().unwrap();

        assert!(!root.join("WebKitCache").exists());
        assert!(!root.join("CacheStorage").exists());
        assert!(!root.join("storage").exists());
        assert!(!root.join("mediakeys").exists());
        assert!(root.join("localstorage/wb.theme").exists());
    }

    /// Regression: the previous wipe matched a fixed list of directory names,
    /// so `hsts-storage.sqlite` — a file, written by WebKitGTK 2.54 — survived
    /// every wipe. Browsing state is not allowed to outlive a run.
    #[test]
    fn wipe_removes_engine_files_not_just_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("app-data");
        let state = AppState::new(&root).unwrap();

        std::fs::write(root.join("hsts-storage.sqlite"), b"hsts").unwrap();
        // Stand-in for whatever the next engine release decides to write.
        std::fs::write(root.join("some-future-engine.db"), b"x").unwrap();
        std::fs::create_dir_all(root.join("ServiceWorkers")).unwrap();

        state.wipe_profile_data().unwrap();

        assert!(!root.join("hsts-storage.sqlite").exists());
        assert!(!root.join("some-future-engine.db").exists());
        assert!(!root.join("ServiceWorkers").exists());
    }

    /// The flip side of a keep-list: it must never eat configuration. Losing
    /// `workspaces.db-wal` would lose committed workspaces, because this app's
    /// WAL routinely goes unchecked for months.
    #[test]
    fn wipe_never_touches_configuration() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("app-data");
        let state = AppState::new(&root).unwrap();

        std::fs::write(root.join("workspaces.db-wal"), b"wal").unwrap();
        std::fs::write(root.join("workspaces.db-shm"), b"shm").unwrap();
        std::fs::create_dir_all(root.join("sessions/ws-1")).unwrap();
        std::fs::write(root.join("sessions/ws-1/s.json"), b"{}").unwrap();

        state.wipe_profile_data().unwrap();

        assert!(root.join(DATABASE_FILE).exists());
        assert!(root.join("workspaces.db-wal").exists());
        assert!(root.join("workspaces.db-shm").exists());
        assert!(root.join("sessions/ws-1/s.json").exists());
    }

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
