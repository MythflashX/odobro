# Plugins

## What exists and what does not

**Implemented — the contribution registry.** Manifests are parsed, validated,
namespaced and persisted. Contributions flow to the frontend and render into
the UI slots. Enabling and disabling works and survives a restart.

**Not implemented — the host.** Nothing executes plugin code. `manifest.entry`
is recorded and never loaded. Contributions therefore appear but are marked
inert: `PluginRecord::executable` is `false`, the palette shows a `no host`
badge, and invoking a plugin command says so rather than doing nothing.

This split is deliberate. The extensibility requirement was that a plugin can
add toolbar buttons, context menu items, sidebar panels, commands and
keybindings **without modifying the core** — that constraint is a matter of
where the seams are, and the seams are in place and tested. Executing untrusted
third-party code is a separate problem with its own security design, sketched
at the end.

## The model

Everything routes through a **command id**. A plugin defines behaviour once and
surfaces it in as many places as it likes.

| Contribution point | Renders into |
|---|---|
| `commands` | the command palette — and the target of every other point |
| `toolbarItems` | the toolbar, right of the built-in actions |
| `contextMenuItems` | tab, workspace and page context menus |
| `sidebarPanels` | the rail, below the workspace list |
| `statusItems` | the status bar |
| `keybindings` | the shortcut layer |

## Manifest

```json
{
  "id": "acme.devtools",
  "name": "Acme DevTools",
  "version": "1.0.0",
  "description": "Adds a request inspector and a cache-busting reload.",
  "author": "Acme",
  "entry": "index.js",

  "contributes": {
    "commands": [
      { "id": "bust-cache", "title": "Reload Without Cache", "category": "Navigation", "icon": "zap" },
      { "id": "inspect",    "title": "Inspect Requests" }
    ],
    "toolbarItems": [
      { "command": "bust-cache", "icon": "zap", "tooltip": "Reload without cache",
        "placement": "primary", "when": "hasActiveTab" }
    ],
    "contextMenuItems": [
      { "command": "inspect", "target": "tab", "group": "debug" }
    ],
    "sidebarPanels": [
      { "id": "requests", "title": "Requests", "icon": "activity", "entry": "panel.html" }
    ],
    "statusItems": [
      { "id": "request-count", "command": "inspect", "placement": "secondary" }
    ],
    "keybindings": [
      { "command": "bust-cache", "key": "Ctrl+Alt+R" }
    ]
  }
}
```

A runnable copy lives at `src/plugins/registry.ts` as `EXAMPLE_MANIFEST`.

## Validation rules

Enforced by `PluginManifest::normalized()`, each with a test:

**Ids are lowercase alphanumerics, dots and dashes**, at most 64 characters.

**Reserved prefixes are refused**: `core.`, `workspace.`, `tab.`, `session.`,
`nav.`. A plugin cannot shadow a core command.

**Every contribution is namespaced** to `<plugin-id>.<command-id>`, and every
reference is rewritten to match. Two plugins can both define `refresh` without
colliding. Namespacing is idempotent, so a manifest can be re-normalized safely.

**Dangling references are rejected.** A toolbar item pointing at a command the
plugin never declared fails the whole manifest rather than rendering a dead
button.

**Disabled plugins contribute nothing** — but stay listed, so they can be turned
back on.

**Merged contributions are deterministically ordered** by plugin id, so the
toolbar does not shuffle between launches.

## `when` clauses

Contributions can be conditional on the same context the core commands use:
`hasActiveTab`, `hasWorkspace`, `canGoBack`, `canGoForward`, `hasClosedTabs`,
`devtoolsAllowed`.

The grammar is context keys, `!` negation, `&&` and `||`. Nothing more.

`evaluateWhen` is a hand-written evaluator, not `eval`. A manifest is untrusted
input; `eval` here would be a remote code execution hole dressed up as a
feature. An unknown key evaluates to `false`, and a hostile clause evaluates to
`false` rather than running — there is a test asserting exactly that.

## Where the seams are

Adding a contribution point means one selector in `src/plugins/registry.ts` and
one consumer in the component that owns the surface. Adding a *plugin* means no
core change at all.

- `state/commands.ts` merges core and contributed commands into one list. The
  palette, the shortcut layer and the toolbar all read that list.
- `state/shortcuts.ts` applies plugin keybindings **last**, and only into slots
  that are still free, so a plugin cannot silently steal a chord the user
  relies on.
- `plugins/registry.ts` filters each surface's slice and evaluates `when`.

## What a host would need

The intended shape, for whoever builds it:

1. **One sandboxed webview per plugin**, off-screen, loading `manifest.entry`
   from a plugin directory under app data. Same isolation machinery the content
   webviews already use.
2. **A narrow capability**, exactly as `capabilities/content.json` does for
   remote pages — a plugin should reach a plugin API, not the app's command
   surface.
3. **A `plugin_invoke` command** routing a command id to its owning plugin
   webview and awaiting a reply.
4. **A permissions prompt** at install time, declared in the manifest, so
   "read the current URL" and "navigate the active tab" are distinguishable.
5. **Sidebar panel rendering** as a further child webview positioned into the
   rail — the same `add_child` + insets mechanism tabs already use.

Steps 1, 2 and 5 reuse infrastructure that exists. Step 4 is the real design
work, and is why the host is not built here rather than half-built.
