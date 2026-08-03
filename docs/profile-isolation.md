# Profile isolation

The central claim of this app is that a workspace's browser data is invisible
to every other workspace. This document explains exactly how that is achieved,
where it is weaker than you might assume, and what each destructive action
actually deletes.

## The problem

There is no portable "profile" concept in the platform webviews. Each engine
exposes something *close*, and none of them expose the same thing:

- **WebKitGTK** has `WebKitWebsiteDataManager`, constructed with base data and
  cache directories plus a cookie file path.
- **WebView2** has `CoreWebView2Environment`, keyed on a user-data folder.
  Environments with different folders are fully separate.
- **WKWebView** had nothing until macOS 14, which added
  `WKWebsiteDataStore(forIdentifier:)`.

Tauri surfaces the first two through `WebviewBuilder::data_directory` and the
third through `WebviewBuilder::data_store_identifier`.

## The mapping

A workspace stores a `profile_id`, which is a UUID. That single value drives
both primitives:

| Platform | Primitive | Derived from the profile UUID |
|---|---|---|
| Linux | `data_directory` | `<app-data>/profiles/<uuid>/` |
| Windows | `data_directory` | `<app-data>/profiles/<uuid>/` |
| macOS 14+ / iOS 17+ | `data_store_identifier` | the UUID's 16 raw bytes |
| macOS < 13 … 13 | *unavailable* | falls back to a non-persistent store |

Using the same UUID for both means a profile has one identity regardless of
platform, and `ProfileHandle::data_store_identifier()` is just
`*uuid.as_bytes()`.

## What is isolated

On every supported platform, all of it:

- cookies
- HTTP cache
- `localStorage` and `sessionStorage`
- IndexedDB
- service workers and their caches
- origin-scoped permissions and quota

This is not a partial or best-effort split — it is the engine's own notion of a
data store, which is the same mechanism a normal browser uses to separate
profiles.

## Where it is weaker than you might assume

### macOS below Sonoma (14)

`WKWebsiteDataStore(forIdentifier:)` does not exist. wry has no hook to point
WKWebView at a private persistent store, so the workspace is built with a
**non-persistent** store instead.

The consequence is precise: **isolation still holds** — nothing is shared with
any other workspace, or with Safari — but nothing reaches disk, so every login
is lost when the app closes.

The app does not hide this. `Persistence::EphemeralByPlatform` propagates from
`ProfileManager` up through `app_bootstrap`, and both the status bar and the
workspace settings pane state it in plain language.

### Profiles are bound at construction

Neither primitive can be changed on a live webview. Anything that changes a
workspace's storage identity — resetting the profile, switching persistence on
or off, changing the user agent — therefore **destroys and rebuilds** the
workspace's webviews. `rebuild_workspace_webviews` does this deliberately, and
the settings pane says so on the affected fields.

### One process, many stores

All webviews live in one OS process. The *storage* is isolated; the *process*
is not. A renderer exploit that escapes the sandbox is not contained by a data
store boundary. This app is a convenience and privacy tool, not a security
sandbox, and should not be relied on as one.

### Extra browser arguments

`launch_args` maps to WebView2's `additional_browser_args` and has no
equivalent on the other engines. Passing arguments that alter storage
behaviour can undermine isolation; the field is Windows-only and marked as such
in the UI.

## What each destructive action deletes

Three actions sound similar and do different things. The distinction matters
enough to be worth stating precisely.

### Clear session data (`profile_clear_data`)

1. Calls `clear_all_browsing_data()` on every live webview of the workspace, so
   the running pages lose their cookies immediately rather than at next launch.
2. Deletes the profile directory.
3. Recreates it empty.

Tabs stay open. The workspace keeps the same `profile_id`. You are signed out.

Caveat: the engine holds open handles into that directory and may rewrite some
files after step 2. Anything it rewrites belongs to a session already
invalidated by step 1, but this is why a full reset exists.

### Reset profile (`profile_reset`)

1. Closes every tab and destroys every webview in the workspace.
2. Rotates the workspace to a **brand-new** `profile_id`.
3. Purges the old profile directory.
4. Creates the new one, then re-activates the workspace.

The workspace keeps its name, home page, icon and settings. Everything else is
gone. Because the new store never existed before, there is no possibility of a
stale handle resurrecting anything — this is the guarantee `clear` cannot make.

### Delete workspace (`workspace_delete`)

1. Closes every tab and destroys every webview.
2. Deletes the workspace row.
3. Purges the profile directory.
4. Purges every saved session for the workspace.

The ordering in all three is deliberate: **webviews die before the filesystem
is touched.** Reversing it lets a running engine rewrite files as they are
being deleted.

## Orphan collection

Profile directories can outlive their workspace — after a reset, or after a
crash between deleting a workspace row and removing its data. `AppState::
sweep_orphan_profiles` runs once at startup, lists every directory under
`profiles/` whose name parses as a UUID and is not referenced by a live
workspace, and removes it.

Directories that do not look like something this app created are left alone, so
pointing the app at a shared directory cannot cause collateral deletion.

## On-disk layout

```
<app-data>/
├── workspaces.db          workspace records, preferences, plugin state
├── sessions/
│   └── <workspace-id>/
│       └── <session-id>.json
└── profiles/
    └── <profile-id>/      the engine's own data store — never read by this app
```

Configuration and browser data are sibling trees, never interleaved. You can
delete `profiles/` entirely and keep every workspace, session and preference —
an integration test asserts this.

`<app-data>` resolves to:

| Platform | Path |
|---|---|
| Linux | `~/.local/share/dev.workspacebrowser.app/` |
| Windows | `%APPDATA%\dev.workspacebrowser.app\` |
| macOS | `~/Library/Application Support/dev.workspacebrowser.app/` |

## Verification

`src-tauri/tests/isolation.rs` asserts the guarantees directly:

- two workspaces on the same URL get distinct directories and distinct data
  store identifiers, and writes to one are invisible to the other
- deleting a workspace removes only its own data
- resetting produces an empty profile while preserving the workspace's identity
- the startup sweep reclaims orphans and spares live profiles
- an exported workspace contains neither the profile id nor the workspace id
- a saved session contains no credential material
- ordinary browsing never writes a session file
- configuration and browser data live in separate trees
