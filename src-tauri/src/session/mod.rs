//! Explicit session save/load.
//!
//! # The product rule
//!
//! Workspace Browser **never** persists a session on its own. Closing a
//! workspace, switching away from it, or quitting the app discards its tabs.
//! A session exists only because the user pressed "Save Session".
//!
//! That rule is enforced structurally rather than by convention: there is no
//! autosave path in this module, nothing calls [`SessionStore::save`] except a
//! command originating from a user gesture, and tabs live in a non-persistent
//! registry ([`crate::tabs`]) that has no storage backend at all.
//!
//! Sessions are plain JSON files, one per session, so they can be committed to
//! a repo, diffed and shared. They contain URLs and scroll offsets — never
//! cookies, tokens or any other credential material.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::storage::now_ms;
use crate::tabs::{friendly_title, Tab};

/// Bump when the on-disk shape changes incompatibly.
pub const SESSION_FORMAT: u32 = 1;

const SESSIONS_DIR: &str = "sessions";

/// Window geometry captured alongside the tabs.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WindowState {
    pub width: f64,
    pub height: f64,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            width: 1280.0,
            height: 820.0,
            maximized: false,
        }
    }
}

/// One tab inside a saved session.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedTab {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
    /// Restored after the page's `load` event fires. Best-effort: a page whose
    /// content is shorter on reload simply lands at the bottom.
    #[serde(default)]
    pub scroll_y: f64,
}

/// A saved session document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSession {
    pub format: u32,
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(default)]
    pub window: WindowState,
    pub tabs: Vec<SavedTab>,
    /// Index into `tabs`, not a tab id — ids are regenerated on load.
    #[serde(default)]
    pub active_index: Option<usize>,
}

/// Listing entry — enough to render the session picker without reading every
/// file's tab array.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub tab_count: usize,
    /// First few hostnames, for a one-line preview.
    pub preview: Vec<String>,
}

impl From<&SavedSession> for SessionSummary {
    fn from(s: &SavedSession) -> Self {
        Self {
            id: s.id.clone(),
            workspace_id: s.workspace_id.clone(),
            name: s.name.clone(),
            created_at: s.created_at,
            updated_at: s.updated_at,
            tab_count: s.tabs.len(),
            preview: s
                .tabs
                .iter()
                .take(4)
                .map(|t| friendly_title(&t.url))
                .collect(),
        }
    }
}

impl SavedSession {
    /// Captures the live tabs of a workspace.
    pub fn capture(
        workspace_id: &str,
        name: &str,
        tabs: &[Tab],
        active_tab_id: Option<&str>,
        window: WindowState,
    ) -> Self {
        let now = now_ms();
        let active_index = active_tab_id.and_then(|id| tabs.iter().position(|t| t.id == id));

        Self {
            format: SESSION_FORMAT,
            id: Uuid::new_v4().to_string(),
            workspace_id: workspace_id.to_string(),
            name: name.to_string(),
            created_at: now,
            updated_at: now,
            window,
            tabs: tabs
                .iter()
                .map(|t| SavedTab {
                    url: t.url.clone(),
                    title: t.title.clone(),
                    pinned: t.pinned,
                    scroll_y: t.scroll_y,
                })
                .collect(),
            active_index,
        }
    }

    /// Rejects a document this build cannot read.
    fn validate(&self) -> Result<()> {
        if self.format > SESSION_FORMAT {
            return Err(Error::invalid(format!(
                "session was written by a newer version (format {}, this build reads {SESSION_FORMAT})",
                self.format
            )));
        }
        Ok(())
    }
}

/// Reads and writes session documents under the app data directory.
#[derive(Debug, Clone)]
pub struct SessionStore {
    root: PathBuf,
}

impl SessionStore {
    pub fn new(app_data_dir: impl Into<PathBuf>) -> Self {
        Self {
            root: app_data_dir.into().join(SESSIONS_DIR),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Directory holding a workspace's sessions.
    ///
    /// The workspace id is parsed as a UUID first so a crafted id cannot
    /// escape the sessions root.
    fn dir_for(&self, workspace_id: &str) -> Result<PathBuf> {
        let uuid = Uuid::parse_str(workspace_id)
            .map_err(|_| Error::invalid(format!("`{workspace_id}` is not a valid workspace id")))?;
        Ok(self.root.join(uuid.to_string()))
    }

    fn file_for(&self, workspace_id: &str, session_id: &str) -> Result<PathBuf> {
        let uuid = Uuid::parse_str(session_id)
            .map_err(|_| Error::invalid(format!("`{session_id}` is not a valid session id")))?;
        Ok(self.dir_for(workspace_id)?.join(format!("{uuid}.json")))
    }

    /// Every session belonging to a workspace, newest first.
    pub fn list(&self, workspace_id: &str) -> Result<Vec<SessionSummary>> {
        let dir = self.dir_for(workspace_id)?;
        if !dir.exists() {
            return Ok(Vec::new());
        }

        let mut sessions = Vec::new();
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            // A corrupt or hand-edited file must not hide the others.
            match read_document(&path) {
                Ok(session) => sessions.push(SessionSummary::from(&session)),
                Err(err) => tracing::warn!(?path, %err, "skipping unreadable session"),
            }
        }

        sessions.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
        Ok(sessions)
    }

    /// Writes a session, overwriting one with the same id.
    pub fn save(&self, session: &SavedSession) -> Result<SavedSession> {
        if session.name.trim().is_empty() {
            return Err(Error::invalid("session name cannot be empty"));
        }
        let path = self.file_for(&session.workspace_id, &session.id)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let mut stored = session.clone();
        stored.updated_at = now_ms();
        write_document(&path, &stored)?;
        Ok(stored)
    }

    /// Reads one session.
    pub fn load(&self, workspace_id: &str, session_id: &str) -> Result<SavedSession> {
        let path = self.file_for(workspace_id, session_id)?;
        if !path.exists() {
            return Err(Error::not_found("session", session_id));
        }
        read_document(&path)
    }

    /// Removes a session file.
    pub fn delete(&self, workspace_id: &str, session_id: &str) -> Result<()> {
        let path = self.file_for(workspace_id, session_id)?;
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    /// Writes a session to an arbitrary path chosen by the user.
    pub fn export_to(&self, session: &SavedSession, destination: &Path) -> Result<()> {
        write_document(destination, session)
    }

    /// Reads a session file from an arbitrary path and re-homes it onto
    /// `workspace_id` with a fresh id, so importing the same file twice yields
    /// two sessions rather than silently overwriting one.
    pub fn import_from(&self, source: &Path, workspace_id: &str) -> Result<SavedSession> {
        let mut session = read_document(source)?;
        session.id = Uuid::new_v4().to_string();
        session.workspace_id = workspace_id.to_string();
        session.created_at = now_ms();
        self.save(&session)
    }

    /// Deletes every session belonging to a workspace. Called when the
    /// workspace itself is deleted.
    pub fn purge_workspace(&self, workspace_id: &str) -> Result<()> {
        let dir = self.dir_for(workspace_id)?;
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}

fn read_document(path: &Path) -> Result<SavedSession> {
    let raw = std::fs::read_to_string(path)?;
    let session: SavedSession = serde_json::from_str(&raw)?;
    session.validate()?;
    Ok(session)
}

/// Writes atomically: a crash mid-write leaves the previous file intact rather
/// than a truncated one.
fn write_document(path: &Path, session: &SavedSession) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(session)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, json)?;
    std::fs::rename(&temp, path)?;
    Ok(())
}

/// Turns a saved session back into live tabs.
///
/// Tab ids are regenerated, so loading the same session twice produces two
/// independent sets of tabs.
pub fn to_tabs(session: &SavedSession) -> (Vec<Tab>, Option<String>) {
    let mut tabs = Vec::with_capacity(session.tabs.len());
    for (index, saved) in session.tabs.iter().enumerate() {
        let mut tab = Tab {
            id: Uuid::new_v4().to_string(),
            workspace_id: session.workspace_id.clone(),
            url: saved.url.clone(),
            title: if saved.title.trim().is_empty() {
                friendly_title(&saved.url)
            } else {
                saved.title.clone()
            },
            pinned: saved.pinned,
            position: index as i64,
            loading: true,
            can_go_back: false,
            can_go_forward: false,
            scroll_y: saved.scroll_y,
            error: None,
        };
        tab.position = index as i64;
        tabs.push(tab);
    }

    let active = session
        .active_index
        .and_then(|i| tabs.get(i))
        .or_else(|| tabs.first())
        .map(|t| t.id.clone());

    (tabs, active)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, SessionStore) {
        let tmp = tempfile::tempdir().unwrap();
        let store = SessionStore::new(tmp.path());
        (tmp, store)
    }

    fn tab(url: &str, scroll: f64) -> Tab {
        Tab {
            id: Uuid::new_v4().to_string(),
            workspace_id: "ws".into(),
            url: url.into(),
            title: friendly_title(url),
            pinned: false,
            position: 0,
            loading: false,
            can_go_back: false,
            can_go_forward: false,
            scroll_y: scroll,
            error: None,
        }
    }

    #[test]
    fn capture_records_urls_pinning_and_scroll() {
        let mut tabs = vec![tab("https://a.dev/", 120.0), tab("https://b.dev/", 0.0)];
        tabs[0].pinned = true;
        let active = tabs[1].id.clone();

        let session = SavedSession::capture("ws", "Morning", &tabs, Some(&active), WindowState::default());

        assert_eq!(session.tabs.len(), 2);
        assert!(session.tabs[0].pinned);
        assert_eq!(session.tabs[0].scroll_y, 120.0);
        assert_eq!(session.active_index, Some(1));
    }

    #[test]
    fn capture_of_an_unknown_active_tab_leaves_the_index_empty() {
        let tabs = vec![tab("https://a.dev/", 0.0)];
        let session = SavedSession::capture("ws", "S", &tabs, Some("other"), WindowState::default());
        assert_eq!(session.active_index, None);
    }

    #[test]
    fn save_and_load_round_trip() {
        let (_tmp, store) = store();
        let ws = Uuid::new_v4().to_string();
        let tabs = vec![tab("https://a.dev/", 40.0)];
        let session = SavedSession::capture(&ws, "Work", &tabs, None, WindowState::default());

        let saved = store.save(&session).unwrap();
        let loaded = store.load(&ws, &saved.id).unwrap();

        assert_eq!(loaded.name, "Work");
        assert_eq!(loaded.tabs[0].url, "https://a.dev/");
        assert_eq!(loaded.tabs[0].scroll_y, 40.0);
    }

    #[test]
    fn saved_documents_contain_no_credential_material() {
        let (_tmp, store) = store();
        let ws = Uuid::new_v4().to_string();
        let session = SavedSession::capture(&ws, "S", &[tab("https://a.dev/", 0.0)], None, WindowState::default());
        let saved = store.save(&session).unwrap();

        let raw = std::fs::read_to_string(store.file_for(&ws, &saved.id).unwrap()).unwrap();
        for forbidden in ["cookie", "token", "password", "profileId", "authorization"] {
            assert!(
                !raw.to_lowercase().contains(&forbidden.to_lowercase()),
                "session document leaked `{forbidden}`"
            );
        }
    }

    #[test]
    fn list_is_newest_first_and_skips_corrupt_files() {
        let (_tmp, store) = store();
        let ws = Uuid::new_v4().to_string();

        let mut first = SavedSession::capture(&ws, "First", &[tab("https://a.dev/", 0.0)], None, WindowState::default());
        first.updated_at = 100;
        store.save(&first).unwrap();

        let second = SavedSession::capture(&ws, "Second", &[], None, WindowState::default());
        store.save(&second).unwrap();

        std::fs::write(
            store.dir_for(&ws).unwrap().join("garbage.json"),
            "{ not json",
        )
        .unwrap();

        let listed = store.list(&ws).unwrap();
        assert_eq!(listed.len(), 2, "corrupt file must not hide valid sessions");
        assert_eq!(listed[0].name, "Second");
    }

    #[test]
    fn list_of_a_workspace_with_no_sessions_is_empty() {
        let (_tmp, store) = store();
        assert!(store.list(&Uuid::new_v4().to_string()).unwrap().is_empty());
    }

    #[test]
    fn sessions_are_scoped_per_workspace() {
        let (_tmp, store) = store();
        let a = Uuid::new_v4().to_string();
        let b = Uuid::new_v4().to_string();

        let session = SavedSession::capture(&a, "A", &[], None, WindowState::default());
        let saved = store.save(&session).unwrap();

        assert!(store.load(&b, &saved.id).is_err());
        assert!(store.list(&b).unwrap().is_empty());
    }

    #[test]
    fn ids_must_be_uuids() {
        let (_tmp, store) = store();
        assert!(store.list("../../etc").is_err());
        assert!(store
            .load(&Uuid::new_v4().to_string(), "../../../secret")
            .is_err());
    }

    #[test]
    fn blank_names_are_rejected() {
        let (_tmp, store) = store();
        let ws = Uuid::new_v4().to_string();
        let mut session = SavedSession::capture(&ws, "  ", &[], None, WindowState::default());
        session.name = "   ".into();
        assert_eq!(store.save(&session).unwrap_err().kind(), "invalid");
    }

    #[test]
    fn delete_removes_the_file_and_is_idempotent() {
        let (_tmp, store) = store();
        let ws = Uuid::new_v4().to_string();
        let saved = store
            .save(&SavedSession::capture(&ws, "S", &[], None, WindowState::default()))
            .unwrap();

        store.delete(&ws, &saved.id).unwrap();
        store.delete(&ws, &saved.id).unwrap();
        assert!(store.load(&ws, &saved.id).is_err());
    }

    #[test]
    fn import_rehomes_onto_a_new_workspace_with_a_new_id() {
        let (tmp, store) = store();
        let source_ws = Uuid::new_v4().to_string();
        let target_ws = Uuid::new_v4().to_string();

        let original = store
            .save(&SavedSession::capture(
                &source_ws,
                "Shared",
                &[tab("https://a.dev/", 0.0)],
                None,
                WindowState::default(),
            ))
            .unwrap();

        let export_path = tmp.path().join("shared.json");
        store.export_to(&original, &export_path).unwrap();

        let imported = store.import_from(&export_path, &target_ws).unwrap();
        assert_ne!(imported.id, original.id);
        assert_eq!(imported.workspace_id, target_ws);
        assert_eq!(imported.tabs[0].url, "https://a.dev/");

        // Importing twice yields two sessions rather than overwriting.
        store.import_from(&export_path, &target_ws).unwrap();
        assert_eq!(store.list(&target_ws).unwrap().len(), 2);
    }

    #[test]
    fn a_newer_format_is_refused_rather_than_misread() {
        let (tmp, store) = store();
        let path = tmp.path().join("future.json");
        std::fs::write(
            &path,
            r#"{"format":99,"id":"x","workspaceId":"y","name":"n","createdAt":0,"updatedAt":0,"tabs":[]}"#,
        )
        .unwrap();

        let err = store
            .import_from(&path, &Uuid::new_v4().to_string())
            .unwrap_err();
        assert_eq!(err.kind(), "invalid");
    }

    #[test]
    fn to_tabs_regenerates_ids_and_picks_the_active_tab() {
        let session = SavedSession {
            format: SESSION_FORMAT,
            id: "s".into(),
            workspace_id: "ws".into(),
            name: "n".into(),
            created_at: 0,
            updated_at: 0,
            window: WindowState::default(),
            tabs: vec![
                SavedTab { url: "https://a.dev/".into(), title: "A".into(), pinned: true, scroll_y: 10.0 },
                SavedTab { url: "https://b.dev/".into(), title: String::new(), pinned: false, scroll_y: 0.0 },
            ],
            active_index: Some(1),
        };

        let (tabs, active) = to_tabs(&session);
        assert_eq!(tabs.len(), 2);
        assert!(tabs[0].pinned);
        assert_eq!(tabs[0].scroll_y, 10.0);
        assert_eq!(tabs[1].title, "b.dev", "blank titles fall back to the host");
        assert_eq!(active.as_ref(), Some(&tabs[1].id));

        let (again, _) = to_tabs(&session);
        assert_ne!(tabs[0].id, again[0].id, "ids must be regenerated");
    }

    #[test]
    fn to_tabs_of_an_empty_session_has_no_active_tab() {
        let session = SavedSession::capture("ws", "n", &[], None, WindowState::default());
        let (tabs, active) = to_tabs(&session);
        assert!(tabs.is_empty());
        assert_eq!(active, None);
    }

    #[test]
    fn purging_a_workspace_removes_its_sessions() {
        let (_tmp, store) = store();
        let ws = Uuid::new_v4().to_string();
        store
            .save(&SavedSession::capture(&ws, "S", &[], None, WindowState::default()))
            .unwrap();

        store.purge_workspace(&ws).unwrap();
        assert!(store.list(&ws).unwrap().is_empty());
    }

    #[test]
    fn writes_leave_no_temp_file_behind() {
        let (_tmp, store) = store();
        let ws = Uuid::new_v4().to_string();
        store
            .save(&SavedSession::capture(&ws, "S", &[], None, WindowState::default()))
            .unwrap();

        let leftovers: Vec<_> = std::fs::read_dir(store.dir_for(&ws).unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }
}
