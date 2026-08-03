//! Per-tab navigation history.
//!
//! Neither Tauri nor wry exposes `canGoBack` / `canGoForward`, and asking the
//! page (`history.length`) cannot tell us our *position* in the stack. So the
//! backend keeps its own cursor, fed by the webview's navigation callback.
//!
//! The one subtlety: when *we* trigger `history.back()`, the resulting
//! navigation callback must not be recorded as a new entry, or the cursor would
//! never move backwards. [`NavHistory::expect_traversal`] arms a one-shot
//! suppression flag for exactly that case.

use std::collections::HashMap;
use std::sync::RwLock;

/// Upper bound on remembered entries per tab, so a long-lived tab on a site
/// that redirects in a loop cannot grow without bound.
const MAX_ENTRIES: usize = 100;

#[derive(Debug, Default, Clone)]
struct Entry {
    entries: Vec<String>,
    /// Index of the currently displayed entry. Meaningless when `entries` is
    /// empty.
    index: usize,
    /// Set when a traversal we initiated is in flight.
    suppress: bool,
}

impl Entry {
    fn record(&mut self, url: String) {
        if self.suppress {
            self.suppress = false;
            return;
        }

        // Re-entering the same URL (a reload) must not push a duplicate entry.
        if self.entries.get(self.index).map(String::as_str) == Some(url.as_str()) {
            return;
        }

        if !self.entries.is_empty() {
            // A fresh navigation discards anything we could have gone forward to.
            self.entries.truncate(self.index + 1);
        }
        self.entries.push(url);

        if self.entries.len() > MAX_ENTRIES {
            self.entries.remove(0);
        }
        self.index = self.entries.len().saturating_sub(1);
    }

    fn can_go_back(&self) -> bool {
        self.index > 0
    }

    fn can_go_forward(&self) -> bool {
        !self.entries.is_empty() && self.index + 1 < self.entries.len()
    }
}

/// Navigation availability for a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Availability {
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// History for every open tab.
#[derive(Debug, Default)]
pub struct NavHistory {
    inner: RwLock<HashMap<String, Entry>>,
}

impl NavHistory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a navigation that the webview reported.
    pub fn record(&self, tab_id: &str, url: impl Into<String>) -> Availability {
        let mut map = match self.inner.write() {
            Ok(map) => map,
            // History is advisory UI state; a poisoned lock should grey out the
            // back button, not fail the navigation.
            Err(poisoned) => poisoned.into_inner(),
        };
        let entry = map.entry(tab_id.to_string()).or_default();
        entry.record(url.into());
        Availability {
            can_go_back: entry.can_go_back(),
            can_go_forward: entry.can_go_forward(),
        }
    }

    /// Moves the cursor by `delta`, arming suppression for the navigation that
    /// the traversal is about to produce.
    ///
    /// Returns `None` when the move is not possible, so the caller can skip the
    /// `history.go()` round trip entirely.
    pub fn expect_traversal(&self, tab_id: &str, delta: i64) -> Option<Availability> {
        let mut map = self.inner.write().ok()?;
        let entry = map.get_mut(tab_id)?;

        let target = entry.index as i64 + delta;
        if target < 0 || target as usize >= entry.entries.len() {
            return None;
        }

        entry.index = target as usize;
        entry.suppress = true;
        Some(Availability {
            can_go_back: entry.can_go_back(),
            can_go_forward: entry.can_go_forward(),
        })
    }

    /// Current availability without mutating anything.
    pub fn availability(&self, tab_id: &str) -> Availability {
        let map = match self.inner.read() {
            Ok(map) => map,
            Err(poisoned) => poisoned.into_inner(),
        };
        map.get(tab_id)
            .map(|e| Availability {
                can_go_back: e.can_go_back(),
                can_go_forward: e.can_go_forward(),
            })
            .unwrap_or(Availability {
                can_go_back: false,
                can_go_forward: false,
            })
    }

    /// The URL currently displayed in a tab, per our cursor.
    pub fn current(&self, tab_id: &str) -> Option<String> {
        let map = self.inner.read().ok()?;
        let entry = map.get(tab_id)?;
        entry.entries.get(entry.index).cloned()
    }

    /// Drops a tab's history when it closes.
    pub fn forget(&self, tab_id: &str) {
        if let Ok(mut map) = self.inner.write() {
            map.remove(tab_id);
        }
    }

    /// Clears the entire stack for a tab, used when a hard reload recreates the
    /// underlying webview.
    pub fn reset(&self, tab_id: &str, url: impl Into<String>) {
        if let Ok(mut map) = self.inner.write() {
            let entry = map.entry(tab_id.to_string()).or_default();
            *entry = Entry::default();
            entry.record(url.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: &str = "tab-1";

    #[test]
    fn a_fresh_tab_can_go_nowhere() {
        let h = NavHistory::new();
        let a = h.record(TAB, "https://a.dev/");
        assert!(!a.can_go_back);
        assert!(!a.can_go_forward);
    }

    #[test]
    fn back_becomes_available_after_a_second_page() {
        let h = NavHistory::new();
        h.record(TAB, "https://a.dev/");
        let a = h.record(TAB, "https://b.dev/");
        assert!(a.can_go_back);
        assert!(!a.can_go_forward);
    }

    #[test]
    fn traversal_moves_the_cursor_and_is_not_recorded_as_a_new_entry() {
        let h = NavHistory::new();
        h.record(TAB, "https://a.dev/");
        h.record(TAB, "https://b.dev/");

        let after = h.expect_traversal(TAB, -1).unwrap();
        assert!(!after.can_go_back);
        assert!(after.can_go_forward);

        // The webview now reports the navigation the traversal caused.
        let echoed = h.record(TAB, "https://a.dev/");
        assert!(!echoed.can_go_back, "traversal must not push a new entry");
        assert!(echoed.can_go_forward);
        assert_eq!(h.current(TAB).unwrap(), "https://a.dev/");
    }

    #[test]
    fn traversal_past_the_ends_is_refused() {
        let h = NavHistory::new();
        h.record(TAB, "https://a.dev/");
        assert!(h.expect_traversal(TAB, -1).is_none());
        assert!(h.expect_traversal(TAB, 1).is_none());
    }

    #[test]
    fn navigating_after_going_back_truncates_the_forward_stack() {
        let h = NavHistory::new();
        h.record(TAB, "https://a.dev/");
        h.record(TAB, "https://b.dev/");
        h.record(TAB, "https://c.dev/");

        h.expect_traversal(TAB, -1).unwrap();
        h.record(TAB, "https://b.dev/"); // echo of the traversal

        let after = h.record(TAB, "https://d.dev/");
        assert!(after.can_go_back);
        assert!(!after.can_go_forward, "forward entries must be discarded");
    }

    #[test]
    fn reloading_the_same_url_does_not_grow_history() {
        let h = NavHistory::new();
        h.record(TAB, "https://a.dev/");
        h.record(TAB, "https://a.dev/");
        h.record(TAB, "https://a.dev/");
        assert!(!h.record(TAB, "https://a.dev/").can_go_back);
    }

    #[test]
    fn history_is_bounded() {
        let h = NavHistory::new();
        for i in 0..(MAX_ENTRIES + 50) {
            h.record(TAB, format!("https://a.dev/{i}"));
        }
        let map = h.inner.read().unwrap();
        assert_eq!(map[TAB].entries.len(), MAX_ENTRIES);
    }

    #[test]
    fn histories_do_not_leak_between_tabs() {
        let h = NavHistory::new();
        h.record("a", "https://a.dev/");
        h.record("a", "https://b.dev/");
        assert!(!h.availability("b").can_go_back);
    }

    #[test]
    fn forget_clears_a_closed_tab() {
        let h = NavHistory::new();
        h.record(TAB, "https://a.dev/");
        h.record(TAB, "https://b.dev/");
        h.forget(TAB);
        assert!(!h.availability(TAB).can_go_back);
        assert_eq!(h.current(TAB), None);
    }

    #[test]
    fn reset_starts_a_new_stack() {
        let h = NavHistory::new();
        h.record(TAB, "https://a.dev/");
        h.record(TAB, "https://b.dev/");
        h.reset(TAB, "https://b.dev/");

        assert!(!h.availability(TAB).can_go_back);
        assert_eq!(h.current(TAB).unwrap(), "https://b.dev/");
    }
}
