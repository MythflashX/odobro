//! Webview placement for GTK/WebKitGTK.
//!
//! On Windows and macOS a child webview is a positioned native subview and
//! [`tauri::webview::Webview::set_position`] / `set_size` do what they say.
//! Here they are silently ignored, and the reason is worth writing down
//! because nothing in the API hints at it:
//!
//! `tauri-runtime-wry` builds *every* webview — including children — into the
//! window's default `GtkBox`, and wry only applies bounds when the parent
//! container is a `GtkFixed` (or, under X11, when the webview owns a separate
//! X11 window, which the `build_gtk` path never does). Packed into a vertical
//! box two webviews do not overlap: they stack and split the window between
//! them, so the chrome takes the top half and the page takes the bottom.
//!
//! The container is therefore replaced here. Each webview is moved out of the
//! box on creation and into a single `GtkLayout` — the canvas — which is
//! packed to fill the window. Widgets are drawn in the order they joined, so
//! the chrome (attached first) sits behind the pages, which is the stacking
//! the rest of the app assumes.
//!
//! Two details are load-bearing:
//!
//! * The canvas is a `GtkLayout` rather than the more obvious `GtkFixed`
//!   because a `GtkLayout` requests no size at all, whatever it contains. A
//!   `GtkFixed` propagates its children's requests upward into the window's
//!   minimum size, and since a window is taller than its client area by the
//!   height of the title bar, sizing a child to the window makes the window
//!   grow by a title bar — every frame, without limit.
//! * Geometry is derived from the canvas's own allocation, never from the
//!   window size, for the same reason: the client area is what the pages have
//!   to fit inside.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, RwLock};

use gtk::prelude::*;
use tauri::webview::Webview;
use tauri::Runtime;

use super::ChromeInsets;
use crate::error::Result;

/// Insets shared with the GTK layout pass, so a resize is handled where GTK
/// reports it instead of round-tripping through the Tauri event loop.
pub type SharedInsets = Arc<RwLock<ChromeInsets>>;

/// Widget names. There is nowhere thread-safe to cache a GTK widget between
/// calls, so the canvas and the role of each child are recognised by name.
const CANVAS: &str = "wb-canvas";
const CHROME: &str = "wb-chrome";
const CONTENT: &str = "wb-content";

/// What a webview is on the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// The chrome: fills the canvas, sits behind everything.
    Chrome,
    /// A page: occupies the inset content rectangle.
    Content,
}

impl Role {
    const fn name(self) -> &'static str {
        match self {
            Role::Chrome => CHROME,
            Role::Content => CONTENT,
        }
    }
}

/// Moves `webview` onto the canvas, creating the canvas on first use.
///
/// The work runs on the GTK main thread and this call only queues it, so the
/// geometry is not guaranteed to have been applied by the time it returns.
pub fn attach<R: Runtime>(webview: &Webview<R>, role: Role, insets: SharedInsets) -> Result<()> {
    webview.with_webview(move |platform| {
        let widget = platform.inner();

        let Some(parent) = widget.parent() else {
            tracing::warn!("webview is not in a gtk container; leaving it where it is");
            return;
        };
        let Some(canvas) = canvas_near(parent, &insets) else {
            tracing::warn!("could not reach the window's container; leaving the webview alone");
            return;
        };

        if let Some(container) = widget
            .parent()
            .and_then(|p| p.downcast::<gtk::Container>().ok())
        {
            // `widget` holds its own reference, so this detaches it from the
            // box rather than destroying it.
            container.remove(&widget);
        }

        widget.set_widget_name(role.name());
        canvas.put(&widget, 0, 0);
        apply(&canvas, &insets);
    })?;

    Ok(())
}

/// Re-applies geometry to every webview on the canvas.
///
/// Needed when the insets change without the window changing size — toggling
/// the sidebar, for instance — since GTK has no reason to run a layout pass
/// for that. `handle` may be any live webview; it is only used to reach the
/// canvas.
pub fn relayout<R: Runtime>(handle: &Webview<R>, insets: SharedInsets) -> Result<()> {
    handle.with_webview(move |platform| {
        if let Some(canvas) = platform
            .inner()
            .parent()
            .and_then(|p| p.downcast::<gtk::Layout>().ok())
        {
            apply(&canvas, &insets);
        }
    })?;

    Ok(())
}

/// Returns the canvas, given the current parent of a webview.
///
/// That parent is either the canvas already, or the window's default box —
/// where the canvas lives too, created here on first use.
fn canvas_near(parent: gtk::Widget, insets: &SharedInsets) -> Option<gtk::Layout> {
    if parent.widget_name() == CANVAS {
        return parent.downcast::<gtk::Layout>().ok();
    }

    let container = parent.downcast::<gtk::Box>().ok()?;
    if let Some(existing) = container
        .children()
        .into_iter()
        .find(|child| child.widget_name() == CANVAS)
    {
        return existing.downcast::<gtk::Layout>().ok();
    }

    let canvas = gtk::Layout::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    canvas.set_widget_name(CANVAS);

    // The window resizing is the common case, and GTK reports it here first.
    //
    // The work is deferred to an idle rather than done in place, because by
    // the time this runs `GtkLayout` has already allocated its children for
    // this pass: a size request set now would not be honoured until the next
    // one, leaving every page a resize behind. The guard keeps the deferral
    // from piling up — `set_size` queues another allocation of its own.
    let shared = insets.clone();
    let last = Rc::new(Cell::new((0, 0)));
    canvas.connect_size_allocate(move |canvas, allocation| {
        let size = (allocation.width(), allocation.height());
        if last.replace(size) == size {
            return;
        }
        let canvas = canvas.clone();
        let shared = shared.clone();
        gtk::glib::idle_add_local_once(move || apply(&canvas, &shared));
    });

    // `expand`/`fill` so the canvas owns the whole client area below any menu
    // bar — the one thing this box is good for, and the reason tauri packs
    // into it.
    container.pack_start(&canvas, true, true, 0);
    canvas.show();
    Some(canvas)
}

/// Lays the canvas out at its current size.
fn apply(canvas: &gtk::Layout, insets: &SharedInsets) {
    lay_out(
        canvas,
        insets,
        canvas.allocated_width(),
        canvas.allocated_height(),
    );
}

fn lay_out(canvas: &gtk::Layout, insets: &SharedInsets, width: i32, height: i32) {
    if width <= 0 || height <= 0 {
        return; // not allocated yet; the size-allocate handler will follow
    }

    let Ok(guard) = insets.read() else {
        return;
    };
    let rect = guard.content_rect(width as f64, height as f64);
    drop(guard);

    tracing::debug!(canvas = ?(width, height), ?rect, "gtk layout");

    // A `GtkLayout` clips to its scrollable area, which starts at 100x100.
    canvas.set_size(width as u32, height as u32);

    for child in canvas.children() {
        let (x, y, w, h) = match child.widget_name().as_str() {
            CHROME => (0, 0, width, height),
            CONTENT => (
                rect.x as i32,
                rect.y as i32,
                rect.width as i32,
                rect.height as i32,
            ),
            _ => continue,
        };

        canvas.move_(&child, x, y);
        // Guarded because a size request is what queues a layout pass, and
        // this runs from inside one.
        if (child.width_request(), child.height_request()) != (w, h) {
            child.set_size_request(w.max(1), h.max(1));
        }
    }
}
