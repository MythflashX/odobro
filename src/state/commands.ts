/**
 * The command registry.
 *
 * Everything the user can trigger is a command with a stable id. The toolbar,
 * the context menus, the palette and the keyboard layer all resolve through
 * this one table — which is exactly the seam a plugin needs: contributing a
 * command makes it invocable from every surface at once, with no core change.
 *
 * Core command ids are prefixed `core.` / `tab.` / `workspace.` / `nav.` /
 * `session.`, which the backend reserves so a plugin cannot shadow them.
 */

import type { LucideIcon } from 'lucide-react'
import {
  ArrowLeft,
  ArrowRight,
  Bug,
  Code2,
  Copy,
  Eraser,
  FolderInput,
  FolderOutput,
  Home,
  Pin,
  Plus,
  RotateCcw,
  RotateCw,
  Save,
  Settings,
  SquareStack,
  TextSearch,
  Trash2,
  X,
  ZoomIn,
  ZoomOut,
} from 'lucide-react'

import { useApp, activeTab, activeWorkspace } from './store'
import * as ipc from '@/lib/ipc'
import { toggleDebugUrl } from '@/lib/utils'

export interface CommandContext {
  hasActiveTab: boolean
  hasWorkspace: boolean
  canGoBack: boolean
  canGoForward: boolean
  hasClosedTabs: boolean
  devtoolsAllowed: boolean
}

export interface Command {
  id: string
  title: string
  category: 'Tab' | 'Navigation' | 'Workspace' | 'Session' | 'View' | 'Application' | 'Plugin'
  /** Accelerator in portable notation; rendered per platform by `Kbd`. */
  accelerator?: string
  icon?: LucideIcon
  /** Keeps a command out of the palette when it is not currently meaningful. */
  enabled?: (ctx: CommandContext) => boolean
  run: () => void | Promise<void>
  /** True for commands contributed by a plugin with no host to execute them. */
  inert?: boolean
}

/** Reads the live context the `enabled` predicates are evaluated against. */
export function readContext(): CommandContext {
  const state = useApp.getState()
  const tab = activeTab(state)
  const workspace = activeWorkspace(state)
  const snapshot = state.activeWorkspaceId
    ? state.tabsByWorkspace[state.activeWorkspaceId]
    : undefined

  return {
    hasActiveTab: Boolean(tab),
    hasWorkspace: Boolean(workspace),
    canGoBack: Boolean(tab?.canGoBack),
    canGoForward: Boolean(tab?.canGoForward),
    hasClosedTabs: (snapshot?.closedCount ?? 0) > 0,
    devtoolsAllowed: Boolean(workspace?.settings.devtools),
  }
}

const requireTab = (ctx: CommandContext) => ctx.hasActiveTab
const requireWorkspace = (ctx: CommandContext) => ctx.hasWorkspace

/**
 * Per-tab zoom, stepped through the ladder Chrome uses. The webview owns the
 * real value; this map only remembers where stepping left off, so a
 * workspace-settings zoom change can make it stale — the next step simply
 * re-anchors from here rather than from the settings value.
 */
const ZOOM_LADDER = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5]
const tabZoom = new Map<string, number>()

function stepZoom(direction: 1 | -1 | 0) {
  const state = useApp.getState()
  const tab = activeTab(state)
  // The start page has no webview behind it, so there is nothing to zoom.
  if (!tab || tab.url === 'about:blank') return
  const base = activeWorkspace(state)?.settings.zoom ?? 1
  const current = tabZoom.get(tab.id) ?? base

  let next = base
  if (direction === 1) {
    next = ZOOM_LADDER.find((z) => z > current + 0.001) ?? ZOOM_LADDER[ZOOM_LADDER.length - 1]!
  } else if (direction === -1) {
    next = [...ZOOM_LADDER].reverse().find((z) => z < current - 0.001) ?? ZOOM_LADDER[0]!
  }

  tabZoom.set(tab.id, next)
  void ipc.webview.setZoom(tab.id, next).catch(() => {})
  state.notify('info', `Zoom ${Math.round(next * 100)}%`)
}

/** Navigates the active tab with its debug flag toggled — see `toggleDebugUrl`. */
function toggleDebug(mode: '1' | 'assets') {
  const state = useApp.getState()
  const tab = activeTab(state)
  if (!tab) return
  const url = toggleDebugUrl(tab.url, mode)
  if (!url) {
    state.notify('info', 'Debug mode needs an http(s) page')
    return
  }
  return state.navigate(url)
}

/** Commands built into the shell. */
export const CORE_COMMANDS: Command[] = [
  /* ---- tabs ---- */
  {
    id: 'tab.new',
    title: 'New Tab',
    category: 'Tab',
    accelerator: 'Ctrl+T',
    icon: Plus,
    enabled: requireWorkspace,
    run: () => useApp.getState().openTab(),
  },
  {
    id: 'tab.close',
    title: 'Close Tab',
    category: 'Tab',
    accelerator: 'Ctrl+W',
    icon: X,
    enabled: requireTab,
    run: () => {
      const tab = activeTab(useApp.getState())
      if (tab) return useApp.getState().closeTab(tab.id)
    },
  },
  {
    id: 'tab.restore',
    title: 'Reopen Closed Tab',
    category: 'Tab',
    accelerator: 'Ctrl+Shift+T',
    icon: RotateCcw,
    enabled: (ctx) => ctx.hasClosedTabs,
    run: () => useApp.getState().restoreTab(),
  },
  {
    id: 'tab.duplicate',
    title: 'Duplicate Tab',
    category: 'Tab',
    icon: Copy,
    enabled: requireTab,
    run: () => {
      const tab = activeTab(useApp.getState())
      if (tab) return useApp.getState().duplicateTab(tab.id)
    },
  },
  {
    id: 'tab.pin',
    title: 'Pin / Unpin Tab',
    category: 'Tab',
    icon: Pin,
    enabled: requireTab,
    run: () => {
      const tab = activeTab(useApp.getState())
      if (tab) return useApp.getState().setTabPinned(tab.id, !tab.pinned)
    },
  },
  {
    id: 'tab.next',
    title: 'Next Tab',
    category: 'Tab',
    accelerator: 'Ctrl+Tab',
    enabled: requireTab,
    run: () => cycleTab(1),
  },
  {
    id: 'tab.previous',
    title: 'Previous Tab',
    category: 'Tab',
    accelerator: 'Ctrl+Shift+Tab',
    enabled: requireTab,
    run: () => cycleTab(-1),
  },

  /* ---- navigation ---- */
  {
    id: 'nav.back',
    title: 'Back',
    category: 'Navigation',
    accelerator: 'Alt+Left',
    icon: ArrowLeft,
    enabled: (ctx) => ctx.canGoBack,
    run: () => useApp.getState().goBack(),
  },
  {
    id: 'nav.forward',
    title: 'Forward',
    category: 'Navigation',
    accelerator: 'Alt+Right',
    icon: ArrowRight,
    enabled: (ctx) => ctx.canGoForward,
    run: () => useApp.getState().goForward(),
  },
  {
    id: 'nav.reload',
    title: 'Reload',
    category: 'Navigation',
    accelerator: 'Ctrl+R',
    icon: RotateCw,
    enabled: requireTab,
    run: () => useApp.getState().reload(),
  },
  {
    id: 'nav.hardReload',
    title: 'Hard Reload',
    category: 'Navigation',
    accelerator: 'Ctrl+Shift+R',
    icon: RotateCw,
    enabled: requireTab,
    run: () => useApp.getState().hardReload(),
  },
  {
    id: 'nav.home',
    title: 'Open Start Page',
    category: 'Navigation',
    icon: Home,
    enabled: requireTab,
    run: () => useApp.getState().goHome(),
  },
  {
    id: 'nav.focusAddress',
    title: 'Focus Address Bar',
    category: 'Navigation',
    accelerator: 'Ctrl+L',
    enabled: requireWorkspace,
    run: () => useApp.getState().setAddressBarOpen(true),
  },

  /* ---- view ---- */
  {
    id: 'core.devtools',
    title: 'Toggle DevTools',
    category: 'View',
    accelerator: 'Ctrl+Shift+I',
    icon: Code2,
    enabled: (ctx) => ctx.hasActiveTab && ctx.devtoolsAllowed,
    run: () => useApp.getState().toggleDevtools(),
  },
  {
    id: 'core.find',
    title: 'Find in Page',
    category: 'View',
    accelerator: 'Ctrl+F',
    icon: TextSearch,
    enabled: requireTab,
    run: () => {
      const state = useApp.getState()
      if (!state.nativeSupport.findInPage) {
        state.notify('info', 'Find in page is not available on this platform yet')
        return
      }
      const tab = activeTab(state)
      if (!tab || tab.url === 'about:blank') return
      state.setFindOpen(true)
    },
  },
  {
    id: 'core.toggleDebug',
    title: 'Toggle Debug Mode',
    category: 'View',
    accelerator: 'Ctrl+.',
    icon: Bug,
    enabled: requireTab,
    run: () => toggleDebug('1'),
  },
  {
    id: 'core.toggleDebugAssets',
    title: 'Toggle Debug Mode (assets)',
    category: 'View',
    icon: Bug,
    enabled: requireTab,
    run: () => toggleDebug('assets'),
  },
  {
    id: 'view.zoomIn',
    title: 'Zoom In',
    category: 'View',
    accelerator: 'Ctrl+=',
    icon: ZoomIn,
    enabled: requireTab,
    run: () => stepZoom(1),
  },
  {
    id: 'view.zoomOut',
    title: 'Zoom Out',
    category: 'View',
    accelerator: 'Ctrl+-',
    icon: ZoomOut,
    enabled: requireTab,
    run: () => stepZoom(-1),
  },
  {
    id: 'view.zoomReset',
    title: 'Reset Zoom',
    category: 'View',
    accelerator: 'Ctrl+0',
    icon: RotateCcw,
    enabled: requireTab,
    run: () => stepZoom(0),
  },
  {
    id: 'core.toggleSidebar',
    title: 'Toggle Sidebar Labels',
    category: 'View',
    accelerator: 'Ctrl+B',
    icon: SquareStack,
    run: () => useApp.getState().toggleSidebar(),
  },
  {
    id: 'core.palette',
    title: 'Command Palette',
    category: 'Application',
    accelerator: 'Ctrl+K',
    run: () => useApp.getState().setOverlay({ kind: 'palette' }),
  },
  {
    id: 'core.preferences',
    title: 'Preferences',
    category: 'Application',
    accelerator: 'Ctrl+,',
    icon: Settings,
    run: () => useApp.getState().setOverlay({ kind: 'preferences' }),
  },

  /* ---- workspace ---- */
  {
    id: 'workspace.new',
    title: 'New Workspace',
    category: 'Workspace',
    accelerator: 'Ctrl+Shift+N',
    icon: Plus,
    run: () => useApp.getState().setOverlay({ kind: 'newWorkspace' }),
  },
  {
    id: 'workspace.settings',
    title: 'Workspace Settings',
    category: 'Workspace',
    icon: Settings,
    enabled: requireWorkspace,
    run: () => {
      const id = useApp.getState().activeWorkspaceId
      if (id) return useApp.getState().setOverlay({ kind: 'workspaceSettings', workspaceId: id })
    },
  },
  {
    id: 'workspace.duplicate',
    title: 'Duplicate Workspace (clean profile)',
    category: 'Workspace',
    icon: Copy,
    enabled: requireWorkspace,
    run: () => {
      const id = useApp.getState().activeWorkspaceId
      if (id) return useApp.getState().duplicateWorkspace(id)
    },
  },
  {
    id: 'workspace.export',
    title: 'Export Workspace…',
    category: 'Workspace',
    icon: FolderOutput,
    enabled: requireWorkspace,
    run: () => exportWorkspace(),
  },
  {
    id: 'workspace.import',
    title: 'Import Workspace…',
    category: 'Workspace',
    icon: FolderInput,
    run: () => importWorkspace(),
  },
  {
    id: 'workspace.clearData',
    title: 'Erase Everything (fresh session)',
    category: 'Workspace',
    icon: Eraser,
    enabled: requireWorkspace,
    run: () => confirmClearData(),
  },
  {
    id: 'workspace.resetProfile',
    title: 'Reset Profile',
    category: 'Workspace',
    icon: Trash2,
    enabled: requireWorkspace,
    run: () => confirmResetProfile(),
  },

  /* ---- sessions ---- */
  {
    id: 'session.manage',
    title: 'Sessions…',
    category: 'Session',
    accelerator: 'Ctrl+Shift+S',
    icon: Save,
    enabled: requireWorkspace,
    run: () => {
      const id = useApp.getState().activeWorkspaceId
      if (id) return useApp.getState().setOverlay({ kind: 'sessions', workspaceId: id })
    },
  },
]

/* ------------------------------------------------------------- helpers -- */

function cycleTab(delta: number) {
  const state = useApp.getState()
  const snapshot = state.activeWorkspaceId
    ? state.tabsByWorkspace[state.activeWorkspaceId]
    : undefined
  if (!snapshot || snapshot.tabs.length === 0) return

  const current = snapshot.tabs.findIndex((t) => t.id === snapshot.activeTabId)
  const index = current < 0 ? 0 : current
  const next = (index + delta + snapshot.tabs.length) % snapshot.tabs.length
  const target = snapshot.tabs[next]
  if (target) return state.activateTab(target.id)
}

async function exportWorkspace() {
  const state = useApp.getState()
  const workspace = activeWorkspace(state)
  if (!workspace) return

  const { save } = await import('@tauri-apps/plugin-dialog')
  const path = await save({
    title: 'Export workspace',
    defaultPath: `${workspace.name.toLowerCase().replace(/\s+/g, '-')}.workspace.json`,
    filters: [{ name: 'Workspace', extensions: ['json'] }],
  })
  if (!path) return

  try {
    await ipc.workspaces.exportTo(workspace.id, path)
    state.notify('success', 'Workspace exported — configuration only, no cookies')
  } catch (error) {
    state.reportError(error)
  }
}

async function importWorkspace() {
  const state = useApp.getState()
  const { open } = await import('@tauri-apps/plugin-dialog')
  const path = await open({
    title: 'Import workspace',
    multiple: false,
    filters: [{ name: 'Workspace', extensions: ['json'] }],
  })
  if (typeof path !== 'string') return

  try {
    const workspace = await ipc.workspaces.importFrom(path)
    await state.reloadWorkspaces()
    await state.activateWorkspace(workspace.id)
    state.notify('success', `Imported “${workspace.name}”`)
  } catch (error) {
    state.reportError(error)
  }
}

function confirmClearData() {
  const state = useApp.getState()
  const workspace = activeWorkspace(state)
  if (!workspace) return

  state.setOverlay({
    kind: 'confirm',
    title: `Erase everything in “${workspace.name}”?`,
    body: 'Every tab closes and all stored data is destroyed — cookies, cache, local storage, IndexedDB, service workers, the lot. You get a fresh start page, exactly like reopening the browser in incognito. Other workspaces are unaffected.',
    confirmLabel: 'Erase everything',
    onConfirm: async () => {
      try {
        state.applySnapshot(await ipc.profiles.clearData(workspace.id))
        state.notify('success', 'Fresh session — nothing survived')
      } catch (error) {
        state.reportError(error)
      }
    },
  })
}

function confirmResetProfile() {
  const state = useApp.getState()
  const workspace = activeWorkspace(state)
  if (!workspace) return

  state.setOverlay({
    kind: 'confirm',
    title: `Reset “${workspace.name}” to a clean profile?`,
    body: 'The workspace keeps its name, home page and settings but gets a brand-new empty profile. Every tab is closed and all stored data is discarded. This cannot be undone.',
    confirmLabel: 'Reset profile',
    onConfirm: async () => {
      try {
        const snapshot = await ipc.profiles.reset(workspace.id)
        state.applySnapshot(snapshot)
        state.notify('success', 'Profile reset')
      } catch (error) {
        state.reportError(error)
      }
    },
  })
}

/* --------------------------------------------------- registry assembly -- */

/**
 * Core commands plus everything enabled plugins contribute.
 *
 * Plugin commands are marked `inert` until a plugin host exists to execute
 * them; they still appear so the contribution model is visible, but running one
 * says so rather than doing nothing.
 */
export function allCommands(): Command[] {
  const { contributions } = useApp.getState()

  const contributed: Command[] = contributions.commands.map((c) => ({
    id: c.id,
    title: c.title,
    category: 'Plugin' as const,
    inert: true,
    run: () =>
      useApp
        .getState()
        .notify('info', `“${c.title}” is provided by a plugin, and no plugin host is loaded`),
  }))

  return [...CORE_COMMANDS, ...contributed]
}

/** Looks up a command by id. */
export function findCommand(id: string): Command | undefined {
  return allCommands().find((c) => c.id === id)
}

/** Runs a command by id if it exists and is currently enabled. */
export function runCommand(id: string): void {
  const command = findCommand(id)
  if (!command) return
  if (command.enabled && !command.enabled(readContext())) return
  void command.run()
}
