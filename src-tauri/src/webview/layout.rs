//! Geometry for placing content webviews inside the shell window.
//!
//! Content webviews are native child views, not DOM nodes, so the frontend
//! cannot lay them out with CSS. Instead the chrome webview measures its own
//! sidebar/toolbar/status bar and reports the resulting inset rectangle; the
//! backend positions every content webview into it.

use serde::{Deserialize, Serialize};

/// Space reserved by the chrome around the content area, in **logical**
/// (CSS) pixels — the same unit the frontend measures in.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromeInsets {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Default for ChromeInsets {
    /// Matches the default design-system chrome: 52px workspace rail,
    /// 36px tab strip + 28px toolbar, 24px status bar.
    fn default() -> Self {
        Self {
            left: 52.0,
            top: 64.0,
            right: 0.0,
            bottom: 24.0,
        }
    }
}

/// A content rectangle in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContentRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl ChromeInsets {
    /// Clamps nonsense reported by the frontend (negative values during a
    /// transition, insets larger than the window mid-resize).
    pub fn sanitized(self) -> Self {
        Self {
            left: self.left.max(0.0),
            top: self.top.max(0.0),
            right: self.right.max(0.0),
            bottom: self.bottom.max(0.0),
        }
    }

    /// Computes the content rectangle for a window of `width` x `height`
    /// logical pixels.
    ///
    /// Never returns a zero or negative dimension: the platform webviews treat
    /// a zero-size view as an error on some backends, so a 1px floor is used.
    pub fn content_rect(self, width: f64, height: f64) -> ContentRect {
        let insets = self.sanitized();
        ContentRect {
            x: insets.left,
            y: insets.top,
            width: (width - insets.left - insets.right).max(1.0),
            height: (height - insets.top - insets.bottom).max(1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_rect_subtracts_insets() {
        let insets = ChromeInsets {
            left: 52.0,
            top: 64.0,
            right: 0.0,
            bottom: 24.0,
        };
        let rect = insets.content_rect(1200.0, 800.0);
        assert_eq!(rect.x, 52.0);
        assert_eq!(rect.y, 64.0);
        assert_eq!(rect.width, 1148.0);
        assert_eq!(rect.height, 712.0);
    }

    #[test]
    fn never_produces_a_collapsed_rect() {
        let insets = ChromeInsets {
            left: 400.0,
            top: 400.0,
            right: 400.0,
            bottom: 400.0,
        };
        let rect = insets.content_rect(100.0, 100.0);
        assert!(rect.width >= 1.0 && rect.height >= 1.0);
    }

    #[test]
    fn negative_insets_are_clamped() {
        let insets = ChromeInsets {
            left: -20.0,
            top: 10.0,
            right: 0.0,
            bottom: 0.0,
        }
        .sanitized();
        assert_eq!(insets.left, 0.0);
        assert_eq!(insets.top, 10.0);
    }
}
