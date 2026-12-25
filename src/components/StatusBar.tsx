import { useEffect } from 'react'
import { AlertCircle, CheckCircle2, Cpu, Database, HardDrive, Info, Wifi, WifiOff } from 'lucide-react'

import { cn, formatBytes } from '@/lib/utils'
import * as ipc from '@/lib/ipc'
import { useApp, activeWorkspace } from '@/state/store'
import { useOnline } from '@/state/useOnline'

/**
 * The status bar: 24px, 11px type, the only place in the shell that reports
 * machine state.
 *
 * Resource meters are opt-in. When they are off, nothing samples — the backend
 * sampler only runs while this component is mounted *and* the preference is on,
 * which is what keeps an idle window at effectively zero CPU.
 */
export function StatusBar() {
  const workspace = useApp(activeWorkspace)
  const metrics = useApp((s) => s.metrics)
  const showMeters = useApp((s) => s.preferences.showResourceMeters)
  const platform = useApp((s) => s.platform)
  const notice = useApp((s) => s.notice)
  const setMetrics = useApp((s) => s.setMetrics)
  const online = useOnline()

  useEffect(() => {
    if (!showMeters) {
      void ipc.metrics.unsubscribe()
      return
    }

    const unlisten = ipc.events.onMetrics(setMetrics)
    void ipc.metrics.subscribe()

    return () => {
      void ipc.metrics.unsubscribe()
      void unlisten.then((fn) => fn())
    }
  }, [showMeters, setMetrics])

  const cacheState = workspace
    ? workspace.settings.cacheEnabled
      ? 'Cache on'
      : 'Cache off'
    : '—'

  return (
    <footer
      data-region="statusbar"
      className="wb-divider-t flex h-6 shrink-0 items-center gap-3 bg-surface px-2.5 font-mono text-micro tracking-[0.02em] text-fg-muted"
    >
      {notice ? (
        <NoticeStrip />
      ) : (
        <>
          <Segment
            icon={Database}
            title={
              workspace
                ? workspace.settings.tabMode === 'isolated'
                  ? 'Every tab is its own incognito session — nothing shared, nothing on disk'
                  : `Profile ${workspace.profileId.slice(0, 8)} — shared by this workspace's tabs`
                : 'No workspace selected'
            }
          >
            {workspace ? (
              <>
                <span className="text-fg-secondary">{workspace.name}</span>
                {workspace.settings.tabMode === 'isolated' ? (
                  <span className="opacity-70">isolated tabs</span>
                ) : (
                  <span className="font-mono opacity-70">{workspace.profileId.slice(0, 8)}</span>
                )}
              </>
            ) : (
              'No profile'
            )}
          </Segment>

          <Divider />

          <Segment
            icon={HardDrive}
            title={
              workspace?.settings.cacheEnabled
                ? 'Profile data may touch disk while the app runs — everything is deleted when the app closes'
                : 'This workspace runs in a non-persistent store — nothing reaches disk'
            }
          >
            <span className={cn(!workspace?.settings.cacheEnabled && 'text-warning')}>
              {cacheState}
            </span>
          </Segment>

          <Divider />

          <Segment
            icon={online ? Wifi : WifiOff}
            title={online ? 'Connected' : 'No network connection'}
          >
            {/* Connectivity is the cyan's job in this palette. Red must never
                carry it: here red means "selected", not "bad". */}
            <span className={online ? 'text-accent-2' : 'text-warning'}>
              {online ? 'Online' : 'Offline'}
            </span>
          </Segment>

          <div className="flex-1" />

          {showMeters && metrics && (
            <>
              <Segment icon={Cpu} title="Process CPU, normalized across cores">
                <span className="font-mono tabular-nums">{metrics.cpuPercent.toFixed(1)}%</span>
              </Segment>
              <Divider />
              <Segment title="Resident memory of the browser process">
                <span className="font-mono tabular-nums">{formatBytes(metrics.memoryBytes)}</span>
              </Segment>
              <Divider />
              <span className="font-mono tabular-nums" title="Live content webviews">
                {metrics.webviewCount} {metrics.webviewCount === 1 ? 'view' : 'views'}
              </span>
            </>
          )}

          {platform && (
            <>
              <Divider />
              <span title={`${platform.os} · Workspace Browser ${platform.appVersion}`}>
                {platform.engine}
              </span>
            </>
          )}
        </>
      )}
    </footer>
  )
}

function Divider() {
  return <span aria-hidden className="h-3 w-px bg-line" />
}

function Segment({
  icon: Icon,
  title,
  children,
}: {
  icon?: typeof Cpu
  title?: string
  children: React.ReactNode
}) {
  return (
    <span className="flex shrink-0 items-center gap-1.5" title={title}>
      {Icon && <Icon className="size-3 text-accent-2 opacity-80" />}
      {children}
    </span>
  )
}

/** Transient feedback replaces the whole bar, then times out. */
function NoticeStrip() {
  const notice = useApp((s) => s.notice)
  const dismiss = useApp((s) => s.dismissNotice)
  if (!notice) return null

  const Icon =
    notice.tone === 'error' ? AlertCircle : notice.tone === 'success' ? CheckCircle2 : Info

  return (
    <button
      type="button"
      onClick={dismiss}
      className={cn(
        'flex min-w-0 flex-1 items-center gap-1.5 text-left',
        notice.tone === 'error' && 'text-danger',
        notice.tone === 'success' && 'text-success',
        notice.tone === 'info' && 'text-fg-secondary',
      )}
    >
      <Icon className="size-3 shrink-0" />
      <span className="truncate">{notice.message}</span>
      <span className="ml-auto shrink-0 pl-3 text-fg-muted">dismiss</span>
    </button>
  )
}
