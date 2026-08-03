//! Isolated browser profiles.
//!
//! # How isolation is actually achieved
//!
//! There is no portable "profile" concept in the platform webviews, so this
//! module maps one workspace profile onto whichever primitive the platform
//! provides:
//!
//! | Platform | Primitive | Isolates |
//! |---|---|---|
//! | Linux (WebKitGTK) | `WebviewBuilder::data_directory` → a dedicated `WebKitWebsiteDataManager` with its own base data/cache dirs and cookie file | cookies, cache, localStorage, IndexedDB, service workers |
//! | Windows (WebView2) | `WebviewBuilder::data_directory` → a distinct `CoreWebView2Environment` user-data folder | same |
//! | macOS 14+ / iOS 17+ (WKWebView) | `WebviewBuilder::data_store_identifier` → a distinct `WKWebsiteDataStore` | same |
//! | macOS < 14 | *not available* — falls back to a non-persistent (incognito) store | in-memory only; nothing is shared, but nothing survives a restart |
//!
//! Both primitives are **fixed at webview construction time**. Changing a
//! workspace's profile therefore means tearing its webviews down and building
//! new ones, which is exactly what [`crate::webview`] does on reset.
//!
//! The macOS fallback is a real limitation, not something this module papers
//! over: [`ProfileHandle::persistence`] reports it so the UI can say so in the
//! status bar rather than silently losing a login on restart.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{Error, Result};

/// Subdirectory of the app data dir that holds every profile.
const PROFILES_DIR: &str = "profiles";

/// How durable a profile's storage is on the current platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Persistence {
    /// Backed by a dedicated on-disk directory or data store. Survives restart.
    Persistent,
    /// The workspace asked for it (cache or cookies disabled).
    EphemeralByChoice,
    /// The platform cannot give us a named persistent store (macOS < 14).
    EphemeralByPlatform,
}

impl Persistence {
    pub fn is_persistent(self) -> bool {
        matches!(self, Persistence::Persistent)
    }
}

/// A resolved profile, ready to be handed to a webview builder.
#[derive(Debug, Clone)]
pub struct ProfileHandle {
    pub id: Uuid,
    /// Where this profile's browser data lives. Present on every platform (we
    /// always create it) but only *used* by Linux and Windows.
    pub dir: PathBuf,
    pub persistence: Persistence,
}

impl ProfileHandle {
    /// The 16 raw bytes of the profile UUID, used as the macOS
    /// `WKWebsiteDataStore` identifier.
    ///
    /// Reusing the UUID means the macOS data store and the Linux/Windows
    /// directory name are derived from the same value, so a profile has one
    /// identity across platforms.
    pub fn data_store_identifier(&self) -> [u8; 16] {
        *self.id.as_bytes()
    }
}

/// Rolled-up disk usage for a profile, shown in workspace settings.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStats {
    pub profile_id: String,
    pub path: String,
    pub exists: bool,
    pub bytes_on_disk: u64,
    pub persistence: Persistence,
}

/// Owns the profiles root directory and resolves profile ids to paths.
#[derive(Debug, Clone)]
pub struct ProfileManager {
    root: PathBuf,
}

impl ProfileManager {
    /// `app_data_dir` is the platform app-data directory; profiles are created
    /// under `<app_data_dir>/profiles`.
    pub fn new(app_data_dir: impl Into<PathBuf>) -> Self {
        Self {
            root: app_data_dir.into().join(PROFILES_DIR),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Parses a profile id and returns its directory without touching disk.
    fn path_for(&self, profile_id: &str) -> Result<(Uuid, PathBuf)> {
        let uuid = Uuid::parse_str(profile_id)
            .map_err(|_| Error::invalid(format!("`{profile_id}` is not a valid profile id")))?;
        // The directory name comes from a parsed UUID, never from raw user
        // input, so it cannot contain separators or `..`.
        Ok((uuid, self.root.join(uuid.to_string())))
    }

    /// Resolves a profile, creating its directory if needed.
    ///
    /// `ephemeral` reflects the workspace's cache/cookie settings.
    pub fn ensure(&self, profile_id: &str, ephemeral: bool) -> Result<ProfileHandle> {
        let (id, dir) = self.path_for(profile_id)?;
        std::fs::create_dir_all(&dir)?;

        let persistence = if ephemeral {
            Persistence::EphemeralByChoice
        } else if platform_supports_persistent_profiles() {
            Persistence::Persistent
        } else {
            Persistence::EphemeralByPlatform
        };

        Ok(ProfileHandle {
            id,
            dir,
            persistence,
        })
    }

    /// Resolves a profile without creating anything on disk.
    pub fn resolve(&self, profile_id: &str, ephemeral: bool) -> Result<ProfileHandle> {
        let (id, dir) = self.path_for(profile_id)?;
        let persistence = if ephemeral {
            Persistence::EphemeralByChoice
        } else if platform_supports_persistent_profiles() {
            Persistence::Persistent
        } else {
            Persistence::EphemeralByPlatform
        };
        Ok(ProfileHandle {
            id,
            dir,
            persistence,
        })
    }

    /// Deletes everything a profile has written.
    ///
    /// Note the ordering contract for callers: the webviews using this profile
    /// must be closed *first*. WebKitGTK and WebView2 both hold open handles
    /// into the directory and will happily rewrite files we just deleted.
    pub fn purge(&self, profile_id: &str) -> Result<()> {
        let (_, dir) = self.path_for(profile_id)?;
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }

    /// Disk usage and existence for a profile.
    pub fn stats(&self, profile_id: &str, ephemeral: bool) -> Result<ProfileStats> {
        let handle = self.resolve(profile_id, ephemeral)?;
        Ok(ProfileStats {
            profile_id: profile_id.to_string(),
            path: handle.dir.display().to_string(),
            exists: handle.dir.exists(),
            bytes_on_disk: dir_size(&handle.dir),
            persistence: handle.persistence,
        })
    }

    /// Removes profile directories that no workspace references any more.
    ///
    /// Called once at startup. Orphans accumulate from resets and from crashes
    /// between "delete workspace row" and "purge directory".
    pub fn collect_orphans(&self, live_profile_ids: &[String]) -> Result<Vec<String>> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }

        let mut removed = Vec::new();
        for entry in std::fs::read_dir(&self.root)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if live_profile_ids.iter().any(|id| id == &name) {
                continue;
            }
            // Only touch directories that look like profiles we created.
            if Uuid::parse_str(&name).is_err() {
                continue;
            }
            std::fs::remove_dir_all(entry.path())?;
            removed.push(name);
        }
        Ok(removed)
    }

    /// Deletes every profile directory, live or not.
    ///
    /// Backs the wipe-on-close policy: browsing data never outlives the app
    /// process. Configuration (workspaces, saved sessions, preferences) lives
    /// in the SQLite database, not here, and is untouched.
    pub fn wipe_all(&self) -> Result<Vec<String>> {
        self.collect_orphans(&[])
    }
}

/// Whether the platform can give a webview a *named, persistent* isolated store.
///
/// macOS gained `WKWebsiteDataStore(forIdentifier:)` in 14.0. Below that, wry
/// has no way to point WKWebView at a private store, so isolation is achieved
/// with a non-persistent store instead.
pub fn platform_supports_persistent_profiles() -> bool {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        true
    }
    #[cfg(target_os = "macos")]
    {
        macos::at_least_sonoma()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        false
    }
}

#[cfg(target_os = "macos")]
mod macos {
    /// `WKWebsiteDataStore(forIdentifier:)` requires macOS 14 (Sonoma).
    pub fn at_least_sonoma() -> bool {
        // `sw_vers` is stable, cheap and avoids an objc dependency just to read
        // one version number at startup.
        std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .and_then(|s| s.trim().split('.').next().map(str::to_string))
            .and_then(|major| major.parse::<u32>().ok())
            .map(|major| major >= 14)
            .unwrap_or(false)
    }
}

/// Recursively sums file sizes, ignoring anything unreadable.
///
/// Best-effort by design: this feeds a status readout, and a permission error
/// on one cache file should not fail the whole call.
fn dir_size(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    entries
        .filter_map(|e| e.ok())
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => dir_size(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> (tempfile::TempDir, ProfileManager) {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = ProfileManager::new(tmp.path());
        (tmp, mgr)
    }

    #[test]
    fn ensure_creates_a_directory_named_after_the_uuid() {
        let (_tmp, mgr) = manager();
        let id = Uuid::new_v4().to_string();
        let handle = mgr.ensure(&id, false).unwrap();

        assert!(handle.dir.is_dir());
        assert_eq!(handle.dir.file_name().unwrap().to_string_lossy(), id);
    }

    #[test]
    fn distinct_profiles_get_distinct_directories() {
        let (_tmp, mgr) = manager();
        let a = mgr.ensure(&Uuid::new_v4().to_string(), false).unwrap();
        let b = mgr.ensure(&Uuid::new_v4().to_string(), false).unwrap();
        assert_ne!(a.dir, b.dir);
        assert_ne!(a.data_store_identifier(), b.data_store_identifier());
    }

    #[test]
    fn data_store_identifier_is_stable_for_a_profile() {
        let (_tmp, mgr) = manager();
        let id = Uuid::new_v4().to_string();
        let first = mgr.ensure(&id, false).unwrap();
        let second = mgr.ensure(&id, false).unwrap();
        assert_eq!(first.data_store_identifier(), second.data_store_identifier());
    }

    #[test]
    fn rejects_ids_that_are_not_uuids() {
        let (_tmp, mgr) = manager();
        // Path traversal must not be reachable through a profile id.
        for bad in ["../../etc", "not-a-uuid", "", "a/b"] {
            assert!(mgr.ensure(bad, false).is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn purge_removes_everything_under_the_profile() {
        let (_tmp, mgr) = manager();
        let id = Uuid::new_v4().to_string();
        let handle = mgr.ensure(&id, false).unwrap();
        std::fs::create_dir_all(handle.dir.join("IndexedDB/https_example.com")).unwrap();
        std::fs::write(handle.dir.join("cookies.db"), b"session=abc").unwrap();

        mgr.purge(&id).unwrap();
        assert!(!handle.dir.exists());
    }

    #[test]
    fn purge_is_a_no_op_for_a_profile_that_was_never_created() {
        let (_tmp, mgr) = manager();
        mgr.purge(&Uuid::new_v4().to_string()).unwrap();
    }

    #[test]
    fn stats_report_disk_usage() {
        let (_tmp, mgr) = manager();
        let id = Uuid::new_v4().to_string();
        let handle = mgr.ensure(&id, false).unwrap();
        std::fs::create_dir_all(handle.dir.join("Cache")).unwrap();
        std::fs::write(handle.dir.join("Cache/blob"), vec![0u8; 2048]).unwrap();

        let stats = mgr.stats(&id, false).unwrap();
        assert!(stats.exists);
        assert!(stats.bytes_on_disk >= 2048);
    }

    #[test]
    fn ephemeral_setting_is_reflected_in_persistence() {
        let (_tmp, mgr) = manager();
        let id = Uuid::new_v4().to_string();
        assert_eq!(
            mgr.ensure(&id, true).unwrap().persistence,
            Persistence::EphemeralByChoice
        );
    }

    #[test]
    fn orphan_collection_keeps_live_profiles() {
        let (_tmp, mgr) = manager();
        let live = Uuid::new_v4().to_string();
        let dead = Uuid::new_v4().to_string();
        mgr.ensure(&live, false).unwrap();
        mgr.ensure(&dead, false).unwrap();

        // A directory that we did not create must be left alone.
        std::fs::create_dir_all(mgr.root().join("not-ours")).unwrap();

        let removed = mgr.collect_orphans(std::slice::from_ref(&live)).unwrap();
        assert_eq!(removed, vec![dead.clone()]);
        assert!(mgr.root().join(&live).exists());
        assert!(!mgr.root().join(&dead).exists());
        assert!(mgr.root().join("not-ours").exists());
    }

    #[test]
    fn wipe_all_removes_every_profile_but_nothing_else() {
        let (_tmp, mgr) = manager();
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();
        mgr.ensure(&a, false).unwrap();
        mgr.ensure(&b, false).unwrap();
        std::fs::create_dir_all(mgr.root().join("not-ours")).unwrap();

        let removed = mgr.wipe_all().unwrap();
        assert_eq!(removed.len(), 2);
        assert!(!mgr.root().join(&a).exists());
        assert!(!mgr.root().join(&b).exists());
        assert!(mgr.root().join("not-ours").exists());
    }

    #[test]
    fn orphan_collection_handles_a_missing_root() {
        let tmp = tempfile::tempdir().unwrap();
        let mgr = ProfileManager::new(tmp.path().join("never-created"));
        assert!(mgr.collect_orphans(&[]).unwrap().is_empty());
    }
}
