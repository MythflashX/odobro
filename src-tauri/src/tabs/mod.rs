//! Tab model and the in-memory registry.
//!
//! Tabs are **runtime state**. Nothing here is written to SQLite, because the
//! product rule is that a session is only persisted when the user explicitly
//! saves one (see [`crate::session`]). Closing the app throws tabs away by
//! design; that is the feature, not an omission.

use std::collections::HashMap;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{Error, Result};

/// How many closed tabs are remembered per workspace for `Ctrl+Shift+T`.
const RESTORE_STACK_LIMIT: usize = 25;

/// The URL of the start page.
///
/// A tab at this URL owns **no native webview** — the chrome renders the start
/// page in the content hole instead ([`crate::webview::WebviewHost::attach`]
/// refuses to build one). The webview is created on the tab's first navigation
/// to a real page.
pub const BLANK_URL: &str = "about:blank";

/// A single tab within a workspace.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tab {
    pub id: String,
    pub workspace_id: String,
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub position: i64,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Last reported vertical scroll offset, captured for session saving.
    pub scroll_y: f64,
    /// Set when the page failed to load, so the UI can show an inline error
    /// instead of a blank webview.
    pub error: Option<String>,
}

impl Tab {
    fn new(workspace_id: &str, url: String, position: i64) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            workspace_id: workspace_id.to_string(),
            title: friendly_title(&url),
            url,
            pinned: false,
            position,
            loading: true,
            can_go_back: false,
            can_go_forward: false,
            scroll_y: 0.0,
            error: None,
        }
    }
}

/// A tab that was closed and can be restored.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedTab {
    pub url: String,
    pub title: String,
    pub pinned: bool,
    pub position: i64,
    pub closed_at: i64,
}

/// Per-workspace tab state.
#[derive(Debug, Default)]
struct WorkspaceTabs {
    tabs: Vec<Tab>,
    active: Option<String>,
    closed: Vec<ClosedTab>,
}

/// Snapshot handed to the frontend after any mutation.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TabsSnapshot {
    pub workspace_id: String,
    pub tabs: Vec<Tab>,
    pub active_tab_id: Option<String>,
    pub closed_count: usize,
}

/// Thread-safe registry of every workspace's tabs.
///
/// A `RwLock` rather than a `Mutex`: reads (rendering the tab strip, resolving
/// a shortcut target) vastly outnumber writes.
#[derive(Debug, Default)]
pub struct TabRegistry {
    inner: RwLock<HashMap<String, WorkspaceTabs>>,
}

impl TabRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    fn snapshot_of(workspace_id: &str, state: &WorkspaceTabs) -> TabsSnapshot {
        TabsSnapshot {
            workspace_id: workspace_id.to_string(),
            tabs: state.tabs.clone(),
            active_tab_id: state.active.clone(),
            closed_count: state.closed.len(),
        }
    }

    /// Current tabs for a workspace. Empty (not an error) if it has none.
    pub fn snapshot(&self, workspace_id: &str) -> Result<TabsSnapshot> {
        let map = self.inner.read()?;
        Ok(match map.get(workspace_id) {
            Some(state) => Self::snapshot_of(workspace_id, state),
            None => TabsSnapshot {
                workspace_id: workspace_id.to_string(),
                tabs: Vec::new(),
                active_tab_id: None,
                closed_count: 0,
            },
        })
    }

    /// Looks up one tab across all workspaces.
    pub fn get(&self, tab_id: &str) -> Result<Tab> {
        let map = self.inner.read()?;
        map.values()
            .flat_map(|s| s.tabs.iter())
            .find(|t| t.id == tab_id)
            .cloned()
            .ok_or_else(|| Error::not_found("tab", tab_id))
    }

    /// The active tab of a workspace, if any.
    pub fn active(&self, workspace_id: &str) -> Result<Option<Tab>> {
        let map = self.inner.read()?;
        Ok(map.get(workspace_id).and_then(|state| {
            let id = state.active.as_ref()?;
            state.tabs.iter().find(|t| &t.id == id).cloned()
        }))
    }

    /// Opens a tab and makes it active. Returns the new tab plus a snapshot.
    pub fn open(&self, workspace_id: &str, url: String) -> Result<(Tab, TabsSnapshot)> {
        let mut map = self.inner.write()?;
        let state = map.entry(workspace_id.to_string()).or_default();

        let position = state.tabs.len() as i64;
        let tab = Tab::new(workspace_id, url, position);
        state.tabs.push(tab.clone());
        state.active = Some(tab.id.clone());
        renumber(&mut state.tabs);

        Ok((tab, Self::snapshot_of(workspace_id, state)))
    }

    /// Opens a tab next to `source_id` carrying its pinned flag — the semantics
    /// of "duplicate tab".
    pub fn duplicate(&self, tab_id: &str) -> Result<(Tab, TabsSnapshot)> {
        let mut map = self.inner.write()?;
        let (workspace_id, state) = find_owner_mut(&mut map, tab_id)?;

        let source = state
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .cloned()
            .ok_or_else(|| Error::not_found("tab", tab_id))?;

        let index = state.tabs.iter().position(|t| t.id == tab_id).unwrap_or(0);
        let mut copy = Tab::new(&workspace_id, source.url.clone(), 0);
        copy.title = source.title.clone();
        copy.pinned = source.pinned;

        state.tabs.insert(index + 1, copy.clone());
        state.active = Some(copy.id.clone());
        renumber(&mut state.tabs);

        Ok((copy, Self::snapshot_of(&workspace_id, state)))
    }

    /// Closes a tab, pushing it onto the restore stack.
    ///
    /// Returns the snapshot and the tab that should be focused next. Focus
    /// moves to the right neighbour, falling back to the left — the behaviour
    /// every tabbed editor uses.
    pub fn close(&self, tab_id: &str, closed_at: i64) -> Result<(TabsSnapshot, Option<String>)> {
        let mut map = self.inner.write()?;
        let (workspace_id, state) = find_owner_mut(&mut map, tab_id)?;

        let index = state
            .tabs
            .iter()
            .position(|t| t.id == tab_id)
            .ok_or_else(|| Error::not_found("tab", tab_id))?;

        let removed = state.tabs.remove(index);
        state.closed.push(ClosedTab {
            url: removed.url,
            title: removed.title,
            pinned: removed.pinned,
            position: removed.position,
            closed_at,
        });
        if state.closed.len() > RESTORE_STACK_LIMIT {
            state.closed.remove(0);
        }
        renumber(&mut state.tabs);

        let next_active = if state.active.as_deref() == Some(tab_id) {
            state
                .tabs
                .get(index)
                .or_else(|| index.checked_sub(1).and_then(|i| state.tabs.get(i)))
                .map(|t| t.id.clone())
        } else {
            state.active.clone()
        };
        state.active = next_active.clone();

        Ok((Self::snapshot_of(&workspace_id, state), next_active))
    }

    /// Pops the most recently closed tab back into the strip.
    pub fn restore_closed(&self, workspace_id: &str) -> Result<Option<(Tab, TabsSnapshot)>> {
        let mut map = self.inner.write()?;
        let state = map.entry(workspace_id.to_string()).or_default();

        let Some(closed) = state.closed.pop() else {
            return Ok(None);
        };

        let mut tab = Tab::new(workspace_id, closed.url, closed.position);
        tab.title = closed.title;
        tab.pinned = closed.pinned;

        let index = (closed.position as usize).min(state.tabs.len());
        state.tabs.insert(index, tab.clone());
        state.active = Some(tab.id.clone());
        renumber(&mut state.tabs);

        Ok(Some((tab, Self::snapshot_of(workspace_id, state))))
    }

    /// Marks a tab active. Errors if it does not exist.
    pub fn activate(&self, tab_id: &str) -> Result<TabsSnapshot> {
        let mut map = self.inner.write()?;
        let (workspace_id, state) = find_owner_mut(&mut map, tab_id)?;
        state.active = Some(tab_id.to_string());
        Ok(Self::snapshot_of(&workspace_id, state))
    }

    /// Pins or unpins a tab.
    ///
    /// Pinned tabs are held at the front of the strip, so this reorders too.
    pub fn set_pinned(&self, tab_id: &str, pinned: bool) -> Result<TabsSnapshot> {
        let mut map = self.inner.write()?;
        let (workspace_id, state) = find_owner_mut(&mut map, tab_id)?;

        let index = state
            .tabs
            .iter()
            .position(|t| t.id == tab_id)
            .ok_or_else(|| Error::not_found("tab", tab_id))?;
        state.tabs[index].pinned = pinned;

        let mut tab = state.tabs.remove(index);
        let insert_at = if pinned {
            state.tabs.iter().take_while(|t| t.pinned).count()
        } else {
            state.tabs.iter().take_while(|t| t.pinned).count()
        };
        tab.pinned = pinned;
        state.tabs.insert(insert_at, tab);
        renumber(&mut state.tabs);

        Ok(Self::snapshot_of(&workspace_id, state))
    }

    /// Applies an explicit drag-to-reorder result.
    ///
    /// Pinned tabs are re-hoisted afterwards so a drag cannot interleave pinned
    /// and unpinned tabs.
    pub fn reorder(&self, workspace_id: &str, ordered_ids: &[String]) -> Result<TabsSnapshot> {
        let mut map = self.inner.write()?;
        let state = map
            .get_mut(workspace_id)
            .ok_or_else(|| Error::not_found("workspace", workspace_id))?;

        if ordered_ids.len() != state.tabs.len() {
            return Err(Error::invalid(
                "reorder must list every tab in the workspace exactly once",
            ));
        }

        let mut reordered = Vec::with_capacity(state.tabs.len());
        for id in ordered_ids {
            let tab = state
                .tabs
                .iter()
                .find(|t| &t.id == id)
                .cloned()
                .ok_or_else(|| Error::not_found("tab", id))?;
            reordered.push(tab);
        }

        // Stable partition keeps the user's intended relative order within each
        // group while enforcing "pinned first".
        let (mut pinned, unpinned): (Vec<_>, Vec<_>) = reordered.into_iter().partition(|t| t.pinned);
        pinned.extend(unpinned);
        state.tabs = pinned;
        renumber(&mut state.tabs);

        Ok(Self::snapshot_of(workspace_id, state))
    }

    /// Records a navigation or page-state report coming from a content webview.
    pub fn apply_page_state(&self, tab_id: &str, update: PageState) -> Result<TabsSnapshot> {
        let mut map = self.inner.write()?;
        let (workspace_id, state) = find_owner_mut(&mut map, tab_id)?;

        let tab = state
            .tabs
            .iter_mut()
            .find(|t| t.id == tab_id)
            .ok_or_else(|| Error::not_found("tab", tab_id))?;

        if let Some(url) = update.url {
            tab.url = url;
        }
        if let Some(title) = update.title {
            tab.title = if title.trim().is_empty() {
                friendly_title(&tab.url)
            } else {
                title
            };
        }
        if let Some(loading) = update.loading {
            tab.loading = loading;
        }
        if let Some(back) = update.can_go_back {
            tab.can_go_back = back;
        }
        if let Some(forward) = update.can_go_forward {
            tab.can_go_forward = forward;
        }
        if let Some(scroll) = update.scroll_y {
            tab.scroll_y = scroll;
        }
        if update.error.is_some() {
            tab.error = update.error;
        }

        Ok(Self::snapshot_of(&workspace_id, state))
    }

    /// Points a tab at a new URL, resetting per-page state.
    pub fn set_url(&self, tab_id: &str, url: String) -> Result<TabsSnapshot> {
        let mut map = self.inner.write()?;
        let (workspace_id, state) = find_owner_mut(&mut map, tab_id)?;
        let tab = state
            .tabs
            .iter_mut()
            .find(|t| t.id == tab_id)
            .ok_or_else(|| Error::not_found("tab", tab_id))?;

        tab.title = friendly_title(&url);
        tab.url = url;
        // A start-page tab has no webview, so no load event will ever arrive
        // to clear these — they must be reset here, not left to the engine.
        let blank = tab.url == BLANK_URL;
        tab.loading = !blank;
        if blank {
            tab.can_go_back = false;
            tab.can_go_forward = false;
        }
        tab.scroll_y = 0.0;
        tab.error = None;

        Ok(Self::snapshot_of(&workspace_id, state))
    }

    /// Drops every tab of a workspace, returning their ids so the caller can
    /// tear the matching webviews down.
    pub fn clear_workspace(&self, workspace_id: &str) -> Result<Vec<String>> {
        let mut map = self.inner.write()?;
        let Some(state) = map.remove(workspace_id) else {
            return Ok(Vec::new());
        };
        Ok(state.tabs.into_iter().map(|t| t.id).collect())
    }

    /// Replaces a workspace's tabs wholesale — used when loading a session.
    pub fn replace(&self, workspace_id: &str, tabs: Vec<Tab>, active: Option<String>) -> Result<TabsSnapshot> {
        let mut map = self.inner.write()?;
        let state = map.entry(workspace_id.to_string()).or_default();
        state.tabs = tabs;
        renumber(&mut state.tabs);
        state.active = active.filter(|id| state.tabs.iter().any(|t| &t.id == id));
        if state.active.is_none() {
            state.active = state.tabs.first().map(|t| t.id.clone());
        }
        Ok(Self::snapshot_of(workspace_id, state))
    }

    /// Index of the active tab, used to resolve next/previous-tab shortcuts.
    pub fn cycle(&self, workspace_id: &str, delta: i64) -> Result<Option<String>> {
        let map = self.inner.read()?;
        let Some(state) = map.get(workspace_id) else {
            return Ok(None);
        };
        if state.tabs.is_empty() {
            return Ok(None);
        }

        let current = state
            .active
            .as_ref()
            .and_then(|id| state.tabs.iter().position(|t| &t.id == id))
            .unwrap_or(0) as i64;

        let len = state.tabs.len() as i64;
        // `rem_euclid` gives wraparound in both directions, so Ctrl+Shift+Tab
        // from the first tab lands on the last.
        let next = (current + delta).rem_euclid(len) as usize;
        Ok(state.tabs.get(next).map(|t| t.id.clone()))
    }
}

/// Partial page-state report. Every field is optional because the content
/// bridge sends only what changed.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageState {
    pub url: Option<String>,
    pub title: Option<String>,
    pub loading: Option<bool>,
    pub can_go_back: Option<bool>,
    pub can_go_forward: Option<bool>,
    pub scroll_y: Option<f64>,
    pub error: Option<String>,
}

fn find_owner_mut<'a>(
    map: &'a mut HashMap<String, WorkspaceTabs>,
    tab_id: &str,
) -> Result<(String, &'a mut WorkspaceTabs)> {
    let workspace_id = map
        .iter()
        .find(|(_, state)| state.tabs.iter().any(|t| t.id == tab_id))
        .map(|(id, _)| id.clone())
        .ok_or_else(|| Error::not_found("tab", tab_id))?;

    let state = map.get_mut(&workspace_id).expect("workspace just located");
    Ok((workspace_id, state))
}

fn renumber(tabs: &mut [Tab]) {
    for (index, tab) in tabs.iter_mut().enumerate() {
        tab.position = index as i64;
    }
}

/// Placeholder title shown before the page reports its own.
///
/// The host is far more useful than the raw URL in a compact tab.
pub fn friendly_title(url: &str) -> String {
    if url == BLANK_URL {
        return "New tab".to_string();
    }
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_string()))
        .unwrap_or_else(|| url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WS: &str = "ws-1";

    fn registry_with(count: usize) -> (TabRegistry, Vec<String>) {
        let reg = TabRegistry::new();
        let ids = (0..count)
            .map(|i| reg.open(WS, format!("https://site{i}.dev/")).unwrap().0.id)
            .collect();
        (reg, ids)
    }

    #[test]
    fn opening_a_tab_makes_it_active() {
        let (reg, ids) = registry_with(2);
        let snap = reg.snapshot(WS).unwrap();
        assert_eq!(snap.tabs.len(), 2);
        assert_eq!(snap.active_tab_id.as_ref(), Some(&ids[1]));
    }

    #[test]
    fn unknown_workspace_snapshots_empty_rather_than_erroring() {
        let reg = TabRegistry::new();
        let snap = reg.snapshot("nope").unwrap();
        assert!(snap.tabs.is_empty());
        assert_eq!(snap.active_tab_id, None);
    }

    #[test]
    fn closing_active_tab_focuses_the_right_neighbour() {
        let (reg, ids) = registry_with(3);
        reg.activate(&ids[1]).unwrap();

        let (_, next) = reg.close(&ids[1], 0).unwrap();
        assert_eq!(next.as_ref(), Some(&ids[2]));
    }

    #[test]
    fn closing_the_last_tab_falls_back_to_the_left() {
        let (reg, ids) = registry_with(3);
        reg.activate(&ids[2]).unwrap();

        let (_, next) = reg.close(&ids[2], 0).unwrap();
        assert_eq!(next.as_ref(), Some(&ids[1]));
    }

    #[test]
    fn closing_an_inactive_tab_leaves_focus_alone() {
        let (reg, ids) = registry_with(3);
        reg.activate(&ids[0]).unwrap();

        let (_, next) = reg.close(&ids[2], 0).unwrap();
        assert_eq!(next.as_ref(), Some(&ids[0]));
    }

    #[test]
    fn closing_the_only_tab_leaves_nothing_active() {
        let (reg, ids) = registry_with(1);
        let (snap, next) = reg.close(&ids[0], 0).unwrap();
        assert!(snap.tabs.is_empty());
        assert_eq!(next, None);
    }

    #[test]
    fn restore_returns_the_most_recently_closed_tab() {
        let (reg, ids) = registry_with(3);
        reg.close(&ids[0], 1).unwrap();
        reg.close(&ids[2], 2).unwrap();

        let (restored, _) = reg.restore_closed(WS).unwrap().unwrap();
        assert_eq!(restored.url, "https://site2.dev/");

        let (restored, _) = reg.restore_closed(WS).unwrap().unwrap();
        assert_eq!(restored.url, "https://site0.dev/");

        assert!(reg.restore_closed(WS).unwrap().is_none());
    }

    #[test]
    fn restore_stack_is_bounded() {
        let reg = TabRegistry::new();
        for i in 0..(RESTORE_STACK_LIMIT + 10) {
            let (tab, _) = reg.open(WS, format!("https://s{i}.dev/")).unwrap();
            reg.close(&tab.id, i as i64).unwrap();
        }
        assert_eq!(reg.snapshot(WS).unwrap().closed_count, RESTORE_STACK_LIMIT);
    }

    #[test]
    fn duplicate_lands_next_to_its_source_and_copies_pinning() {
        let (reg, ids) = registry_with(3);
        reg.set_pinned(&ids[0], true).unwrap();

        let (copy, snap) = reg.duplicate(&ids[0]).unwrap();
        assert_eq!(snap.tabs[1].id, copy.id);
        assert!(copy.pinned);
        assert_eq!(copy.url, "https://site0.dev/");
        assert_ne!(copy.id, ids[0]);
    }

    #[test]
    fn pinning_hoists_a_tab_to_the_front() {
        let (reg, ids) = registry_with(3);
        let snap = reg.set_pinned(&ids[2], true).unwrap();

        assert_eq!(snap.tabs[0].id, ids[2]);
        assert_eq!(snap.tabs[0].position, 0);
    }

    #[test]
    fn unpinning_drops_below_the_remaining_pinned_tabs() {
        let (reg, ids) = registry_with(3);
        reg.set_pinned(&ids[0], true).unwrap();
        reg.set_pinned(&ids[1], true).unwrap();

        let snap = reg.set_pinned(&ids[0], false).unwrap();
        assert_eq!(snap.tabs[0].id, ids[1], "the pinned tab stays first");
        assert_eq!(snap.tabs[1].id, ids[0]);
    }

    #[test]
    fn reorder_cannot_interleave_pinned_tabs() {
        let (reg, ids) = registry_with(3);
        reg.set_pinned(&ids[2], true).unwrap();

        // Ask for the pinned tab to sit in the middle.
        let snap = reg
            .reorder(WS, &[ids[0].clone(), ids[2].clone(), ids[1].clone()])
            .unwrap();
        assert_eq!(snap.tabs[0].id, ids[2], "pinned tabs stay hoisted");
        assert_eq!(snap.tabs[1].id, ids[0]);
    }

    #[test]
    fn reorder_rejects_an_incomplete_list() {
        let (reg, ids) = registry_with(3);
        assert_eq!(
            reg.reorder(WS, &[ids[0].clone()]).unwrap_err().kind(),
            "invalid"
        );
    }

    #[test]
    fn cycle_wraps_in_both_directions() {
        let (reg, ids) = registry_with(3);
        reg.activate(&ids[2]).unwrap();
        assert_eq!(reg.cycle(WS, 1).unwrap().as_ref(), Some(&ids[0]));

        reg.activate(&ids[0]).unwrap();
        assert_eq!(reg.cycle(WS, -1).unwrap().as_ref(), Some(&ids[2]));
    }

    #[test]
    fn cycle_on_an_empty_workspace_is_none() {
        let reg = TabRegistry::new();
        assert_eq!(reg.cycle(WS, 1).unwrap(), None);
    }

    #[test]
    fn page_state_updates_are_partial() {
        let (reg, ids) = registry_with(1);
        reg.apply_page_state(
            &ids[0],
            PageState {
                title: Some("Dashboard".into()),
                loading: Some(false),
                ..Default::default()
            },
        )
        .unwrap();

        let tab = reg.get(&ids[0]).unwrap();
        assert_eq!(tab.title, "Dashboard");
        assert!(!tab.loading);
        assert_eq!(tab.url, "https://site0.dev/", "url untouched");
    }

    #[test]
    fn an_empty_reported_title_falls_back_to_the_host() {
        let (reg, ids) = registry_with(1);
        reg.apply_page_state(
            &ids[0],
            PageState {
                title: Some("   ".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(reg.get(&ids[0]).unwrap().title, "site0.dev");
    }

    #[test]
    fn tabs_are_scoped_to_their_workspace() {
        let reg = TabRegistry::new();
        let (a, _) = reg.open("ws-a", "https://a.dev/".into()).unwrap();
        reg.open("ws-b", "https://b.dev/".into()).unwrap();

        assert_eq!(reg.snapshot("ws-a").unwrap().tabs.len(), 1);
        assert_eq!(reg.snapshot("ws-b").unwrap().tabs.len(), 1);
        assert_eq!(reg.get(&a.id).unwrap().workspace_id, "ws-a");
    }

    #[test]
    fn clearing_a_workspace_returns_its_tab_ids() {
        let (reg, ids) = registry_with(2);
        let mut cleared = reg.clear_workspace(WS).unwrap();
        cleared.sort();
        let mut expected = ids.clone();
        expected.sort();
        assert_eq!(cleared, expected);
        assert!(reg.snapshot(WS).unwrap().tabs.is_empty());
    }

    #[test]
    fn friendly_titles_strip_www() {
        assert_eq!(friendly_title("https://www.example.com/a/b"), "example.com");
        assert_eq!(friendly_title("about:blank"), "New tab");
    }

    /// A start-page tab has no webview, so no engine event will ever clear its
    /// loading flag or update its history state — `set_url` must do it.
    #[test]
    fn parking_a_tab_on_the_start_page_resets_transient_state() {
        let (reg, ids) = registry_with(1);
        reg.apply_page_state(
            &ids[0],
            PageState {
                loading: Some(true),
                can_go_back: Some(true),
                can_go_forward: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

        let snapshot = reg.set_url(&ids[0], BLANK_URL.to_string()).unwrap();
        let tab = &snapshot.tabs[0];
        assert_eq!(tab.title, "New tab");
        assert!(!tab.loading);
        assert!(!tab.can_go_back);
        assert!(!tab.can_go_forward);
    }

    /// Navigating to a real page must still report as loading.
    #[test]
    fn navigating_to_a_real_page_sets_loading() {
        let (reg, ids) = registry_with(1);
        let snapshot = reg.set_url(&ids[0], "https://example.com/".into()).unwrap();
        assert!(snapshot.tabs[0].loading);
    }
}
