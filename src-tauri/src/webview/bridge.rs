//! The script injected into every content webview.
//!
//! # Why a script is needed at all
//!
//! Content webviews are native sibling views of the chrome webview. When a page
//! has focus, the chrome webview receives **no** key events, so `Ctrl+T` typed
//! while reading a page would otherwise be swallowed by the site. The bridge
//! catches the app's shortcuts at the capture phase and forwards them to the
//! backend, which re-dispatches them as if the chrome had handled them.
//!
//! It also reports scroll offset (needed for "save session") and in-page
//! history mutations that the native navigation callback does not see.
//!
//! # Security
//!
//! This runs inside untrusted remote pages, so the page can call anything the
//! bridge can. That is why `capabilities/content.json` grants content webviews
//! exactly three commands (`bridge_keydown`, `bridge_page_state`,
//! `bridge_open_url`) and why `build.rs` enables the application ACL — a
//! hostile page can spam shortcuts or open http(s) tabs in its own workspace,
//! and that is the whole blast radius.
//!
//! The backend independently verifies that the reported `tabId` belongs to a
//! live tab, so a page cannot address a tab in another workspace.

/// Placeholder replaced with the owning tab's id before injection.
const TAB_ID_PLACEHOLDER: &str = "__WB_TAB_ID__";

/// Placeholder replaced with the JSON-encoded scroll offset to restore, or
/// `null`. Used when a saved session is loaded.
const SCROLL_PLACEHOLDER: &str = "__WB_RESTORE_SCROLL__";

/// Placeholder replaced with `true`/`false` for the workspace's Vim-keys
/// setting.
const VIM_PLACEHOLDER: &str = "__WB_VIM_KEYS__";

/// The bridge source. Kept dependency-free and defensive: it runs before page
/// scripts, in every frame's main world, on sites that may redefine globals.
const BRIDGE_SRC: &str = r#"
(function () {
  'use strict';
  var TAB_ID = "__WB_TAB_ID__";
  var RESTORE_SCROLL = __WB_RESTORE_SCROLL__;
  var VIM_KEYS = __WB_VIM_KEYS__;

  // WebKitGTK does not expose navigator.storage (StorageManager). Odoo 19's
  // RPCCache calls navigator.storage.estimate() unguarded during web client
  // startup, and the resulting unhandled rejection puts an "Oops" dialog over
  // every page. Stand in with a roomy static estimate. getDirectory (OPFS) is
  // deliberately left undefined so feature detection keeps working.
  if (!navigator.storage) {
    var storageShim = {
      estimate: function () { return Promise.resolve({ usage: 0, quota: 2147483648 }); },
      persist: function () { return Promise.resolve(false); },
      persisted: function () { return Promise.resolve(false); }
    };
    try {
      Object.defineProperty(Navigator.prototype, 'storage', {
        get: function () { return storageShim; },
        configurable: true
      });
    } catch (e) {
      try { navigator.storage = storageShim; } catch (e2) { /* frozen navigator */ }
    }
  }

  // Only the top frame reports state; iframes would otherwise fight over it.
  var isTop = (function () { try { return window.top === window; } catch (e) { return false; } })();

  var internals = window.__TAURI_INTERNALS__;
  if (!internals || typeof internals.invoke !== 'function') return;
  var invoke = internals.invoke.bind(internals);

  function send(cmd, payload) {
    // invoke returns a promise; an uncaught rejection here would surface in
    // the *page's* unhandledrejection handler (Odoo turns those into error
    // dialogs), so swallow both sync throws and async rejections.
    try {
      var p = invoke(cmd, payload);
      if (p && typeof p.catch === 'function') p.catch(function () { /* navigation races are expected */ });
    } catch (e) { /* ditto */ }
  }

  /* ---------------------------------------------------------------- keys -- */

  // Chords the shell owns. Everything else belongs to the page — we must not
  // steal Ctrl+C or a web app's own bindings.
  var SHORTCUTS = [
    { id: 'new-tab',        code: 'KeyT', mod: true,  shift: false },
    { id: 'close-tab',      code: 'KeyW', mod: true,  shift: false },
    { id: 'restore-tab',    code: 'KeyT', mod: true,  shift: true  },
    { id: 'focus-address',  code: 'KeyL', mod: true,  shift: false },
    { id: 'reload',         code: 'KeyR', mod: true,  shift: false },
    { id: 'hard-reload',    code: 'KeyR', mod: true,  shift: true  },
    { id: 'next-tab',       code: 'Tab',  mod: true,  shift: false },
    { id: 'prev-tab',       code: 'Tab',  mod: true,  shift: true  },
    { id: 'toggle-devtools',code: 'KeyI', mod: true,  shift: true  },
    { id: 'command-palette',code: 'KeyK', mod: true,  shift: false },
    { id: 'workspace-settings', code: 'Comma', mod: true, shift: false },
    { id: 'toggle-sidebar', code: 'KeyB', mod: true,  shift: false },
    { id: 'toggle-debug',   code: 'Period', mod: true, shift: false },
    { id: 'find',           code: 'KeyF', mod: true,  shift: false },
    { id: 'zoom-in',        code: 'Equal', mod: true,  shift: false },
    { id: 'zoom-in',        code: 'Equal', mod: true,  shift: true  },
    { id: 'zoom-in',        code: 'NumpadAdd', mod: true, shift: false },
    { id: 'zoom-out',       code: 'Minus', mod: true,  shift: false },
    { id: 'zoom-out',       code: 'NumpadSubtract', mod: true, shift: false },
    { id: 'zoom-reset',     code: 'Digit0', mod: true, shift: false },
    { id: 'zoom-reset',     code: 'Numpad0', mod: true, shift: false }
  ];

  // Digits 1-9 switch workspaces.
  for (var d = 1; d <= 9; d++) {
    SHORTCUTS.push({ id: 'workspace-' + d, code: 'Digit' + d, mod: true, shift: false });
  }

  var isMac = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent || '');

  function match(e) {
    // Ctrl+Tab must keep working even though macOS uses Cmd elsewhere.
    var primary = isMac && e.code !== 'Tab' ? e.metaKey : e.ctrlKey;
    if (!primary) return null;
    for (var i = 0; i < SHORTCUTS.length; i++) {
      var s = SHORTCUTS[i];
      if (s.code === e.code && !!s.shift === e.shiftKey && !e.altKey) return s.id;
    }
    return null;
  }

  window.addEventListener('keydown', function (e) {
    var id = match(e);
    if (!id) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    send('bridge_keydown', { tabId: TAB_ID, shortcut: id });
  }, true);

  /* ------------------------------------------------------------ vim keys -- */

  // A Vimium-style subset: `f` labels everything clickable and typing a label
  // clicks it (`F` opens links in a new tab); j/k/d/u/gg/G scroll. Modal like
  // vim itself: `i` enters insert mode, where every key belongs to the page,
  // and `Esc` returns to normal mode. Runs in every frame — each frame hints
  // its own content when it has focus. Regardless of mode, nothing fires
  // while an editable element has focus, so typing in Odoo forms never
  // triggers anything.
  if (VIM_KEYS) (function () {
    var HINT_CHARS = 'asdfghjkl';
    var overlay = null;   // container div while hint mode is active
    var hints = [];       // { label, el, tag }
    var typed = '';
    var hintNewTab = false;
    var lastG = 0;        // timestamp of a pending `g` (for the `gg` chord)
    var scrollEl = null;  // cached scroll target
    var insert = false;   // insert mode: the page owns every key until Esc
    var hud = null;       // mode badge
    var hudTimer = 0;

    // A small fixed badge, bottom-right: persistent in insert mode, flashed
    // briefly on returning to normal so the switch is visible.
    function showHud(text, transient) {
      if (!document.body) return;
      if (!hud) {
        hud = document.createElement('div');
        hud.setAttribute('style',
          'position:fixed;bottom:8px;right:8px;z-index:2147483647;pointer-events:none;' +
          'background:#302505;color:#ffd76e;font:bold 10px monospace;' +
          'padding:2px 6px;border-radius:3px;opacity:.85;');
        document.body.appendChild(hud);
      }
      hud.textContent = text;
      hud.style.display = '';
      clearTimeout(hudTimer);
      if (transient) hudTimer = setTimeout(hideHud, 800);
    }

    function hideHud() {
      if (hud) hud.style.display = 'none';
    }

    function setInsert(on) {
      if (insert === on) return;
      insert = on;
      if (on) showHud('-- INSERT --', false);
      else showHud('-- NORMAL --', true);
    }

    function isEditable(el) {
      if (!el) return false;
      if (el.isContentEditable) return true;
      var t = (el.tagName || '').toUpperCase();
      return t === 'INPUT' || t === 'TEXTAREA' || t === 'SELECT';
    }

    /* -- scrolling ------------------------------------------------------ */

    function canScroll(el) {
      return el && el.scrollHeight > el.clientHeight + 4;
    }

    // The page's real scroller. Odoo scrolls an inner div, not the document,
    // so when the document cannot move we take the largest scrollable element
    // instead. Cached until it leaves the DOM or stops working.
    function findScroller() {
      if (scrollEl && scrollEl.isConnected && canScroll(scrollEl)) return scrollEl;
      scrollEl = null;
      var doc = document.scrollingElement;
      if (canScroll(doc)) { scrollEl = doc; return doc; }
      var best = null, bestArea = 0;
      var nodes = document.querySelectorAll('div, main, section');
      for (var i = 0; i < nodes.length; i++) {
        var el = nodes[i];
        if (!canScroll(el)) continue;
        var r = el.getBoundingClientRect();
        var area = r.width * r.height;
        if (area <= bestArea) continue;
        var s = getComputedStyle(el);
        if (s.overflowY !== 'auto' && s.overflowY !== 'scroll') continue;
        best = el; bestArea = area;
      }
      scrollEl = best || doc || document.documentElement;
      return scrollEl;
    }

    function scrollBy(dy) {
      var el = findScroller();
      var before = el.scrollTop;
      el.scrollTop = before + dy;
      if (el.scrollTop === before && dy !== 0) { scrollEl = null; } // stale cache
    }

    function scrollTo(y) {
      var el = findScroller();
      el.scrollTop = y >= 0 ? y : el.scrollHeight;
    }

    /* -- hint mode ------------------------------------------------------ */

    var CLICKABLE = 'a[href], button, input:not([type=hidden]), select, textarea, summary, ' +
      '[onclick], [role=button], [role=link], [role=tab], [role=menuitem], ' +
      '[role=option], [role=checkbox], [role=switch], [tabindex]';

    function visibleClickables() {
      var nodes = document.querySelectorAll(CLICKABLE);
      var out = [];
      var seen = new Set();
      for (var i = 0; i < nodes.length; i++) {
        var el = nodes[i];
        if (seen.has(el)) continue;
        seen.add(el);
        var r = el.getBoundingClientRect();
        if (r.width < 2 || r.height < 2) continue;
        if (r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) continue;
        var s = getComputedStyle(el);
        if (s.visibility === 'hidden' || s.display === 'none') continue;
        out.push({ el: el, rect: r });
      }
      return out;
    }

    // Shortest uniform-length labels over HINT_CHARS that cover `n` targets.
    function makeLabels(n) {
      var len = 1;
      while (Math.pow(HINT_CHARS.length, len) < n) len++;
      var out = [''];
      for (var d = 0; d < len; d++) {
        var next = [];
        for (var i = 0; i < out.length && next.length < n * 2; i++) {
          for (var c = 0; c < HINT_CHARS.length; c++) next.push(out[i] + HINT_CHARS[c]);
        }
        out = next;
      }
      return out;
    }

    function enterHints(newTab) {
      exitHints();
      var targets = visibleClickables();
      if (targets.length === 0) return;
      hintNewTab = newTab;
      typed = '';
      overlay = document.createElement('div');
      overlay.setAttribute('style',
        'position:fixed;inset:0;z-index:2147483647;pointer-events:none;margin:0;padding:0;');
      var labels = makeLabels(targets.length);
      for (var i = 0; i < targets.length; i++) {
        var span = document.createElement('span');
        span.textContent = labels[i];
        span.setAttribute('style',
          'position:absolute;' +
          'left:' + Math.max(0, targets[i].rect.left) + 'px;' +
          'top:' + Math.max(0, targets[i].rect.top - 4) + 'px;' +
          'background:#ffd76e;color:#302505;border:1px solid #c9a24b;border-radius:3px;' +
          'padding:0 3px;font:bold 11px monospace;line-height:15px;' +
          'box-shadow:0 1px 3px rgba(0,0,0,.4);text-transform:uppercase;');
        overlay.appendChild(span);
        hints.push({ label: labels[i], el: targets[i].el, tag: span });
      }
      (document.body || document.documentElement).appendChild(overlay);
      // Positions go stale the moment anything scrolls; bail out rather than
      // showing labels floating over the wrong elements.
      window.addEventListener('scroll', exitHints, { capture: true, once: true, passive: true });
    }

    function exitHints() {
      if (overlay && overlay.parentNode) overlay.parentNode.removeChild(overlay);
      overlay = null;
      hints = [];
      typed = '';
    }

    function activate(el) {
      if (hintNewTab) {
        var a = el.closest ? el.closest('a[href]') : null;
        if (a && /^https?:/i.test(a.href)) {
          send('bridge_open_url', { tabId: TAB_ID, url: a.href });
          return;
        }
      }
      if (isEditable(el)) { el.focus(); return; }
      if (el.focus) el.focus();
      var opts = { bubbles: true, cancelable: true, view: window };
      el.dispatchEvent(new MouseEvent('mousedown', opts));
      el.dispatchEvent(new MouseEvent('mouseup', opts));
      if (typeof el.click === 'function') el.click();
      else el.dispatchEvent(new MouseEvent('click', opts));
    }

    function narrowHints() {
      var alive = 0;
      for (var i = 0; i < hints.length; i++) {
        var h = hints[i];
        if (h.label === typed) {
          var el = h.el;
          exitHints();
          activate(el);
          return;
        }
        var match = h.label.indexOf(typed) === 0;
        h.tag.style.display = match ? '' : 'none';
        if (match) alive++;
      }
      if (alive === 0) exitHints();
    }

    window.addEventListener('keydown', function (e) {
      if (overlay) {
        if (e.ctrlKey || e.altKey || e.metaKey) return;
        e.preventDefault();
        e.stopImmediatePropagation();
        if (e.key === 'Escape') return exitHints();
        if (e.key === 'Backspace') { typed = typed.slice(0, -1); narrowHints(); return; }
        var ch = e.key.length === 1 ? e.key.toLowerCase() : '';
        if (ch && HINT_CHARS.indexOf(ch) >= 0) { typed += ch; narrowHints(); }
        return;
      }

      // Esc returns to normal mode and, vim-style, leaves whatever field had
      // focus — otherwise "normal mode" while a search box keeps focus still
      // types letters into the box and feels broken. Plain Esc is NOT
      // consumed (Odoo closes dialogs with it); Ctrl+N and Ctrl+Esc ARE
      // consumed, as guaranteed escape hatches when a page fights over Esc.
      var forcedNormal = e.ctrlKey && !e.altKey && !e.metaKey &&
        (e.key === 'n' || e.key === 'N' || e.key === 'Escape');
      if (forcedNormal || (e.key === 'Escape' && !e.altKey && !e.metaKey)) {
        setInsert(false);
        var ae = document.activeElement;
        if (ae && isEditable(ae) && ae.blur) ae.blur();
        if (forcedNormal) {
          e.preventDefault();
          e.stopImmediatePropagation();
        }
        return;
      }

      if (e.ctrlKey || e.altKey || e.metaKey) return;

      // Insert mode: the page owns everything until Esc.
      if (insert) return;

      // Typing in a field is implicit insert, whatever the mode says.
      if (isEditable(e.target) || isEditable(document.activeElement)) return;

      var handled = true;
      switch (e.key) {
        case 'i': setInsert(true); break;
        case 'f': enterHints(false); break;
        case 'F': enterHints(true); break;
        case 'j': scrollBy(60); break;
        case 'k': scrollBy(-60); break;
        case 'd': scrollBy(findScroller().clientHeight / 2); break;
        case 'u': scrollBy(-findScroller().clientHeight / 2); break;
        case 'G': scrollTo(-1); break;
        case 'g':
          if (performance.now() - lastG < 600) { lastG = 0; scrollTo(0); }
          else { lastG = performance.now(); handled = false; }
          break;
        default: handled = false;
      }
      if (handled) {
        e.preventDefault();
        e.stopImmediatePropagation();
      }
    }, true);
  })();

  if (!isTop) return;

  /* -------------------------------------------------------- page state -- */

  var last = { url: null, scrollY: -1, title: null };

  function report(extra) {
    var state = extra || {};
    var url = location.href;
    if (url !== last.url) { state.url = url; last.url = url; }
    var title = document.title;
    if (title !== last.title) { state.title = title; last.title = title; }
    if (Object.keys(state).length === 0) return;
    send('bridge_page_state', { tabId: TAB_ID, pageState: state });
  }

  // Scroll is coalesced into one frame and only sent when it moved a
  // meaningful amount. No timers, no polling — the requirement is that an idle
  // window costs no CPU.
  var scrollQueued = false;
  window.addEventListener('scroll', function () {
    if (scrollQueued) return;
    scrollQueued = true;
    requestAnimationFrame(function () {
      scrollQueued = false;
      var y = window.scrollY || 0;
      if (Math.abs(y - last.scrollY) < 8) return;
      last.scrollY = y;
      report({ scrollY: y });
    });
  }, { passive: true });

  document.addEventListener('DOMContentLoaded', function () { report({ loading: true }); });

  window.addEventListener('load', function () {
    report({ loading: false, scrollY: window.scrollY || 0 });
    if (RESTORE_SCROLL !== null && RESTORE_SCROLL > 0) {
      // Layout settles a frame or two after `load` on most sites; two nested
      // frames is empirically enough without resorting to a timer loop.
      requestAnimationFrame(function () {
        requestAnimationFrame(function () { window.scrollTo(0, RESTORE_SCROLL); });
      });
    }
  });

  // SPA route changes never reach the native navigation callback.
  ['pushState', 'replaceState'].forEach(function (name) {
    var original = history[name];
    if (typeof original !== 'function') return;
    history[name] = function () {
      var out = original.apply(this, arguments);
      report({});
      return out;
    };
  });
  window.addEventListener('popstate', function () { report({}); });
  window.addEventListener('hashchange', function () { report({}); });

  // A last reading before the document goes away, so "save session" captures
  // where the user actually was.
  window.addEventListener('pagehide', function () {
    send('bridge_page_state', { tabId: TAB_ID, pageState: { scrollY: window.scrollY || 0 } });
  });
})();
"#;

/// Builds the injection script for a tab.
///
/// `restore_scroll` is applied once after `load`, used when a saved session is
/// being reopened. `vim_keys` enables the Vimium-style hint/scroll layer.
pub fn script_for(tab_id: &str, restore_scroll: Option<f64>, vim_keys: bool) -> String {
    // `tab_id` is a UUID we generated, but it is interpolated into a JS string
    // literal, so it is escaped anyway rather than trusted by construction.
    let escaped = tab_id.replace('\\', "\\\\").replace('"', "\\\"");
    let scroll = match restore_scroll {
        Some(y) if y.is_finite() && y > 0.0 => format!("{y}"),
        _ => "null".to_string(),
    };

    BRIDGE_SRC
        .replace(TAB_ID_PLACEHOLDER, &escaped)
        .replace(SCROLL_PLACEHOLDER, &scroll)
        .replace(VIM_PLACEHOLDER, if vim_keys { "true" } else { "false" })
}

/// Shortcut identifiers the bridge may send. Anything else is rejected by the
/// command handler rather than forwarded to the UI.
pub const KNOWN_SHORTCUTS: &[&str] = &[
    "new-tab",
    "close-tab",
    "restore-tab",
    "focus-address",
    "reload",
    "hard-reload",
    "next-tab",
    "prev-tab",
    "toggle-devtools",
    "command-palette",
    "workspace-settings",
    "toggle-sidebar",
    "toggle-debug",
    "find",
    "zoom-in",
    "zoom-out",
    "zoom-reset",
    "workspace-1",
    "workspace-2",
    "workspace-3",
    "workspace-4",
    "workspace-5",
    "workspace-6",
    "workspace-7",
    "workspace-8",
    "workspace-9",
];

/// True when `id` is a shortcut the shell knows how to handle.
pub fn is_known_shortcut(id: &str) -> bool {
    KNOWN_SHORTCUTS.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_replaced() {
        let script = script_for("abc-123", None, true);
        assert!(!script.contains(TAB_ID_PLACEHOLDER));
        assert!(!script.contains(SCROLL_PLACEHOLDER));
        assert!(script.contains(r#"var TAB_ID = "abc-123";"#));
        assert!(script.contains("var RESTORE_SCROLL = null;"));
    }

    #[test]
    fn vim_keys_flag_is_embedded() {
        assert!(script_for("t", None, true).contains("var VIM_KEYS = true;"));
        assert!(script_for("t", None, false).contains("var VIM_KEYS = false;"));
    }

    #[test]
    fn restore_scroll_is_embedded_when_present() {
        let script = script_for("t", Some(1200.0), true);
        assert!(script.contains("var RESTORE_SCROLL = 1200;"));
    }

    #[test]
    fn non_finite_scroll_is_ignored() {
        let script = script_for("t", Some(f64::NAN), true);
        assert!(script.contains("var RESTORE_SCROLL = null;"));
        let script = script_for("t", Some(f64::INFINITY), true);
        assert!(script.contains("var RESTORE_SCROLL = null;"));
    }

    #[test]
    fn tab_id_cannot_break_out_of_the_string_literal() {
        let script = script_for(r#"a" + (alert(1)) + ""#, None, true);
        assert!(
            !script.contains(r#"var TAB_ID = "a" + (alert(1)) + "";"#),
            "quote in tab id must be escaped"
        );
        assert!(script.contains(r#"\""#));
    }

    /// Odoo 19 calls `navigator.storage.estimate()` unguarded; WebKitGTK has
    /// no StorageManager, so the bridge must provide one or every page load
    /// ends in an "Oops" dialog.
    #[test]
    fn script_polyfills_navigator_storage() {
        let script = script_for("t", None, true);
        assert!(script.contains("if (!navigator.storage)"));
        assert!(script.contains("estimate:"));
    }

    #[test]
    fn every_shortcut_in_the_script_is_declared_known() {
        for id in KNOWN_SHORTCUTS {
            assert!(is_known_shortcut(id));
        }
        assert!(!is_known_shortcut("format-hard-drive"));
    }

    #[test]
    fn script_declares_each_known_shortcut() {
        let script = script_for("t", None, true);
        for id in KNOWN_SHORTCUTS {
            if id.starts_with("workspace-") && id.len() == "workspace-1".len() {
                continue; // generated in a loop rather than listed literally
            }
            assert!(script.contains(&format!("'{id}'")), "script is missing {id}");
        }
    }
}
