# Architecture

## Shape

```
┌─────────────────────────── shell window ────────────────────────────┐
│                                                                     │
│  chrome webview  (local, trusted, React)                            │
│  ┌──────┬────────────────────────────────────────────────────────┐  │
│  │      │  tab strip · toolbar                                   │  │
│  │ rail ├────────────────────────────────────────────────────────┤  │
│  │      │                                                        │  │
│  │      │   ← content webviews are positioned into this rect     │  │
│  │      │     by the backend; React draws nothing here           │  │
│  │      │                                                        │  │
│  │      ├────────────────────────────────────────────────────────┤  │
│  │      │  status bar                                            │  │
│  └──────┴────────────────────────────────────────────────────────┘  │
└─────────────────────────────────────────────────────────────────────┘
```

The chrome webview renders the entire UI and occupies the whole window. Content
webviews are native child views layered on top of the content region — one per
tab, all but the active one hidden.

## Why native child webviews rather than iframes

An iframe cannot have its own cookie jar. Profile isolation is the product, so
tabs have to be real webviews, built individually against their own data store.
Two consequences follow, and most of the non-obvious code in `webview/` exists
to handle them.

### 1. Native views paint above the chrome

A modal rendered in React is invisible while a content webview covers the same
rectangle. The store therefore inverts the content layer whenever an overlay
opens:

```
setOverlay(overlay)  →  ipc.webview.setContentVisible(overlay.kind === 'none')
```

This is centralised in one place in `state/store.ts` so no individual dialog can
forget to do it, and restoring visibility re-asserts which single tab is on top.

### 2. CSS cannot lay them out

The backend positions content webviews in logical pixels. Rather than
hard-coding the chrome geometry in two places, the frontend **measures** the
regions it rendered (`[data-region="rail"]`, `tabstrip`, `toolbar`, `statusbar`)
and reports the resulting insets. `useChromeLayout` does this on mount, on
`ResizeObserver` callbacks and on window resize, debounced, skipping the IPC hop
when nothing moved.

Measuring rather than assuming matters because the rail animates its width; a
constant would desync for the length of every transition.

## Data flow

The backend is the source of truth. Commands return a snapshot; the frontend
writes it. There is no optimistic mutation for anything whose real state lives
in a native webview.

```
user gesture
   → command in state/commands.ts
   → typed binding in lib/ipc.ts
   → #[tauri::command] in commands/
   → domain module (workspace / tabs / session / profiles)
   → TabsSnapshot returned  AND  emitted on wb://tabs
   → store writes it
```

Navigation, title changes and scroll reports originate in the backend
(`on_navigation`, `on_page_load`, `on_document_title_changed`, and the injected
bridge), so the frontend subscribes to `wb://tabs` rather than polling.

The one exception is workspace reordering, which is a drag gesture: snapping
back for a round trip would feel broken, so the UI leads and reconciles, rolling
back on error.

## Module boundaries

| Module | Owns | Deliberately does not know about |
|---|---|---|
| `storage` | SQLite connection, migrations | anything domain-specific |
| `workspace` | records, validation, CRUD | webviews, tabs |
| `profiles` | profile directories, the platform matrix | workspaces |
| `tabs` | in-memory registry, restore stack, ordering | webviews, persistence |
| `webview` | placement, navigation, devtools, the bridge | the tab registry's schema |
| `session` | explicit JSON save/load | live tabs (it takes `&[Tab]`) |
| `settings` | global preferences | everything else |
| `metrics` | sampling | webviews (`webview_count` is passed in) |
| `plugins` | contribution registry | how contributions render |
| `window` | title, geometry, event wiring | domain state |
| `commands` | the IPC adapter | business logic |

The pattern throughout: domain modules are pure enough to unit test without a
windowing runtime. `WebviewHost::focus` takes an explicit list of sibling tab
ids rather than reaching into `TabRegistry`, which is why the host has no
dependency on the tab schema and the registry has 30 tests that run in
microseconds.

## State

There are no global mutable statics. `AppState` is built once in `run()` and
handed to Tauri's managed-state container. Interior mutability is confined to
components, each picking the narrowest lock that works:

| Component | Lock | Why |
|---|---|---|
| `Database` | `Mutex<Connection>` | rusqlite `Connection` is `Send`, not `Sync`; every query is a single-row lookup so contention is not real |
| `TabRegistry` | `RwLock<HashMap<..>>` | reads (rendering, resolving a shortcut) vastly outnumber writes |
| `NavHistory` | `RwLock<HashMap<..>>` | same |
| `WebviewHost::content_visible` | `AtomicBool` | a single flag |
| `MetricsCollector` | `AtomicU64` + `AtomicBool` | a counter and a run flag |
| `AppState::active_workspace` | `RwLock<Option<String>>` | read on nearly every command |

`NavHistory` recovers from a poisoned lock rather than propagating, because
history is advisory UI state — a panic elsewhere should grey out the back
button, not fail the navigation.

## Navigation history

Neither Tauri nor wry exposes `canGoBack`/`canGoForward`, and asking the page
(`history.length`) cannot reveal our *position* in the stack. The backend keeps
its own cursor, fed by the navigation callback.

The subtlety is that a traversal we initiate produces a navigation callback that
must not be recorded as a new entry, or the cursor could never move backwards.
`NavHistory::expect_traversal` arms a one-shot suppression flag for exactly that
case. Reloads of the same URL do not push duplicates, a fresh navigation
truncates the forward stack, and the whole thing is bounded at 100 entries.

Known limitation: in-page SPA route changes reach the injected bridge but not
the native navigation callback on all platforms, so the cursor tracks document
navigations more reliably than `pushState` churn.

## Hard reload

`location.reload(true)` has been a no-op in every engine for years, and neither
WebKitGTK nor WebView2 exposes "reload ignoring cache" through wry.

So hard reload **destroys and rebuilds the webview** at the same URL. That is
the only approach that genuinely guarantees a fresh document, an empty memory
cache and no bfcache — which is what a developer pressing `Ctrl+Shift+R`
actually wants. The profile, and therefore the login, is preserved.

## Security model

Content webviews load untrusted remote pages and need IPC for the keyboard
bridge. Tauri does **not** permission-gate `#[tauri::command]` functions by
default, so granting IPC to remote origins would have exposed every command —
including `workspace_delete` and `profile_reset` — to every page.

`build.rs` therefore declares an application ACL via
`AppManifest::commands(...)`. That flips `has_app_acl` on, which means each
command must be explicitly referenced by a capability:

- **`capabilities/chrome.json`** — `local: true`, scoped to the `chrome`
  webview. Full command surface. No remote origin can match it.
- **`capabilities/content.json`** — scoped to `content-*` webviews with a
  `remote` URL list. Grants exactly `bridge_keydown` and `bridge_page_state`.

The blast radius of a hostile page is therefore: it can spam two commands. The
backend additionally verifies the reported `tabId` belongs to a live tab, so a
page cannot address a tab in another workspace, and unknown shortcut ids are
dropped rather than forwarded.

The injected bridge also matches only the chords the shell owns, so `Ctrl+C`,
`Ctrl+F` and a web app's own bindings are never stolen.

## Startup path

1. `run()` initializes tracing.
2. `setup` resolves the app data dir and builds `AppState` (opens SQLite,
   applies migrations, loads plugins).
3. Orphaned profiles are swept.
4. The shell window is created **hidden**, with the chrome webview attached.
5. React mounts and calls `app_bootstrap`, which returns workspaces,
   preferences, contributions, native capabilities and platform info in one
   round trip — and reveals the window.
6. The last active workspace is activated, which builds its content webviews.

Creating the window hidden and revealing it from `app_bootstrap` is what removes
the unpainted-white-rectangle flash that naive webview apps open with.
