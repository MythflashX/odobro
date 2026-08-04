/**
 * Mirrors the serde representations in `src-tauri`.
 *
 * Every Rust type crossing the IPC boundary uses `rename_all = "camelCase"`,
 * so these interfaces match field-for-field. Keep them in sync by hand — the
 * project deliberately avoids a codegen step in the dev loop.
 */

export interface WorkspaceSettings {
  /** `isolated`: every tab is its own incognito context. `shared`: all tabs
   *  share the workspace's persistent profile. */
  tabMode: 'isolated' | 'shared'
  userAgent: string | null
  /** WebView2 only; ignored on WebKitGTK and WKWebView. */
  launchArgs: string[]
  cacheEnabled: boolean
  cookiesEnabled: boolean
  javascriptEnabled: boolean
  hardwareAcceleration: boolean
  windowTitle: string | null
  zoom: number
  devtools: boolean
  /** Vimium-style keys in pages: f/F link hints, j/k/d/u/gg/G scrolling. */
  vimKeys: boolean
  /** Multi-db servers (Odoo): appended as `?db=` to URLs on this workspace's
   *  host, so cookieless tabs land on the right database. */
  database: string | null
}

export interface Workspace {
  id: string
  name: string
  icon: string
  accent: string | null
  baseUrl: string
  profileId: string
  position: number
  settings: WorkspaceSettings
  createdAt: number
  updatedAt: number
}

export interface NewWorkspace {
  name: string
  icon?: string
  accent?: string | null
  baseUrl?: string
  settings?: WorkspaceSettings
}

export interface WorkspacePatch {
  name?: string
  icon?: string
  /** `null` clears the accent; omitting the key leaves it unchanged. */
  accent?: string | null
  baseUrl?: string
  settings?: WorkspaceSettings
}

export interface Tab {
  id: string
  workspaceId: string
  url: string
  title: string
  pinned: boolean
  position: number
  loading: boolean
  canGoBack: boolean
  canGoForward: boolean
  scrollY: number
  error: string | null
}

export interface TabsSnapshot {
  workspaceId: string
  tabs: Tab[]
  activeTabId: string | null
  closedCount: number
}

export type Persistence = 'persistent' | 'ephemeralByChoice' | 'ephemeralByPlatform'

export interface ProfileStats {
  profileId: string
  path: string
  exists: boolean
  bytesOnDisk: number
  persistence: Persistence
}

export type Theme = 'dark' | 'light' | 'system'

export interface Preferences {
  theme: Theme
  accent: string
  defaultHomepage: string
  defaultZoom: number
  addressBarAlwaysVisible: boolean
  sidebarCollapsed: boolean
  showResourceMeters: boolean
  checkForUpdates: boolean
  downloadsDir: string | null
  keybindings: Record<string, string>
  confirmOnDiscard: boolean
}

export interface SavedTab {
  url: string
  title: string
  pinned: boolean
  scrollY: number
}

export interface WindowState {
  width: number
  height: number
  maximized: boolean
}

export interface SavedSession {
  format: number
  id: string
  workspaceId: string
  name: string
  createdAt: number
  updatedAt: number
  window: WindowState
  tabs: SavedTab[]
  activeIndex: number | null
}

export interface SessionSummary {
  id: string
  workspaceId: string
  name: string
  createdAt: number
  updatedAt: number
  tabCount: number
  preview: string[]
}

export interface ChromeInsets {
  left: number
  top: number
  right: number
  bottom: number
}

export interface MetricsSample {
  memoryBytes: number
  cpuPercent: number
  webviewCount: number
}

/* ------------------------------------------------------------- plugins -- */

export type Placement = 'primary' | 'secondary' | 'overflow'
export type MenuTarget = 'tab' | 'workspace' | 'page'

export interface CommandContribution {
  id: string
  title: string
  category: string | null
  icon: string | null
  when: string | null
}

export interface ToolbarContribution {
  command: string
  icon: string | null
  tooltip: string | null
  placement: Placement
  when: string | null
}

export interface ContextMenuContribution {
  command: string
  target: MenuTarget
  group: string | null
  when: string | null
}

export interface SidebarPanelContribution {
  id: string
  title: string
  icon: string | null
  entry: string
}

export interface StatusItemContribution {
  id: string
  command: string | null
  placement: Placement
  tooltip: string | null
}

export interface KeybindingContribution {
  command: string
  key: string
  when: string | null
}

export interface Contributions {
  commands: CommandContribution[]
  toolbarItems: ToolbarContribution[]
  contextMenuItems: ContextMenuContribution[]
  sidebarPanels: SidebarPanelContribution[]
  statusItems: StatusItemContribution[]
  keybindings: KeybindingContribution[]
}

export interface PluginManifest {
  id: string
  name: string
  version: string
  description: string | null
  author: string | null
  entry: string | null
  contributes: Contributions
}

export interface PluginRecord {
  manifest: PluginManifest
  enabled: boolean
  installedAt: number
  /** False until a plugin host can execute the manifest — the UI marks these inert. */
  executable: boolean
}

/* ----------------------------------------------------------- bootstrap -- */

/** What the running platform can actually enforce. */
export interface NativeSupport {
  javascriptToggle: boolean
  hardwareAccelerationToggle: boolean
  pageCacheToggle: boolean
  launchArgs: boolean
  findInPage: boolean
}

/** Match count for the active find-in-page search, pushed as `wb://find`. */
export interface FindStatus {
  tabId: string
  matches: number
}

/** Outcome of a finished download, pushed as `wb://download`. */
export interface DownloadStatus {
  url: string
  path: string | null
  success: boolean
  /** True when the file was a PDF and got a tab of its own. */
  openedInTab: boolean
}

export interface PlatformInfo {
  os: string
  engine: string
  profilePersistence: Persistence
  appVersion: string
}

export interface Bootstrap {
  workspaces: Workspace[]
  activeWorkspaceId: string | null
  preferences: Preferences
  contributions: Contributions
  nativeSupport: NativeSupport
  platform: PlatformInfo
}

/** Serialized `crate::error::Error`. */
export interface BackendError {
  kind:
    | 'not_found'
    | 'invalid'
    | 'conflict'
    | 'storage'
    | 'io'
    | 'serialization'
    | 'url'
    | 'window'
    | 'internal'
  message: string
}

/** A shortcut forwarded from a focused content webview. */
export interface ShortcutEvent {
  shortcut: string
  tabId: string
  workspaceId: string
}
