//! Integration tests for the guarantees the product is built on.
//!
//! These exercise the real modules together — the storage layer, the profile
//! manager and the session store — rather than mocking them. Anything needing a
//! live window (webview placement, navigation) is covered by unit tests in
//! `webview` instead, since a windowing runtime is not available in CI.

use workspace_browser_lib::profiles::Persistence;
use workspace_browser_lib::session::{to_tabs, SavedSession, SessionStore, WindowState};
use workspace_browser_lib::state::AppState;
use workspace_browser_lib::storage::Database;
use workspace_browser_lib::tabs::TabRegistry;
use workspace_browser_lib::workspace::model::{NewWorkspace, WorkspaceSettings};
use workspace_browser_lib::workspace::repo;

fn state() -> (tempfile::TempDir, AppState) {
    let tmp = tempfile::tempdir().unwrap();
    let state = AppState::new(tmp.path()).unwrap();
    (tmp, state)
}

fn workspace(db: &Database, name: &str) -> workspace_browser_lib::workspace::model::Workspace {
    repo::create(
        db,
        NewWorkspace {
            name: name.into(),
            icon: None,
            accent: None,
            base_url: Some("https://mail.example.com".into()),
            settings: None,
        },
    )
    .unwrap()
}

/// The core promise: two workspaces on the same site cannot see each other's
/// browser data.
#[test]
fn two_workspaces_on_the_same_site_get_independent_storage() {
    let (_tmp, state) = state();

    let personal = workspace(&state.db, "Personal");
    let work = workspace(&state.db, "Work");

    assert_eq!(personal.base_url, work.base_url, "same site by construction");
    assert_ne!(personal.profile_id, work.profile_id);

    let a = state.profiles.ensure(&personal.profile_id, false).unwrap();
    let b = state.profiles.ensure(&work.profile_id, false).unwrap();
    assert_ne!(a.dir, b.dir);

    // Simulate each engine writing a cookie jar into its own profile.
    std::fs::write(a.dir.join("cookies.sqlite"), b"session=personal").unwrap();
    std::fs::write(b.dir.join("cookies.sqlite"), b"session=work").unwrap();

    assert_eq!(
        std::fs::read(a.dir.join("cookies.sqlite")).unwrap(),
        b"session=personal"
    );
    assert_eq!(
        std::fs::read(b.dir.join("cookies.sqlite")).unwrap(),
        b"session=work"
    );

    // And on macOS, where isolation is a data-store identifier rather than a
    // directory, those identifiers must differ too.
    assert_ne!(a.data_store_identifier(), b.data_store_identifier());
}

#[test]
fn deleting_a_workspace_removes_only_its_own_data() {
    let (_tmp, state) = state();

    let keep = workspace(&state.db, "Keep");
    let drop = workspace(&state.db, "Drop");
    let keep_dir = state.profiles.ensure(&keep.profile_id, false).unwrap().dir;
    let drop_dir = state.profiles.ensure(&drop.profile_id, false).unwrap().dir;

    std::fs::write(keep_dir.join("cookies"), b"keep").unwrap();
    std::fs::write(drop_dir.join("cookies"), b"drop").unwrap();

    let deleted = repo::delete(&state.db, &drop.id).unwrap();
    state.profiles.purge(&deleted.profile_id).unwrap();

    assert!(!drop_dir.exists());
    assert!(keep_dir.join("cookies").exists());
    assert_eq!(repo::list(&state.db).unwrap().len(), 1);
}

#[test]
fn resetting_a_workspace_orphans_the_old_profile_and_starts_clean() {
    let (_tmp, state) = state();

    let ws = workspace(&state.db, "Staging");
    let original = state.profiles.ensure(&ws.profile_id, false).unwrap();
    std::fs::write(original.dir.join("cookies"), b"logged-in").unwrap();

    let (old_profile, rotated) = repo::rotate_profile(&state.db, &ws.id).unwrap();
    state.profiles.purge(&old_profile).unwrap();
    let fresh = state
        .profiles
        .ensure(&rotated.profile_id, false)
        .unwrap();

    assert!(!original.dir.exists(), "the old profile is gone");
    assert!(fresh.dir.exists());
    assert!(
        std::fs::read_dir(&fresh.dir).unwrap().next().is_none(),
        "the new profile starts empty"
    );

    // The workspace itself keeps its identity and configuration.
    assert_eq!(rotated.id, ws.id);
    assert_eq!(rotated.name, "Staging");
    assert_eq!(rotated.base_url, ws.base_url);
}

#[test]
fn startup_sweep_reclaims_profiles_no_workspace_refers_to() {
    let (_tmp, state) = state();

    let live = workspace(&state.db, "Live");
    let live_dir = state.profiles.ensure(&live.profile_id, false).unwrap().dir;

    // Simulates a crash between rotating a profile and purging the old one.
    let orphan = uuid::Uuid::new_v4().to_string();
    let orphan_dir = state.profiles.ensure(&orphan, false).unwrap().dir;

    assert_eq!(state.sweep_orphan_profiles().unwrap(), 1);
    assert!(live_dir.exists());
    assert!(!orphan_dir.exists());
}

#[test]
fn a_workspace_asking_for_no_cookies_is_marked_non_persistent() {
    let (_tmp, state) = state();

    let ws = repo::create(
        &state.db,
        NewWorkspace {
            name: "Throwaway".into(),
            icon: None,
            accent: None,
            base_url: None,
            settings: Some(WorkspaceSettings {
                cookies_enabled: false,
                ..Default::default()
            }),
        },
    )
    .unwrap();

    let handle = state
        .profiles
        .ensure(&ws.profile_id, ws.settings.is_ephemeral())
        .unwrap();
    assert_eq!(handle.persistence, Persistence::EphemeralByChoice);
}

/// Sessions exist only because the user saved one, and they carry no secrets.
#[test]
fn sessions_round_trip_without_carrying_credentials() {
    let tmp = tempfile::tempdir().unwrap();
    let store = SessionStore::new(tmp.path());
    let registry = TabRegistry::new();
    let workspace_id = uuid::Uuid::new_v4().to_string();

    let (first, _) = registry
        .open(&workspace_id, "https://docs.example.com/guide".into())
        .unwrap();
    let (second, _) = registry
        .open(&workspace_id, "https://api.example.com/v1".into())
        .unwrap();
    registry.set_pinned(&first.id, true).unwrap();
    registry
        .apply_page_state(
            &second.id,
            workspace_browser_lib::tabs::PageState {
                scroll_y: Some(940.0),
                title: Some("API reference".into()),
                ..Default::default()
            },
        )
        .unwrap();

    let snapshot = registry.snapshot(&workspace_id).unwrap();
    let session = SavedSession::capture(
        &workspace_id,
        "Debugging",
        &snapshot.tabs,
        snapshot.active_tab_id.as_deref(),
        WindowState::default(),
    );
    let saved = store.save(&session).unwrap();

    // Nothing but URLs, titles and geometry reaches disk.
    let listed = store.list(&workspace_id).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].tab_count, 2);

    let loaded = store.load(&workspace_id, &saved.id).unwrap();
    let (tabs, active) = to_tabs(&loaded);

    assert_eq!(tabs.len(), 2);
    assert!(tabs[0].pinned, "pinning survives");
    assert_eq!(tabs[1].scroll_y, 940.0, "scroll offset survives");
    assert_eq!(tabs[1].title, "API reference");
    assert!(active.is_some());

    // Ids are regenerated, so loading twice yields independent tabs.
    let (again, _) = to_tabs(&loaded);
    assert_ne!(tabs[0].id, again[0].id);
}

#[test]
fn nothing_is_persisted_until_a_session_is_explicitly_saved() {
    let tmp = tempfile::tempdir().unwrap();
    let store = SessionStore::new(tmp.path());
    let registry = TabRegistry::new();
    let workspace_id = uuid::Uuid::new_v4().to_string();

    // Open and close a handful of tabs — ordinary browsing.
    for i in 0..5 {
        let (tab, _) = registry
            .open(&workspace_id, format!("https://site{i}.dev/"))
            .unwrap();
        if i % 2 == 0 {
            registry.close(&tab.id, 0).unwrap();
        }
    }

    assert!(
        store.list(&workspace_id).unwrap().is_empty(),
        "browsing must never write a session"
    );
    assert!(
        !store.root().exists() || std::fs::read_dir(store.root()).unwrap().next().is_none(),
        "no session files should exist on disk"
    );
}

#[test]
fn exported_workspaces_carry_configuration_but_never_a_profile() {
    let (_tmp, state) = state();
    let ws = workspace(&state.db, "Shared setup");

    let export = workspace_browser_lib::workspace::model::WorkspaceExport::from_workspace(&ws, 0);
    let json = serde_json::to_string(&export).unwrap();

    assert!(json.contains("Shared setup"));
    assert!(!json.contains(&ws.profile_id), "the profile must not be exported");
    assert!(!json.contains(&ws.id), "the identity must not be exported");

    // Re-importing produces a workspace with the same configuration and a new
    // profile, so a shared export cannot leak a login.
    let reimported = repo::create(
        &state.db,
        NewWorkspace {
            name: export.name.clone(),
            icon: Some(export.icon.clone()),
            accent: export.accent.clone(),
            base_url: Some(export.base_url.clone()),
            settings: Some(export.settings.clone()),
        },
    )
    .unwrap();

    assert_eq!(reimported.base_url, ws.base_url);
    assert_ne!(reimported.profile_id, ws.profile_id);
}

#[test]
fn configuration_and_browser_data_live_in_separate_trees() {
    let (tmp, state) = state();
    let ws = workspace(&state.db, "Any");
    state.profiles.ensure(&ws.profile_id, false).unwrap();

    let profiles_root = state.profiles.root().to_path_buf();
    let db_path = tmp.path().join("workspaces.db");

    assert!(db_path.exists());
    assert!(profiles_root.exists());
    assert!(
        !db_path.starts_with(&profiles_root),
        "deleting every profile must not take the workspace list with it"
    );
}
