# Design system

The reference points are Ghostty, LazyGit, Warp, JetBrains and Obsidian — tools
that look like tools. Not Chrome, and not a 2018 Electron app.

Everything below is implemented in `src/styles/globals.css` and
`src/components/ui/`. This document is the rationale; the CSS is the source of
truth.

## Principles

**Density over comfort.** Chrome heights are fixed and small. The page gets the
pixels. Nothing in the shell is taller than it needs to be.

**Two greys and one accent.** Depth comes from a 1px border and one surface
step, never from a stack of shadows or a gradient. If two things need
separating, a line does it.

**Motion is feedback.** 120ms on hover and press, 160ms on panels, nothing on
layout. Every transition names a property; nothing transitions `all`.

**Semantic tokens only.** No component names a hex value. A theme switch is a
class toggle, and recolouring the app is one CSS variable assignment.

**Dark first.** The light theme is a real theme with its own values, not an
inversion of the dark one.

## Colour

Two layers: raw values on `:root` / `.dark`, bridged into Tailwind utilities via
`@theme inline` so a theme switch never swaps a stylesheet.

### Surfaces

| Token | Utility | Dark | Light | Used for |
|---|---|---|---|---|
| `--wb-base` | `bg-base` | `#0F1115` | `#FFFFFF` | window background |
| `--wb-surface` | `bg-surface` | `#14161B` | `#F6F7F9` | rail, tab strip, toolbar, status bar |
| `--wb-raised` | `bg-raised` | `#1A1D24` | `#FFFFFF` | active tab, hover, menus |
| `--wb-overlay` | `bg-overlay` | `#1F232C` | `#FFFFFF` | dialogs, palette |
| `--wb-sunken` | `bg-sunken` | `#101216` | `#EEF0F3` | inputs, wells |

### Lines

| Token | Utility | Dark | Light | Used for |
|---|---|---|---|---|
| `--wb-border-subtle` | `border-line-subtle` | `#1E222A` | `#EAECEF` | separators between chrome regions |
| `--wb-border` | `border-line` | `#2A2F3A` | `#DDE1E6` | inputs, cards, dialogs |
| `--wb-border-strong` | `border-line-strong` | `#3A4150` | `#C3C9D1` | hover, switch track |

### Text

| Token | Utility | Dark | Light | Used for |
|---|---|---|---|---|
| `--wb-text` | `text-fg` | `#E4E7EC` | `#14161B` | primary |
| `--wb-text-secondary` | `text-fg-secondary` | `#9BA3B0` | `#566072` | labels, inactive tabs |
| `--wb-text-muted` | `text-fg-muted` | `#6B7280` | `#8A93A2` | hints, status bar, metadata |

### Accent and status

`--wb-accent` defaults to `#5B8DEF` (dark) / `#2F6BE0` (light) and is
overridable globally *and per workspace*. `applyTheme` also derives
`--wb-accent-hover` and picks a readable `--wb-accent-text` by relative
luminance, so a user-chosen accent never produces unreadable button text.

`--wb-accent-subtle` uses `color-mix`, so a workspace's tint stays correct
against either theme without a second token.

Status: `--wb-success`, `--wb-warning`, `--wb-danger`, each with a `-subtle`
companion for backgrounds.

## Typography

| Token | Size / line | Used for |
|---|---|---|
| `text-micro` | 11 / 14 | status bar, keyboard chips, URL readout, hints |
| `text-small` | 12 / 16 | tabs, labels, menu items, buttons |
| `text-base` | 13 / 18 | body default |
| `text-md` | 14 / 20 | dialog titles |
| `text-lg` | 16 / 22 | first-run heading |
| `text-xl` | 20 / 26 | reserved |

**Sans**: Inter, falling back to the platform UI stack.
**Mono**: JetBrains Mono, falling back through SF Mono / Cascadia / Fira to
`ui-monospace`.

Monospace is not decoration — it marks machine-owned text: URLs, profile ids,
paths, key chords, plugin ids. If a human wrote it, it is sans.

## Spacing

A 4px base with 2px half-steps, because 28px and 36px chrome cannot be padded on
a pure 4px grid without wasting a row. In practice: `0.5` (2px), `1` (4px),
`1.5` (6px), `2` (8px), `2.5` (10px), `3` (12px), `4` (16px), `5` (20px),
`6` (24px).

## Geometry

Chrome heights are tokens because the backend positions native webviews against
them — changing a value here moves real webviews.

| Token | Value |
|---|---|
| `--wb-rail-width` | 52px |
| `--wb-rail-width-expanded` | 208px |
| `--wb-tabstrip-height` | 36px |
| `--wb-toolbar-height` | 28px |
| `--wb-statusbar-height` | 24px |
| `--wb-addressbar-height` | 30px |

Radii: `3px` / `5px` / `8px` / `12px`. Small, because large radii at this
density read as bubbly.

## Motion

`--wb-ease: cubic-bezier(0.2, 0, 0.13, 1)` — a fast out-slow-in curve with no
overshoot.

| Duration | Applied to |
|---|---|
| 120ms | hover, press, focus, opacity |
| 160ms | rail expand/collapse, dialogs |
| none | anything that moves layout |

`prefers-reduced-motion` collapses every duration to 0.01ms globally.

## Component inventory

### Primitives (`src/components/ui/`)

| Component | Variants |
|---|---|
| `Button` | `primary` · `secondary` · `ghost` · `danger` × `sm` · `md` · `lg` · `icon` · `icon-lg` |
| `Input`, `Textarea` | single-height 28px; textarea is monospace |
| `Dialog` | overlay, header, body, footer, `sm`/`md`/`lg` widths |
| `Switch` | 28×16, thumb 12 |
| `Select` | trigger + portalled content, check indicator |
| `Tooltip` | 400ms delay, 200ms skip window |
| `Field` | label + hint + control row, with an `unsupported` state |
| `SectionTitle` | 11px uppercase, 0.08em tracking |
| `Kbd` | key chips; collapses to glyphs on macOS |

`ghost` is the workhorse: nearly every chrome control is a ghost icon button,
because a filled button in a 28px toolbar reads as clutter.

### Shell

| Component | Height / width | Notes |
|---|---|---|
| `WorkspaceRail` | 52 / 208px | drag to reorder, 2px active marker, initials-or-emoji glyph |
| `TabStrip` | 36px | 176px tabs, 36px when pinned, top-edge accent line |
| `Toolbar` | 28px | six actions, then the address bar, then workspace actions |
| `AddressBar` | inline | collapsed readout by default; expands on `Ctrl+L` |
| `StatusBar` | 24px | profile, cache state, network, CPU/memory, engine |
| `CommandPalette` | modal | fuzzy match over commands and workspaces |
| `FirstRun` / `NoTabs` | fill | two distinct empty states |

## Notable decisions

**The address bar is collapsed by default.** It shows a compact origin readout
with the path dimmed, and expands into an input on `Ctrl+L` with the URL
preselected. The URL is a developer tool, not a permanent fixture. A preference
pins it open for people who disagree.

**Tabs have no favicon slot.** One 12px status slot carries three states —
loading spinner, error dot, pin glyph — which is more information than a favicon
in less space.

**The active tab is marked with a top-edge line, not a raised shape.** No
skeuomorphic browser tab silhouette.

**Pinned tabs collapse to a square** and are held at the front by the backend, so
a drag cannot interleave them with unpinned tabs.

**The workspace glyph is deterministic.** An emoji if the icon looks like one,
otherwise initials over the workspace accent. A workspace looks the same every
launch without anyone choosing an icon.

**Chrome is not selectable.** `user-select: none` on `body`, with a
`.wb-selectable` opt-in for URLs, paths and profile ids — the things worth
copying.

**Focus is always visible and always the accent.** Developer tools get driven
from the keyboard; an invisible focus ring is a bug, not a style.

**Unsupported settings are disabled with the reason stated.** The backend reports
what the running platform can enforce, and `Field`'s `unsupported` prop renders
it. A toggle that silently does nothing is worse than no toggle.
