# Workspace Browser

A lightweight desktop shell around the OS native webview, organised around
**isolated tabs and workspaces** rather than general browsing.

It is not a general-purpose browser. There are no bookmarks, no history
manager, no extensions, no sync and no account. What it does have is the one
thing a normal browser makes hard: every tab is its own incognito session, so
several instances of the same web app — say Odoo 17, 18 and 19 on different
localhost ports — run side by side without ever logging each other out.

Two rules define the product:

1. **Every workspace owns an isolated profile.** Cookies, cache, local storage,
   IndexedDB and service workers never cross a workspace boundary. Two
   workspaces pointed at the same site are two independent logins.
2. **Nothing is saved unless you save it.** Closing the app throws your tabs
   away, on purpose. When you want a set of tabs back, you save a named session
   and load it.

---

## Status

| Area | State |
|---|---|
| Rust backend | Implemented, 162 tests passing, clippy clean at `-D warnings` |
| React frontend | Implemented, 34 tests passing, typechecks clean |
| Profile isolation | Implemented on Linux, Windows, macOS 14+ (see [caveats](#profile-isolation-what-actually-happens)) |
| Isolation **verified against the engine** | Yes — `scripts/verify-isolation.py`, on WebKitGTK 2.54.2 |
| Sessions, workspaces, tabs, settings | Implemented |
| Plugin **registry** | Implemented — manifests parse, validate, namespace and persist |
| Plugin **host** (executing plugin code) | **Not implemented.** Contributions render but are marked inert |
| Verified running | Linux / WebKitGTK 2.54.2 — window opens, UI loads, profiles created |

Build verification on Windows and macOS has not been possible in this
environment. The platform-specific code paths are `cfg`-gated and documented in
[`docs/profile-isolation.md`](docs/profile-isolation.md); treat the first build
on those targets as unverified.

---

## Quick start

### Prerequisites

- **Rust** 1.82 or newer (`rustup` recommended)
- **Node.js** 20 or newer
- Platform webview toolkit:

  | Platform | Requirement |
  |---|---|
  | Linux | `webkit2gtk-4.1`, `gtk3`, `libsoup-3` — see below |
  | Windows | WebView2 Runtime (the installer bootstraps it) |
  | macOS | Xcode command line tools; macOS 10.15+ to run, **14+ for persistent profiles** |

  Debian/Ubuntu:
  ```sh
  sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
      libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
  ```
  Arch:
  ```sh
  sudo pacman -S webkit2gtk-4.1 base-devel curl wget file openssl \
      libayatana-appindicator librsvg
  ```
  Fedora:
  ```sh
  sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file \
      libappindicator-gtk3-devel librsvg2-devel && sudo dnf group install "C Development Tools and Libraries"
  ```

### Run

```sh
npm install
npm run dev          # Vite dev server + the Tauri shell, with hot reload
```

### Install as a command

The release binary embeds the frontend — no Vite, no npm, a single file:

```sh
npx tauri build --no-bundle
ln -sf "$PWD/src-tauri/target/release/workspace-browser" ~/.local/bin/odobro
```

Then launch with `odobro` (or from the app menu, via
`~/.local/share/applications/odobro.desktop`). After changing code, rerun the
build; the symlink picks the new binary up automatically.

### Build a release bundle

```sh
npm run build        # produces installers under src-tauri/target/release/bundle/
```

Only `.deb` is enabled in `tauri.conf.json`. The other targets
(`.AppImage`, `.msi`/NSIS, `.app`, `.dmg`) are a one-line change to
`bundle.targets`, but none of them has been built or tested here.

### Test and check

```sh
cargo test  --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
npm run typecheck                                    # tsc --noEmit
npm test                                             # vitest
xvfb-run -a scripts/verify-isolation.py              # the isolation guarantee
```

The last one is the only check that exercises the **engine**. The Rust suite
can prove two workspaces get two directories; it cannot prove WebKitGTK keeps
their cookies apart, and that is the entire product. Run it after any change
to profiles, webview construction, or the dependency versions — a wry or
WebKitGTK upgrade is exactly the kind of thing that could silently collapse
every tab into one cookie jar.

Set `WB_LOG=debug` for backend logging.

---

## Architecture

```
odobro/
├── src/                       React + TypeScript chrome
│   ├── components/            shell UI and the component library
│   │   └── ui/                design-system primitives
│   ├── state/                 store, commands, shortcuts, theme, layout reporter
│   ├── plugins/               contribution rendering + `when` evaluation
│   ├── lib/                   typed IPC bindings, formatting helpers
│   ├── styles/globals.css     the design system: tokens, themes, primitives
│   └── types/                 mirrors of the Rust wire types
│
└── src-tauri/                 Rust backend
    ├── build.rs               application ACL — every command is permissioned
    ├── capabilities/          chrome.json (trusted) · content.json (untrusted)
    └── src/
        ├── workspace/         records + persistence
        ├── profiles/          isolated profiles and the platform matrix
        ├── tabs/              in-memory registry + restore stack
        ├── webview/           multi-webview host, layout, history, content bridge
        ├── session/           explicit JSON save/load
        ├── settings/          global preferences
        ├── storage/           SQLite connection + migrations
        ├── window/            title, geometry, event wiring
        ├── metrics/           subscriber-gated resource sampling
        ├── plugins/           contribution registry
        └── commands/          the IPC adapter layer
```

### How the window is composed

One OS window contains a **chrome webview** (the local React UI) and one
**content webview per tab**:

```
┌──────────────────────────────────────────────┐
│ chrome  (local React UI, full window, z=0)   │
│ ┌────┬───────────────────────────────────┐   │
│ │rail│ content-<tab-id>   (remote, z=1)  │   │
│ │    │ content-<tab-id>   (hidden)       │   │
│ └────┴───────────────────────────────────┘   │
└──────────────────────────────────────────────┘
```

Content webviews are **native sibling views, not iframes**. That is what makes
real isolation possible — each one is constructed against its own data store —
and it has two consequences the code has to handle explicitly:

- They paint *above* the chrome webview, so opening a dialog first hides the
  content layer (`webview_set_content_visible`).
- They are positioned by the backend in logical pixels, not by CSS. The chrome
  measures its own regions and reports insets (`webview_set_layout`), so a
  sidebar toggle or window resize moves the pages correctly.

Inactive tabs are hidden rather than destroyed, so switching is instant and
does not lose page state.

**Placement is not portable.** On Windows and macOS a child webview is a
positioned native subview and Tauri's `set_position`/`set_size` do what they
say. On Linux they are silently ignored: `tauri-runtime-wry` builds every
webview into the window's default `GtkBox`, and wry only applies bounds when
the parent is a `GtkFixed`. Packed into a box the webviews do not overlap at
all — they stack and split the window, chrome on top and page underneath.

`webview/gtk_layout.rs` therefore re-parents them onto a `GtkLayout` of its own
and drives the geometry from GTK's allocation. Two details there are
load-bearing and easy to get wrong:

- The canvas is a `GtkLayout`, not a `GtkFixed`, because a `GtkFixed`
  propagates its children's size requests up into the window's minimum size.
  Sizing a child to the window then makes the window grow by the height of its
  title bar, every frame, without limit.
- Geometry comes from the canvas allocation rather than the window size, and
  is applied from an idle callback rather than from inside the allocation pass
  — otherwise every page ends up one resize behind.

### Keyboard shortcuts across the boundary

When a page has focus, the chrome webview receives no key events. On Linux, a
native GTK `key-press-event` handler on each content view catches the chords
the shell owns *before* WebKit forwards the event to the page — which is what
makes shortcuts work even on engine error pages ("Connection refused"), where
injected scripts never run. A script injected into every content webview does
the same job on the other platforms; when the native handler consumes a chord
the page never sees the event, so the two paths cannot double-fire. Everything
else belongs to the site. All paths resolve through the same command registry,
so a binding cannot work in one context and not the other.

This is why the backend enables an **application ACL** (`build.rs`): without
it, granting IPC to remote content would expose every command to every page.
With it, content webviews reach exactly two commands — `bridge_keydown` and
`bridge_page_state` — and nothing else.

---

## Isolation: what actually happens

**By default, every tab is its own incognito session.** Each tab's webview is
built with a private in-memory browsing context — its own cookies, cache and
storage, destroyed when the tab closes, never written to disk. This exists for
one very concrete reason: HTTP cookies ignore ports, so `localhost:9019` and
`localhost:9017` are the *same* cookie domain, and two Odoo instances both name
their cookie `session_id`. In any normal browser (or any shared profile) they
log each other out. Isolated tabs make the collision structurally impossible —
run Odoo 17, 18 and 19 side by side, one tab each.

A session save (`Ctrl+Shift+S`) captures URLs, titles and scroll — you pick
which tabs — and never cookies or logins, so reopening a saved session starts
clean by design.

Cookieless tabs have one consequence on **multi-database** Odoo servers: with
no session cookie and no `?db=` in the URL, Odoo answers with the database
selector (or a create-database form when a `dbfilter` hides everything).
Set **Settings → Database** to the database name and every navigation on the
workspace's own host gets `?db=<name>` appended automatically — fresh tabs
land on your database and go straight to its login page. URLs that already
carry a `db`, and other hosts browsed from the same workspace, are left alone.

**All browsing data is deleted when the app closes.** Profile directories are
wiped on exit and again at startup (which covers crashes), so nothing a page
stored ever survives into the next run. What *does* survive is configuration:
workspaces, preferences and saved sessions live in the app's own database and
are never touched by the wipe. A workspace's setup can also be saved to a file
and brought back with the **Save workspace** / **Import workspace** buttons at
the bottom of the rail — configuration only, never cookies.

A workspace can opt out of per-tab isolation via **Settings → Isolated tabs**
and switch to the conventional model instead: all its tabs share one profile
for the length of the run. For shared profiles, the per-workspace isolation
below applies.

There is no portable "profile" concept in the platform webviews, so each
workspace profile maps onto whichever primitive the platform provides.

| Platform | Mechanism | Isolates |
|---|---|---|
| Linux (WebKitGTK) | `data_directory` → dedicated `WebKitWebsiteDataManager` with its own data/cache dirs and cookie file | cookies, cache, localStorage, IndexedDB, service workers |
| Windows (WebView2) | `data_directory` → distinct `CoreWebView2Environment` user-data folder | same |
| macOS 14+ / iOS 17+ | `data_store_identifier` → distinct `WKWebsiteDataStore` | same |
| **macOS < 14** | none available — falls back to a non-persistent store | same |

No profile survives a restart on any platform — the wipe-on-close policy
deletes them all. See [`docs/profile-isolation.md`](docs/profile-isolation.md).

Both primitives are fixed at webview construction, so changing a workspace's
profile tears its webviews down and rebuilds them. That is exactly what "Reset
profile" does.

### Per-workspace settings and what each platform can enforce

Some settings have no portable Tauri API and are applied against the native
handle. The backend reports its own capabilities, and the settings UI disables
controls the platform cannot honour instead of showing a toggle that does
nothing.

| Setting | Linux | Windows | macOS |
|---|---|---|---|
| JavaScript on/off | yes | yes | no |
| Hardware acceleration | yes | no | no |
| Page cache | yes | no | no |
| Launch arguments | n/a | yes | n/a |
| User agent, zoom, DevTools, cache/cookie persistence | yes | yes | yes |

---

## Sessions

Sessions are plain JSON, one file per session, under
`<app-data>/sessions/<workspace-id>/<session-id>.json`. They contain URLs,
titles, pin state, scroll offsets and window geometry — **never** cookies,
tokens or any credential material, which an integration test asserts.

The "never autosave" rule is structural, not a convention: there is no autosave
path in the session module, tabs live in a registry with no storage backend at
all, and nothing calls `save` except a command originating from a user gesture.

`Export workspace` writes configuration only — no profile, no identity — so an
export is safe to commit to a repo or share with a colleague. Importing one
creates a **new** profile, so it can never carry a login.

**Erase everything** (the toolbar eraser) is an incognito-grade restart for one
workspace: the live engines are told to forget, every webview is destroyed —
the web processes die with them, taking session cookies, service workers and
in-memory caches — the profile directory is wiped, and you land on a fresh
start page. The closed-tab stack is dropped too, so `Ctrl+Shift+T` cannot
resurrect the session you just erased.

**The start page** is what a tab at `about:blank` shows: a chrome-rendered
page with a centred URL bar and a shortcut to the workspace home. Such a tab
owns no native webview at all — one is built on its first real navigation —
which is what makes the Home button and a post-erase workspace genuinely
weightless.

## Downloads

File downloads (a generated invoice PDF, a CSV export) land in `~/Downloads`
with the server-suggested name, deduplicated with ` (n)` suffixes. **PDFs open
in a new tab** of the same workspace — WebKitGTK ships a built-in PDF.js
viewer, and the point of printing a report is to look at it. Everything else
just stays in the download folder: nothing is handed to the OS opener, so no
other browser ever pops up over this one. A status-bar notice says where the
file went. Downloads work in isolated tabs too; only the *browsing* data is
ephemeral, a file you asked for is yours to keep.

---

## Performance notes

The stated goals were <300ms cold start and <80MB idle.

What the implementation does towards them:

- One `app_bootstrap` round trip returns everything the first frame needs
  rather than five separate calls.
- The window is created hidden and revealed once React has painted, so startup
  never flashes an unpainted rectangle.
- The migration check short-circuits on every launch after the first.
- No connection pool: a single SQLite handle behind a `Mutex`, because every
  query is a single-row lookup against a table with tens of rows.
- Resource sampling is **opt-in and subscriber-gated**. Nothing samples until
  the status bar asks, sampling stops when the last subscriber leaves, and it
  refreshes only this process rather than the whole process table.
- The injected content script uses event listeners and `requestAnimationFrame`
  coalescing — no timers, no polling.
- The layout reporter debounces and skips the IPC hop when nothing moved.
- Release profile: `lto`, `codegen-units = 1`, `opt-level = "s"`, `strip`.

Actual numbers depend heavily on the platform webview — WebKitGTK alone
typically resides well above 80MB with a page loaded — so treat 80MB as a
target for the shell, not a measured figure for the whole process tree. No
benchmark run is included; the status bar reports real memory and CPU so the
figure is observable rather than claimed.

---

## Documentation

- [`docs/architecture.md`](docs/architecture.md) — module boundaries, data flow, why the webview host is shaped the way it is
- [`docs/profile-isolation.md`](docs/profile-isolation.md) — the platform matrix in detail, and what "clear" vs "reset" actually delete
- [`docs/design-system.md`](docs/design-system.md) — tokens, type scale, spacing, component inventory
- [`docs/plugins.md`](docs/plugins.md) — contribution points, manifest format, and what remains to build

---

## Keyboard reference

| Chord | Action |
|---|---|
| `Ctrl+T` | New tab |
| `Ctrl+W` | Close tab |
| `Ctrl+Shift+T` | Reopen closed tab |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+L` | Focus address bar |
| `Alt+Enter` / `Alt+Tab` (in address bar) | Open the typed URL in a new tab — with `Ctrl+L`'s preselected URL this duplicates the page |
| `Ctrl+R` / `Ctrl+Shift+R` | Reload / hard reload |
| `Ctrl+=` (or `Ctrl++`) / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset — per tab, stepped through Chrome's zoom ladder |
| `Ctrl+F` | Find in page (WebKitGTK's own highlighter; Linux for now) |
| `f` / `F` | Vim keys: label every clickable element; type a label to click it (`F` opens links in a new tab) |
| `j` / `k` | Vim keys: scroll down / up |
| `d` / `u` | Vim keys: scroll half a page down / up |
| `gg` / `G` | Vim keys: jump to top / bottom |
| `i` / `Esc` (or `Ctrl+N`) | Vim keys: insert mode (page owns every key) / back to normal mode |

Vim keys are modal, like vim itself: `i` enters insert mode — every key
belongs to the page until `Esc` returns to normal mode, and a small badge
shows the mode. `Esc` also blurs a focused field (vim-style) but is never
swallowed, so pages that use it (Odoo closes dialogs with it) keep working;
`Ctrl+N` (or `Ctrl+Esc`) is the guaranteed escape hatch — it forces normal
mode and the page never sees it. Regardless of mode, keys never fire while an input,
textarea, select or rich-text field has focus. Scrolling follows the
page's real scroller (Odoo scrolls an inner container, not the document).
The whole layer can be turned off per workspace in Settings → Vim keys.
| `Ctrl+Shift+I` | Toggle DevTools |
| `Ctrl+.` | Toggle debug mode — reloads with `?debug=1` / `?debug=0` (Odoo convention). The toolbar bug icon does the same on click; double-clicking it toggles `?debug=assets` instead |
| `Ctrl+K` | Command palette |
| `Ctrl+1`…`Ctrl+9` | Switch workspace |
| `Ctrl+Shift+N` | New workspace |
| `Ctrl+Shift+S` | Sessions |
| `Ctrl+,` | Preferences |
| `Ctrl+B` | Toggle sidebar labels |

All bindings are overridable in Preferences → Shortcuts. On macOS, `Ctrl` reads
as `Cmd` except for `Ctrl+Tab`.
