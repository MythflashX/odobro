/**
 * Typed bindings for every backend command.
 *
 * Two reasons this is a hand-written module rather than raw `invoke` calls at
 * the call sites: the argument names have to match the Rust parameter names
 * exactly (a typo is a runtime failure, not a compile error), and backend
 * errors arrive as a structured object that is worth normalizing once.
 */

import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import type {
  Bootstrap,
  BackendError,
  ChromeInsets,
  Contributions,
  DownloadStatus,
  FindStatus,
  MetricsSample,
  NewWorkspace,
  PluginRecord,
  Preferences,
  ProfileStats,
  SavedSession,
  SessionSummary,
  ShortcutEvent,
  TabsSnapshot,
  Workspace,
  WorkspacePatch,
} from '@/types'

/** An error raised by a backend command, with its machine-readable kind. */
export class IpcError extends Error {
  readonly kind: BackendError['kind']

  constructor(error: BackendError) {
    super(error.message)
    this.name = 'IpcError'
    this.kind = error.kind
  }

  /** True for failures the user caused and can fix (bad URL, blank name). */
  get isUserFacing(): boolean {
    return this.kind === 'invalid' || this.kind === 'conflict' || this.kind === 'not_found'
  }
}

function isBackendError(value: unknown): value is BackendError {
  return (
    typeof value === 'object' &&
    value !== null &&
    'kind' in value &&
    'message' in value &&
    typeof (value as BackendError).message === 'string'
  )
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args)
  } catch (raw) {
    if (isBackendError(raw)) throw new IpcError(raw)
    // Anything else is an ACL rejection or a serialization mismatch — both are
    // bugs in this layer, so surface the command name to make them findable.
    throw new IpcError({ kind: 'internal', message: `${command}: ${String(raw)}` })
  }
}

/* --------------------------------------------------------------- app -- */

export const app = {
  bootstrap: () => call<Bootstrap>('app_bootstrap'),
  quit: () => call<void>('app_quit'),
}

/* -------------------------------------------------------- workspaces -- */

export const workspaces = {
  list: () => call<Workspace[]>('workspace_list'),
  create: (input: NewWorkspace) => call<Workspace>('workspace_create', { input }),
  update: (id: string, patch: WorkspacePatch) => call<Workspace>('workspace_update', { id, patch }),
  remove: (id: string) => call<void>('workspace_delete', { id }),
  duplicate: (id: string) => call<Workspace>('workspace_duplicate', { id }),
  reorder: (ids: string[]) => call<Workspace[]>('workspace_reorder', { ids }),
  activate: (id: string) => call<TabsSnapshot>('workspace_activate', { id }),
  exportTo: (id: string, path: string) => call<string>('workspace_export', { id, path }),
  importFrom: (path: string) => call<Workspace>('workspace_import', { path }),
}

/* ---------------------------------------------------------- profiles -- */

export const profiles = {
  stats: (workspaceId: string) => call<ProfileStats>('profile_stats', { workspaceId }),
  /** Wipes everything and closes every tab — like restarting in incognito. */
  clearData: (workspaceId: string) => call<TabsSnapshot>('profile_clear_data', { workspaceId }),
  /** Rotates to a brand-new profile — the only way to guarantee nothing survives. */
  reset: (workspaceId: string) => call<TabsSnapshot>('profile_reset', { workspaceId }),
}

/* -------------------------------------------------------------- tabs -- */

export const tabs = {
  list: (workspaceId: string) => call<TabsSnapshot>('tab_list', { workspaceId }),
  open: (workspaceId: string, url?: string) =>
    call<TabsSnapshot>('tab_open', { workspaceId, url: url ?? null }),
  close: (tabId: string) => call<TabsSnapshot>('tab_close', { tabId }),
  restoreClosed: (workspaceId: string) =>
    call<TabsSnapshot | null>('tab_restore_closed', { workspaceId }),
  activate: (tabId: string) => call<TabsSnapshot>('tab_activate', { tabId }),
  setPinned: (tabId: string, pinned: boolean) =>
    call<TabsSnapshot>('tab_set_pinned', { tabId, pinned }),
  duplicate: (tabId: string) => call<TabsSnapshot>('tab_duplicate', { tabId }),
  reorder: (workspaceId: string, ids: string[]) =>
    call<TabsSnapshot>('tab_reorder', { workspaceId, ids }),
  navigate: (tabId: string, url: string) => call<TabsSnapshot>('tab_navigate', { tabId, url }),
}

/* -------------------------------------------------------- navigation -- */

export const nav = {
  back: (tabId: string) => call<boolean>('nav_back', { tabId }),
  forward: (tabId: string) => call<boolean>('nav_forward', { tabId }),
  reload: (tabId: string) => call<void>('nav_reload', { tabId }),
  /** Rebuilds the webview; nothing softer actually bypasses the cache. */
  hardReload: (tabId: string) => call<void>('nav_hard_reload', { tabId }),
  home: (tabId: string) => call<TabsSnapshot>('nav_home', { tabId }),
}

/* --------------------------------------------------------------- find -- */

/** Find-in-page. Match counts arrive via `events.onFind`, not return values —
 *  counting is asynchronous inside the engine. */
export const find = {
  start: (tabId: string, query: string) => call<void>('find_start', { tabId, query }),
  next: (tabId: string) => call<void>('find_next', { tabId }),
  prev: (tabId: string) => call<void>('find_prev', { tabId }),
  stop: (tabId: string) => call<void>('find_stop', { tabId }),
}

/* ----------------------------------------------------------- webview -- */

export const webview = {
  setLayout: (insets: ChromeInsets) => call<void>('webview_set_layout', { insets }),
  /**
   * Hide the content layer before showing anything modal — native content
   * webviews always paint above the chrome webview.
   */
  setContentVisible: (visible: boolean) =>
    call<void>('webview_set_content_visible', { visible }),
  toggleDevtools: (tabId: string) => call<boolean>('webview_toggle_devtools', { tabId }),
  setZoom: (tabId: string, zoom: number) => call<void>('webview_set_zoom', { tabId, zoom }),
  /**
   * Take native keyboard focus for the chrome. Needed before focusing any
   * chrome input while a content webview is focused — DOM focus alone does
   * not move the OS focus off the sibling native view.
   */
  focusChrome: () => call<void>('webview_focus_chrome'),
}

/* ---------------------------------------------------------- sessions -- */

export const sessions = {
  list: (workspaceId: string) => call<SessionSummary[]>('session_list', { workspaceId }),
  /** `tabIds` narrows the session to chosen tabs; null saves every open tab. */
  save: (workspaceId: string, name: string, tabIds: string[] | null = null) =>
    call<SavedSession>('session_save', { workspaceId, name, tabIds }),
  load: (workspaceId: string, sessionId: string) =>
    call<TabsSnapshot>('session_load', { workspaceId, sessionId }),
  remove: (workspaceId: string, sessionId: string) =>
    call<void>('session_delete', { workspaceId, sessionId }),
  exportTo: (workspaceId: string, sessionId: string, path: string) =>
    call<string>('session_export', { workspaceId, sessionId, path }),
  importFrom: (workspaceId: string, path: string) =>
    call<SavedSession>('session_import', { workspaceId, path }),
}

/* ---------------------------------------------------------- settings -- */

export const settings = {
  get: () => call<Preferences>('settings_get'),
  update: (preferences: Preferences) => call<Preferences>('settings_update', { preferences }),
  reset: () => call<Preferences>('settings_reset'),
}

/* ----------------------------------------------------------- metrics -- */

export const metrics = {
  /** Sampling only runs while at least one subscriber is active. */
  subscribe: () => call<void>('metrics_subscribe'),
  unsubscribe: () => call<void>('metrics_unsubscribe'),
}

/* ----------------------------------------------------------- plugins -- */

export const plugins = {
  list: () => call<PluginRecord[]>('plugin_list'),
  contributions: () => call<Contributions>('plugin_contributions'),
  setEnabled: (id: string, enabled: boolean) =>
    call<PluginRecord>('plugin_set_enabled', { id, enabled }),
}

/* ------------------------------------------------------------ events -- */

/** Event names emitted by the backend. Mirrors `webview::events`. */
export const EVENTS = {
  tabs: 'wb://tabs',
  shortcut: 'wb://shortcut',
  navState: 'wb://nav-state',
  metrics: 'wb://metrics',
  workspace: 'wb://workspace',
  notice: 'wb://notice',
  find: 'wb://find',
  download: 'wb://download',
} as const

export const events = {
  onTabs: (handler: (snapshot: TabsSnapshot) => void): Promise<UnlistenFn> =>
    listen<TabsSnapshot>(EVENTS.tabs, (e) => handler(e.payload)),
  onShortcut: (handler: (event: ShortcutEvent) => void): Promise<UnlistenFn> =>
    listen<ShortcutEvent>(EVENTS.shortcut, (e) => handler(e.payload)),
  onMetrics: (handler: (sample: MetricsSample) => void): Promise<UnlistenFn> =>
    listen<MetricsSample>(EVENTS.metrics, (e) => handler(e.payload)),
  onWorkspace: (handler: (workspaceId: string) => void): Promise<UnlistenFn> =>
    listen<string>(EVENTS.workspace, (e) => handler(e.payload)),
  onNotice: (handler: (message: string) => void): Promise<UnlistenFn> =>
    listen<string>(EVENTS.notice, (e) => handler(e.payload)),
  onFind: (handler: (status: FindStatus) => void): Promise<UnlistenFn> =>
    listen<FindStatus>(EVENTS.find, (e) => handler(e.payload)),
  onDownload: (handler: (status: DownloadStatus) => void): Promise<UnlistenFn> =>
    listen<DownloadStatus>(EVENTS.download, (e) => handler(e.payload)),
}
