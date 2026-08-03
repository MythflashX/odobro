import { useEffect, useState } from 'react'
import { AlertTriangle, Download, Save, Trash2, Upload } from 'lucide-react'

import { displayHost, formatRelative } from '@/lib/utils'
import * as ipc from '@/lib/ipc'
import { useApp, activeSnapshot } from '@/state/store'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import type { SessionSummary } from '@/types'

/** Creates a workspace. One required field; everything else has a default. */
export function NewWorkspaceDialog() {
  const overlay = useApp((s) => s.overlay)
  const setOverlay = useApp((s) => s.setOverlay)
  const create = useApp((s) => s.createWorkspace)

  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [icon, setIcon] = useState('')
  const [busy, setBusy] = useState(false)

  const open = overlay.kind === 'newWorkspace'

  useEffect(() => {
    if (open) {
      setName('')
      setUrl('')
      setIcon('')
      setBusy(false)
    }
  }, [open])

  if (!open) return null

  async function submit() {
    if (!name.trim() || busy) return
    setBusy(true)
    const created = await create(name.trim(), url.trim(), icon.trim() || 'globe')
    setBusy(false)
    if (created) void setOverlay({ kind: 'none' })
  }

  return (
    <Dialog open onOpenChange={(next) => !next && void setOverlay({ kind: 'none' })}>
      <DialogContent width="sm">
        <DialogHeader>
          <DialogTitle>New workspace</DialogTitle>
          <DialogDescription>
            Gets its own browser profile. Nothing is shared with your other workspaces.
          </DialogDescription>
        </DialogHeader>

        <DialogBody className="space-y-3">
          <label className="block">
            <span className="mb-1 block text-small font-medium text-fg">Name</span>
            <Input
              autoFocus
              value={name}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && void submit()}
              placeholder="Staging"
            />
          </label>

          <label className="block">
            <span className="mb-1 block text-small font-medium text-fg">Home page</span>
            <Input
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && void submit()}
              placeholder="app.staging.internal"
              className="font-mono text-micro"
            />
            <span className="mt-1 block text-micro text-fg-muted">
              A bare host is fine — https is assumed.
            </span>
          </label>

          <label className="block">
            <span className="mb-1 block text-small font-medium text-fg">Icon</span>
            <Input
              value={icon}
              onChange={(e) => setIcon(e.target.value)}
              placeholder="Optional emoji"
              maxLength={8}
              className="w-24 text-center"
            />
          </label>
        </DialogBody>

        <DialogFooter>
          <Button variant="ghost" size="lg" onClick={() => void setOverlay({ kind: 'none' })}>
            Cancel
          </Button>
          <Button variant="primary" size="lg" disabled={!name.trim() || busy} onClick={submit}>
            Create workspace
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** Generic destructive confirmation. */
export function ConfirmDialog() {
  const overlay = useApp((s) => s.overlay)
  const setOverlay = useApp((s) => s.setOverlay)

  if (overlay.kind !== 'confirm') return null

  return (
    <Dialog open onOpenChange={(next) => !next && void setOverlay({ kind: 'none' })}>
      <DialogContent width="sm">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <AlertTriangle className="size-4 text-warning" />
            {overlay.title}
          </DialogTitle>
        </DialogHeader>

        <DialogBody>
          <p className="text-small leading-[18px] text-fg-secondary">{overlay.body}</p>
        </DialogBody>

        <DialogFooter>
          <Button variant="ghost" size="lg" onClick={() => void setOverlay({ kind: 'none' })}>
            Cancel
          </Button>
          <Button
            variant="danger"
            size="lg"
            onClick={() => {
              overlay.onConfirm()
              void setOverlay({ kind: 'none' })
            }}
          >
            {overlay.confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/**
 * Session manager.
 *
 * The copy here does real work: users arrive expecting a browser's implicit
 * "restore my tabs", and the product does the opposite on purpose.
 */
export function SessionsDialog() {
  const overlay = useApp((s) => s.overlay)
  const setOverlay = useApp((s) => s.setOverlay)
  const snapshot = useApp(activeSnapshot)
  const applySnapshot = useApp((s) => s.applySnapshot)
  const notify = useApp((s) => s.notify)
  const reportError = useApp((s) => s.reportError)
  const confirmOnDiscard = useApp((s) => s.preferences.confirmOnDiscard)

  const [sessions, setSessions] = useState<SessionSummary[]>([])
  const [name, setName] = useState('')
  const [excluded, setExcluded] = useState<Set<string>>(new Set())

  const open = overlay.kind === 'sessions'
  const workspaceId = open ? overlay.workspaceId : null

  useEffect(() => {
    if (!workspaceId) return
    setName('')
    setExcluded(new Set())
    ipc.sessions
      .list(workspaceId)
      .then(setSessions)
      .catch(() => setSessions([]))
  }, [workspaceId])

  if (!open || !workspaceId) return null

  const openTabs = snapshot?.tabs ?? []
  const openTabCount = openTabs.length
  const selectedCount = openTabs.filter((t) => !excluded.has(t.id)).length

  function toggleTab(id: string) {
    setExcluded((prev) => {
      const next = new Set(prev)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }

  async function refresh() {
    if (!workspaceId) return
    setSessions(await ipc.sessions.list(workspaceId))
  }

  async function save() {
    if (!workspaceId || !name.trim() || selectedCount === 0) return
    try {
      const ids =
        excluded.size === 0 ? null : openTabs.filter((t) => !excluded.has(t.id)).map((t) => t.id)
      await ipc.sessions.save(workspaceId, name.trim(), ids)
      setName('')
      setExcluded(new Set())
      await refresh()
      notify('success', 'Session saved')
    } catch (error) {
      reportError(error)
    }
  }

  function load(session: SessionSummary) {
    const run = async () => {
      if (!workspaceId) return
      try {
        applySnapshot(await ipc.sessions.load(workspaceId, session.id))
        void setOverlay({ kind: 'none' })
        notify('success', `Loaded “${session.name}”`)
      } catch (error) {
        reportError(error)
      }
    }

    if (confirmOnDiscard && openTabCount > 0) {
      void setOverlay({
        kind: 'confirm',
        title: `Replace ${openTabCount} open ${openTabCount === 1 ? 'tab' : 'tabs'}?`,
        body: 'Loading a session closes everything currently open in this workspace. Open tabs are never saved automatically — save them first if you want them back.',
        confirmLabel: 'Load session',
        onConfirm: () => void run(),
      })
      return
    }
    void run()
  }

  return (
    <Dialog open onOpenChange={(next) => !next && void setOverlay({ kind: 'none' })}>
      <DialogContent width="md">
        <DialogHeader>
          <DialogTitle>Sessions</DialogTitle>
          <DialogDescription>
            Nothing is saved automatically. A session is a named set of tabs you chose to keep.
          </DialogDescription>
        </DialogHeader>

        <DialogBody>
          <div className="mb-3">
            <div className="flex items-end gap-2">
              <label className="min-w-0 flex-1">
                <span className="mb-1 block text-small font-medium text-fg">
                  Save {selectedCount === openTabCount ? `all ${openTabCount}` : `${selectedCount} of ${openTabCount}`}{' '}
                  open {openTabCount === 1 ? 'tab' : 'tabs'}
                </span>
                <Input
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && void save()}
                  placeholder="Friday debugging"
                />
              </label>
              <Button
                variant="primary"
                size="lg"
                disabled={!name.trim() || selectedCount === 0}
                onClick={save}
              >
                <Save className="size-3.5" />
                Save
              </Button>
            </div>

            {/* Pick which tabs the session keeps. URLs and titles only — a
                session never carries cookies or logins. */}
            {openTabCount > 1 && (
              <ul className="mt-2 max-h-36 space-y-0.5 overflow-y-auto rounded-md border border-line-subtle p-1.5">
                {openTabs.map((tab) => (
                  <li key={tab.id}>
                    <label className="flex cursor-pointer items-center gap-2 rounded px-1.5 py-1 hover:bg-raised">
                      <input
                        type="checkbox"
                        checked={!excluded.has(tab.id)}
                        onChange={() => toggleTab(tab.id)}
                        className="size-3 accent-(--wb-accent)"
                      />
                      <span className="truncate text-small text-fg">{tab.title}</span>
                      <span className="ml-auto shrink-0 truncate pl-2 text-micro text-fg-muted">
                        {displayHost(tab.url)}
                      </span>
                    </label>
                  </li>
                ))}
              </ul>
            )}
          </div>

          {sessions.length === 0 ? (
            <p className="py-6 text-center text-small text-fg-muted">No saved sessions yet</p>
          ) : (
            <ul className="divide-y divide-line-subtle">
              {sessions.map((session) => (
                <li key={session.id} className="group flex items-center gap-3 py-2">
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-small font-medium text-fg">{session.name}</p>
                    <p className="truncate text-micro text-fg-muted">
                      {session.tabCount} {session.tabCount === 1 ? 'tab' : 'tabs'} ·{' '}
                      {formatRelative(session.updatedAt)}
                      {session.preview.length > 0 && ` · ${session.preview.join(', ')}`}
                    </p>
                  </div>

                  <div className="flex shrink-0 items-center gap-1 opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100 focus-within:opacity-100">
                    <Button
                      size="icon"
                      variant="ghost"
                      aria-label="Export session"
                      onClick={async () => {
                        const { save: pickPath } = await import('@tauri-apps/plugin-dialog')
                        const path = await pickPath({
                          defaultPath: `${session.name.toLowerCase().replace(/\s+/g, '-')}.session.json`,
                          filters: [{ name: 'Session', extensions: ['json'] }],
                        })
                        if (!path) return
                        await ipc.sessions.exportTo(workspaceId, session.id, path)
                        notify('success', 'Session exported')
                      }}
                    >
                      <Download className="size-3.5" />
                    </Button>
                    <Button
                      size="icon"
                      variant="ghost"
                      aria-label="Delete session"
                      onClick={async () => {
                        await ipc.sessions.remove(workspaceId, session.id)
                        await refresh()
                      }}
                    >
                      <Trash2 className="size-3.5" />
                    </Button>
                  </div>

                  <Button size="sm" variant="secondary" onClick={() => load(session)}>
                    Load
                  </Button>
                </li>
              ))}
            </ul>
          )}
        </DialogBody>

        <DialogFooter>
          <Button
            variant="ghost"
            size="lg"
            className="mr-auto"
            onClick={async () => {
              const { open: pick } = await import('@tauri-apps/plugin-dialog')
              const path = await pick({
                multiple: false,
                filters: [{ name: 'Session', extensions: ['json'] }],
              })
              if (typeof path !== 'string') return
              try {
                await ipc.sessions.importFrom(workspaceId, path)
                await refresh()
                notify('success', 'Session imported')
              } catch (error) {
                reportError(error)
              }
            }}
          >
            <Upload className="size-3.5" />
            Import
          </Button>
          <Button variant="ghost" size="lg" onClick={() => void setOverlay({ kind: 'none' })}>
            Close
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** Convenience export so `App` mounts one component. */
export function Overlays() {
  return (
    <>
      <NewWorkspaceDialog />
      <SessionsDialog />
      <ConfirmDialog />
    </>
  )
}
