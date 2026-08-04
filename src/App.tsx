import { useEffect } from 'react'

import * as ipc from '@/lib/ipc'
import { useApp, activeTab, activeWorkspace } from '@/state/store'
import { useShortcuts } from '@/state/shortcuts'
import { useChromeLayout } from '@/state/useChromeLayout'
import { applyTheme, watchSystemTheme } from '@/state/theme'
import { TooltipProvider } from '@/components/ui/controls'

import { WorkspaceRail } from '@/components/WorkspaceRail'
import { TabStrip } from '@/components/TabStrip'
import { Toolbar } from '@/components/Toolbar'
import { StatusBar } from '@/components/StatusBar'
import { CommandPalette } from '@/components/CommandPalette'
import { PreferencesDialog } from '@/components/PreferencesDialog'
import { WorkspaceSettingsDialog } from '@/components/WorkspaceSettingsDialog'
import { Overlays } from '@/components/Overlays'
import { FirstRun } from '@/components/EmptyState'
import { StartPage } from '@/components/StartPage'
import { WorkspaceHome } from '@/components/WorkspaceHome'

/**
 * The shell.
 *
 * The middle of this layout is intentionally empty: the content area is a hole
 * punched through the chrome where the backend positions native content
 * webviews. React renders a placeholder there only when there is no page to
 * show — an empty workspace, or the first run.
 */
export default function App() {
  const ready = useApp((s) => s.ready)
  const bootstrap = useApp((s) => s.bootstrap)
  const workspaces = useApp((s) => s.workspaces)
  const workspace = useApp(activeWorkspace)
  const tab = useApp(activeTab)
  const applySnapshot = useApp((s) => s.applySnapshot)
  const preferences = useApp((s) => s.preferences)
  const sidebarExpanded = useApp((s) => s.sidebarExpanded)

  useShortcuts()
  // Re-measure whenever a chrome region can change size.
  useChromeLayout([ready, sidebarExpanded, workspaces.length, Boolean(workspace)])

  useEffect(() => {
    void bootstrap()
  }, [bootstrap])

  useEffect(() => {
    applyTheme(preferences.theme, preferences.accent)
  }, [preferences.theme, preferences.accent])

  useEffect(
    () =>
      watchSystemTheme(
        () => useApp.getState().preferences.theme,
        () => useApp.getState().preferences.accent,
      ),
    [],
  )

  useEffect(() => {
    // Tab state is pushed, not polled: navigation, title changes and scroll
    // reports all originate in the backend.
    const pending = ipc.events.onTabs(applySnapshot)
    return () => {
      void pending.then((unlisten) => unlisten())
    }
  }, [applySnapshot])

  useEffect(() => {
    // Downloads land in ~/Downloads; PDFs additionally open in a tab of their
    // own. The notice is so the user knows where the file went.
    const pending = ipc.events.onDownload((status) => {
      const name = status.path?.split('/').pop() ?? status.url
      const notify = useApp.getState().notify
      if (!status.success) notify('error', `Download failed: ${name}`)
      else if (status.openedInTab) notify('success', `Downloaded ${name} — opened in a new tab`)
      else notify('success', `Downloaded ${name} to ${status.path ?? 'the download folder'}`)
    })
    return () => {
      void pending.then((unlisten) => unlisten())
    }
  }, [])

  if (!ready) {
    // The window is still hidden at this point, so this never actually paints;
    // it exists so a slow bootstrap degrades to an empty surface, not a crash.
    return <div className="h-full bg-base" />
  }

  const hasWorkspaces = workspaces.length > 0
  // The start page shows whenever there is no native page to look at: a tab
  // parked on about:blank (which owns no webview), or no tabs at all.
  const showStartPage = Boolean(workspace && (!tab || tab.url === 'about:blank'))

  return (
    <TooltipProvider delayDuration={400} skipDelayDuration={200}>
      <div className="flex h-full w-full overflow-hidden bg-base text-fg">
        {hasWorkspaces && <WorkspaceRail />}

        <div className="flex min-w-0 flex-1 flex-col">
          {hasWorkspaces && workspace && (
            <>
              <TabStrip />
              <Toolbar />
            </>
          )}

          {/* The content region. Native webviews are positioned over this rect
              by the backend; React only draws here when there is no page. */}
          <main className="relative min-h-0 flex-1">
            {!hasWorkspaces && <FirstRun />}
            {hasWorkspaces && !workspace && <WorkspaceHome />}
            {hasWorkspaces && workspace && showStartPage && <StartPage workspace={workspace} />}
          </main>

          <StatusBar />
        </div>
      </div>

      <CommandPalette />
      <PreferencesDialog />
      <WorkspaceSettingsDialog />
      <Overlays />
    </TooltipProvider>
  )
}
