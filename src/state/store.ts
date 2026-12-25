/**
 * Application store.
 *
 * One store rather than several: nearly every action touches two domains at
 * once (opening a tab changes tabs *and* which workspace is active), and
 * cross-store coordination is worse than a single well-sectioned slice.
 *
 * The backend is the source of truth. Actions call a command and write the
 * snapshot it returns; they never optimistically mutate and reconcile, because
 * a tab's real state lives in a native webview, not here.
 */

import { create } from 'zustand'

import * as ipc from '@/lib/ipc'
import { IpcError } from '@/lib/ipc'
import type {
  Bootstrap,
  Contributions,
  MetricsSample,
  NativeSupport,
  PlatformInfo,
  Preferences,
  TabsSnapshot,
  Tab,
  Workspace,
  WorkspacePatch,
} from '@/types'

/** Which overlay currently owns the content area. */
export type Overlay =
  | { kind: 'none' }
  | { kind: 'palette' }
  | { kind: 'preferences' }
  | { kind: 'workspaceSettings'; workspaceId: string }
  | { kind: 'sessions'; workspaceId: string }
  | { kind: 'newWorkspace' }
  | { kind: 'confirm'; title: string; body: string; confirmLabel: string; onConfirm: () => void }

/** A transient message shown in the status bar. */
export interface Notice {
  id: number
  tone: 'info' | 'error' | 'success'
  message: string
}

interface AppState {
  ready: boolean
  workspaces: Workspace[]
  activeWorkspaceId: string | null
  /** Tab snapshots keyed by workspace id. */
  tabsByWorkspace: Record<string, TabsSnapshot>
  preferences: Preferences
  contributions: Contributions
  nativeSupport: NativeSupport
  platform: PlatformInfo | null
  metrics: MetricsSample | null

  overlay: Overlay
  addressBarOpen: boolean
  /** Whether the find-in-page bar occupies the address bar's slot. */
  findOpen: boolean
  sidebarExpanded: boolean
  notice: Notice | null

  /* actions */
  bootstrap: () => Promise<void>
  reloadWorkspaces: () => Promise<void>
  activateWorkspace: (id: string) => Promise<void>
  createWorkspace: (name: string, baseUrl: string, icon: string) => Promise<Workspace | null>
  updateWorkspace: (id: string, patch: WorkspacePatch) => Promise<void>
  deleteWorkspace: (id: string) => Promise<void>
  duplicateWorkspace: (id: string) => Promise<void>
  reorderWorkspaces: (ids: string[]) => Promise<void>

  openTab: (url?: string) => Promise<void>
  closeTab: (tabId: string) => Promise<void>
  restoreTab: () => Promise<void>
  activateTab: (tabId: string) => Promise<void>
  duplicateTab: (tabId: string) => Promise<void>
  setTabPinned: (tabId: string, pinned: boolean) => Promise<void>
  reorderTabs: (ids: string[]) => Promise<void>
  navigate: (url: string) => Promise<void>

  goBack: () => Promise<void>
  goForward: () => Promise<void>
  reload: () => Promise<void>
  hardReload: () => Promise<void>
  goHome: () => Promise<void>
  toggleDevtools: () => Promise<void>

  savePreferences: (next: Preferences) => Promise<void>

  applySnapshot: (snapshot: TabsSnapshot) => void
  setMetrics: (sample: MetricsSample) => void
  setOverlay: (overlay: Overlay) => Promise<void>
  setAddressBarOpen: (open: boolean) => void
  setFindOpen: (open: boolean) => void
  toggleSidebar: () => void
  notify: (tone: Notice['tone'], message: string) => void
  dismissNotice: () => void
  reportError: (error: unknown) => void
}

const DEFAULT_PREFERENCES: Preferences = {
  theme: 'dark',
  accent: '#FF304F',
  defaultHomepage: 'about:blank',
  defaultZoom: 1,
  addressBarAlwaysVisible: false,
  sidebarCollapsed: false,
  showResourceMeters: true,
  checkForUpdates: false,
  downloadsDir: null,
  keybindings: {},
  confirmOnDiscard: true,
}

const EMPTY_CONTRIBUTIONS: Contributions = {
  commands: [],
  toolbarItems: [],
  contextMenuItems: [],
  sidebarPanels: [],
  statusItems: [],
  keybindings: [],
}

const NO_NATIVE_SUPPORT: NativeSupport = {
  javascriptToggle: false,
  hardwareAccelerationToggle: false,
  pageCacheToggle: false,
  launchArgs: false,
  findInPage: false,
}

let noticeSeq = 0
let noticeTimer: ReturnType<typeof setTimeout> | undefined

export const useApp = create<AppState>((set, get) => ({
  ready: false,
  workspaces: [],
  activeWorkspaceId: null,
  tabsByWorkspace: {},
  preferences: DEFAULT_PREFERENCES,
  contributions: EMPTY_CONTRIBUTIONS,
  nativeSupport: NO_NATIVE_SUPPORT,
  platform: null,
  metrics: null,

  overlay: { kind: 'none' },
  addressBarOpen: false,
  findOpen: false,
  sidebarExpanded: false,
  notice: null,

  async bootstrap() {
    try {
      const data: Bootstrap = await ipc.app.bootstrap()
      // Each theme has shipped its own default accent, and a stored value
      // equal to a superseded default means "never chose one" rather than
      // "chose that exact red". Carry those forward; anything else the user
      // picked deliberately and we leave alone.
      const SUPERSEDED_DEFAULTS = ['#5b8def', '#ff4655', '#c2342e']
      if (SUPERSEDED_DEFAULTS.includes(data.preferences.accent.toLowerCase())) {
        data.preferences.accent = DEFAULT_PREFERENCES.accent
      }
      set({
        ready: true,
        workspaces: data.workspaces,
        preferences: data.preferences,
        contributions: data.contributions,
        nativeSupport: data.nativeSupport,
        platform: data.platform,
        sidebarExpanded: !data.preferences.sidebarCollapsed,
        addressBarOpen: data.preferences.addressBarAlwaysVisible,
      })

      // Restore the backend's active workspace if there is one (a reload
      // mid-session). A fresh launch has none — the app opens on the
      // workspace chooser and nothing loads until the user picks one.
      if (data.activeWorkspaceId) await get().activateWorkspace(data.activeWorkspaceId)
    } catch (error) {
      set({ ready: true })
      get().reportError(error)
    }
  },

  async reloadWorkspaces() {
    try {
      set({ workspaces: await ipc.workspaces.list() })
    } catch (error) {
      get().reportError(error)
    }
  },

  async activateWorkspace(id) {
    try {
      const snapshot = await ipc.workspaces.activate(id)
      set((s) => ({
        activeWorkspaceId: id,
        tabsByWorkspace: { ...s.tabsByWorkspace, [id]: snapshot },
      }))
    } catch (error) {
      get().reportError(error)
    }
  },

  async createWorkspace(name, baseUrl, icon) {
    try {
      const workspace = await ipc.workspaces.create({ name, baseUrl, icon })
      set((s) => ({ workspaces: [...s.workspaces, workspace] }))
      await get().activateWorkspace(workspace.id)
      return workspace
    } catch (error) {
      get().reportError(error)
      return null
    }
  },

  async updateWorkspace(id, patch) {
    try {
      const updated = await ipc.workspaces.update(id, patch)
      set((s) => ({ workspaces: s.workspaces.map((w) => (w.id === id ? updated : w)) }))
    } catch (error) {
      get().reportError(error)
    }
  },

  async deleteWorkspace(id) {
    try {
      await ipc.workspaces.remove(id)
      const remaining = get().workspaces.filter((w) => w.id !== id)
      set((s) => {
        const tabs = { ...s.tabsByWorkspace }
        delete tabs[id]
        return { workspaces: remaining, tabsByWorkspace: tabs }
      })

      if (get().activeWorkspaceId === id) {
        const next = remaining[0]?.id ?? null
        set({ activeWorkspaceId: next })
        if (next) await get().activateWorkspace(next)
      }
      get().notify('success', 'Workspace deleted')
    } catch (error) {
      get().reportError(error)
    }
  },

  async duplicateWorkspace(id) {
    try {
      const copy = await ipc.workspaces.duplicate(id)
      set((s) => ({ workspaces: [...s.workspaces, copy] }))
      get().notify('success', `Created “${copy.name}” with a clean profile`)
    } catch (error) {
      get().reportError(error)
    }
  },

  async reorderWorkspaces(ids) {
    const previous = get().workspaces
    // Reordering is a drag gesture; snapping back on a round trip would feel
    // broken, so this is the one place the UI leads and reconciles after.
    const byId = new Map(previous.map((w) => [w.id, w]))
    const optimistic = ids.map((id) => byId.get(id)).filter((w): w is Workspace => Boolean(w))
    set({ workspaces: optimistic })

    try {
      set({ workspaces: await ipc.workspaces.reorder(ids) })
    } catch (error) {
      set({ workspaces: previous })
      get().reportError(error)
    }
  },

  async openTab(url) {
    const workspaceId = get().activeWorkspaceId
    if (!workspaceId) return
    try {
      get().applySnapshot(await ipc.tabs.open(workspaceId, url))
    } catch (error) {
      get().reportError(error)
    }
  },

  async closeTab(tabId) {
    try {
      get().applySnapshot(await ipc.tabs.close(tabId))
    } catch (error) {
      get().reportError(error)
    }
  },

  async restoreTab() {
    const workspaceId = get().activeWorkspaceId
    if (!workspaceId) return
    try {
      const snapshot = await ipc.tabs.restoreClosed(workspaceId)
      if (snapshot) get().applySnapshot(snapshot)
      else get().notify('info', 'No recently closed tabs')
    } catch (error) {
      get().reportError(error)
    }
  },

  async activateTab(tabId) {
    try {
      get().applySnapshot(await ipc.tabs.activate(tabId))
    } catch (error) {
      get().reportError(error)
    }
  },

  async duplicateTab(tabId) {
    try {
      get().applySnapshot(await ipc.tabs.duplicate(tabId))
    } catch (error) {
      get().reportError(error)
    }
  },

  async setTabPinned(tabId, pinned) {
    try {
      get().applySnapshot(await ipc.tabs.setPinned(tabId, pinned))
    } catch (error) {
      get().reportError(error)
    }
  },

  async reorderTabs(ids) {
    const workspaceId = get().activeWorkspaceId
    if (!workspaceId) return
    try {
      get().applySnapshot(await ipc.tabs.reorder(workspaceId, ids))
    } catch (error) {
      get().reportError(error)
    }
  },

  async navigate(url) {
    const tab = activeTab(get())
    if (!tab) {
      await get().openTab(url)
      return
    }
    try {
      get().applySnapshot(await ipc.tabs.navigate(tab.id, url))
      set({ addressBarOpen: get().preferences.addressBarAlwaysVisible })
    } catch (error) {
      get().reportError(error)
    }
  },

  async goBack() {
    const tab = activeTab(get())
    if (tab) await ipc.nav.back(tab.id).catch(get().reportError)
  },

  async goForward() {
    const tab = activeTab(get())
    if (tab) await ipc.nav.forward(tab.id).catch(get().reportError)
  },

  async reload() {
    const tab = activeTab(get())
    if (tab) await ipc.nav.reload(tab.id).catch(get().reportError)
  },

  async hardReload() {
    const tab = activeTab(get())
    if (!tab) return
    try {
      await ipc.nav.hardReload(tab.id)
      get().notify('info', 'Hard reloaded — cache and history discarded')
    } catch (error) {
      get().reportError(error)
    }
  },

  async goHome() {
    const tab = activeTab(get())
    if (!tab) return
    try {
      get().applySnapshot(await ipc.nav.home(tab.id))
    } catch (error) {
      get().reportError(error)
    }
  },

  async toggleDevtools() {
    const tab = activeTab(get())
    if (!tab) return
    try {
      await ipc.webview.toggleDevtools(tab.id)
    } catch (error) {
      get().reportError(error)
    }
  },

  async savePreferences(next) {
    const previous = get().preferences
    set({ preferences: next })
    try {
      set({ preferences: await ipc.settings.update(next) })
    } catch (error) {
      set({ preferences: previous })
      get().reportError(error)
    }
  },

  applySnapshot(snapshot) {
    set((s) => ({
      tabsByWorkspace: { ...s.tabsByWorkspace, [snapshot.workspaceId]: snapshot },
    }))
  },

  setMetrics(sample) {
    set({ metrics: sample })
  },

  async setOverlay(overlay) {
    const wasOpen = get().overlay.kind !== 'none'
    const willBeOpen = overlay.kind !== 'none'
    set({ overlay })

    // Native content webviews paint above the chrome webview, so a dialog is
    // invisible until the content layer is hidden. This is the single place
    // that inverts, so overlays cannot leak the flag.
    if (wasOpen !== willBeOpen) {
      try {
        await ipc.webview.setContentVisible(!willBeOpen)
      } catch (error) {
        get().reportError(error)
      }
    }
  },

  setAddressBarOpen(open) {
    set({ addressBarOpen: open || get().preferences.addressBarAlwaysVisible })
  },

  setFindOpen(open) {
    set({ findOpen: open })
  },

  toggleSidebar() {
    set((s) => ({ sidebarExpanded: !s.sidebarExpanded }))
  },

  notify(tone, message) {
    if (noticeTimer) clearTimeout(noticeTimer)
    const notice: Notice = { id: ++noticeSeq, tone, message }
    set({ notice })
    noticeTimer = setTimeout(() => {
      if (get().notice?.id === notice.id) set({ notice: null })
    }, 4000)
  },

  dismissNotice() {
    set({ notice: null })
  },

  reportError(error) {
    const message =
      error instanceof IpcError
        ? error.message
        : error instanceof Error
          ? error.message
          : String(error)
    // eslint-disable-next-line no-console -- the devtools console is the log.
    console.error('[workspace-browser]', error)
    get().notify('error', message)
  },
}))

/* ------------------------------------------------------------ selectors -- */

interface TabHost {
  activeWorkspaceId: string | null
  tabsByWorkspace: Record<string, TabsSnapshot>
}

/** The snapshot for the active workspace, or an empty one. */
export function activeSnapshot(state: TabHost): TabsSnapshot | null {
  if (!state.activeWorkspaceId) return null
  return state.tabsByWorkspace[state.activeWorkspaceId] ?? null
}

/** The tab currently displayed, if any. */
export function activeTab(state: TabHost): Tab | null {
  const snapshot = activeSnapshot(state)
  if (!snapshot?.activeTabId) return null
  return snapshot.tabs.find((t) => t.id === snapshot.activeTabId) ?? null
}

/** The workspace currently displayed, if any. */
export function activeWorkspace(state: {
  workspaces: Workspace[]
  activeWorkspaceId: string | null
}): Workspace | null {
  if (!state.activeWorkspaceId) return null
  return state.workspaces.find((w) => w.id === state.activeWorkspaceId) ?? null
}

export { DEFAULT_PREFERENCES }
