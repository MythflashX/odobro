import { useEffect, useState } from 'react'
import { Eraser, FolderOutput, Trash2 } from 'lucide-react'

import { cn, formatBytes } from '@/lib/utils'
import * as ipc from '@/lib/ipc'
import { useApp } from '@/state/store'
import { runCommand } from '@/state/commands'
import { Button } from '@/components/ui/button'
import { Input, Textarea } from '@/components/ui/input'
import {
  Field,
  SectionTitle,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
  Switch,
} from '@/components/ui/controls'
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import type { ProfileStats, Workspace, WorkspaceSettings } from '@/types'

/**
 * Per-workspace configuration.
 *
 * Controls the platform cannot enforce are disabled with the reason stated,
 * rather than shown as working toggles — `nativeSupport` comes from the backend
 * so this never drifts from reality.
 */
export function WorkspaceSettingsDialog() {
  const overlay = useApp((s) => s.overlay)
  const setOverlay = useApp((s) => s.setOverlay)
  const workspaces = useApp((s) => s.workspaces)
  const update = useApp((s) => s.updateWorkspace)
  const remove = useApp((s) => s.deleteWorkspace)
  const support = useApp((s) => s.nativeSupport)

  const open = overlay.kind === 'workspaceSettings'
  const workspace = open ? workspaces.find((w) => w.id === overlay.workspaceId) : undefined

  const [draft, setDraft] = useState<Workspace | null>(null)
  const [stats, setStats] = useState<ProfileStats | null>(null)

  useEffect(() => {
    if (!workspace) {
      setDraft(null)
      return
    }
    setDraft(structuredClone(workspace))
    ipc.profiles
      .stats(workspace.id)
      .then(setStats)
      .catch(() => setStats(null))
  }, [workspace])

  if (!open || !workspace || !draft) return null

  const patchSettings = (patch: Partial<WorkspaceSettings>) =>
    setDraft({ ...draft, settings: { ...draft.settings, ...patch } })

  async function save() {
    if (!draft) return
    await update(draft.id, {
      name: draft.name,
      icon: draft.icon,
      accent: draft.accent,
      baseUrl: draft.baseUrl,
      settings: draft.settings,
    })
    void setOverlay({ kind: 'none' })
  }

  return (
    <Dialog open onOpenChange={(next) => !next && void setOverlay({ kind: 'none' })}>
      <DialogContent width="lg">
        <DialogHeader>
          <DialogTitle>Workspace settings</DialogTitle>
          <DialogDescription>
            Applies to “{workspace.name}” only. Every workspace has its own profile — nothing here
            affects the others.
          </DialogDescription>
        </DialogHeader>

        <DialogBody>
          <SectionTitle>Identity</SectionTitle>

          <Field label="Name" htmlFor="ws-name">
            <Input
              id="ws-name"
              value={draft.name}
              onChange={(e) => setDraft({ ...draft, name: e.target.value })}
              className="w-64"
            />
          </Field>

          <Field label="Icon" hint="An emoji, or leave blank to use the workspace initials.">
            <Input
              value={draft.icon}
              onChange={(e) => setDraft({ ...draft, icon: e.target.value })}
              className="w-24 text-center"
              maxLength={8}
            />
          </Field>

          <Field label="Accent" hint="Tints the rail so this workspace is identifiable at a glance.">
            <div className="flex items-center gap-2">
              <input
                type="color"
                value={draft.accent ?? '#FF4655'}
                onChange={(e) => setDraft({ ...draft, accent: e.target.value })}
                className="size-7 cursor-pointer rounded border border-line bg-transparent"
                aria-label="Accent colour"
              />
              {draft.accent && (
                <Button size="sm" variant="ghost" onClick={() => setDraft({ ...draft, accent: null })}>
                  Reset
                </Button>
              )}
            </div>
          </Field>

          <Field label="Home page" hint="Where new tabs and the Home action land.">
            <Input
              value={draft.baseUrl}
              onChange={(e) => setDraft({ ...draft, baseUrl: e.target.value })}
              placeholder="example.com"
              className="w-64 font-mono text-micro"
            />
          </Field>

          <Field
            label="Window title override"
            hint="Replaces the window title while this workspace is active."
          >
            <Input
              value={draft.settings.windowTitle ?? ''}
              onChange={(e) => patchSettings({ windowTitle: e.target.value || null })}
              placeholder="Workspace Browser"
              className="w-64"
            />
          </Field>

          <SectionTitle>Profile &amp; storage</SectionTitle>

          <Field
            label="Isolated tabs"
            hint="Each tab is its own incognito session — private cookies, destroyed on close, nothing on disk. Two Odoo instances on different localhost ports can never log each other out. Turn off to share one profile across this workspace's tabs for the length of the run — all data is deleted when the app closes either way."
          >
            <Switch
              checked={draft.settings.tabMode === 'isolated'}
              onCheckedChange={(v) => patchSettings({ tabMode: v ? 'isolated' : 'shared' })}
            />
          </Field>

          <div className="mb-1 rounded-md border border-line bg-sunken px-2.5 py-2">
            <div className="flex items-baseline justify-between gap-4">
              <span className="text-micro text-fg-muted">Profile directory</span>
              <span className="wb-selectable truncate font-mono text-micro text-fg-secondary" title={stats?.path}>
                {stats?.path ?? '—'}
              </span>
            </div>
            <div className="mt-1 flex items-baseline justify-between gap-4">
              <span className="text-micro text-fg-muted">On disk</span>
              <span className="font-mono text-micro text-fg-secondary">
                {stats ? formatBytes(stats.bytesOnDisk) : '—'}
              </span>
            </div>
            {stats?.persistence === 'ephemeralByPlatform' && (
              <p className="mt-1.5 text-micro text-warning">
                This platform cannot give a webview a named persistent store, so the profile is
                in-memory: isolation holds, but logins will not survive a restart.
              </p>
            )}
          </div>

          <Field
            label="Cache"
            hint="Off puts the whole profile in a non-persistent store — nothing reaches disk."
          >
            <Switch
              checked={draft.settings.cacheEnabled}
              onCheckedChange={(v) => patchSettings({ cacheEnabled: v })}
            />
          </Field>

          <Field
            label="Cookies"
            hint="Off also makes the profile non-persistent; the engines expose one persistence switch, not per-store toggles."
          >
            <Switch
              checked={draft.settings.cookiesEnabled}
              onCheckedChange={(v) => patchSettings({ cookiesEnabled: v })}
            />
          </Field>

          <SectionTitle>Engine</SectionTitle>

          <Field
            label="JavaScript"
            hint="Applied to the native webview settings."
            {...(support.javascriptToggle
              ? {}
              : { unsupported: 'WKWebView exposes no hook for this' })}
          >
            <Switch
              disabled={!support.javascriptToggle}
              checked={draft.settings.javascriptEnabled}
              onCheckedChange={(v) => patchSettings({ javascriptEnabled: v })}
            />
          </Field>

          <Field
            label="Hardware acceleration"
            hint="Turn off if the GPU driver misbehaves."
            {...(support.hardwareAccelerationToggle
              ? {}
              : { unsupported: 'only WebKitGTK exposes this policy' })}
          >
            <Switch
              disabled={!support.hardwareAccelerationToggle}
              checked={draft.settings.hardwareAcceleration}
              onCheckedChange={(v) => patchSettings({ hardwareAcceleration: v })}
            />
          </Field>

          <Field label="DevTools" hint="Allows the DevTools toggle for this workspace's tabs.">
            <Switch
              checked={draft.settings.devtools}
              onCheckedChange={(v) => patchSettings({ devtools: v })}
            />
          </Field>

          <Field
            label="Vim keys"
            hint="Vimium-style control inside pages: press f to label everything clickable and type the label to click it (F opens links in a new tab); j/k/d/u/gg/G scroll. Never fires while typing in a form. Turn off if a site needs those keys. Applies to newly opened tabs."
          >
            <Switch
              checked={draft.settings.vimKeys}
              onCheckedChange={(v) => patchSettings({ vimKeys: v })}
            />
          </Field>

          <Field label="Zoom">
            <Select
              value={String(draft.settings.zoom)}
              onValueChange={(v) => patchSettings({ zoom: Number(v) })}
            >
              <SelectTrigger className="w-24">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {[0.75, 0.9, 1, 1.1, 1.25, 1.5].map((z) => (
                  <SelectItem key={z} value={String(z)}>
                    {Math.round(z * 100)}%
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </Field>

          <Field
            label="Database"
            hint="For multi-database Odoo servers: appended as ?db= to URLs on this workspace's host, so fresh incognito tabs land on your database instead of the database selector. Leave blank for single-db servers."
          >
            <Input
              value={draft.settings.database ?? ''}
              onChange={(e) => patchSettings({ database: e.target.value || null })}
              placeholder="e.g. mycompany-live"
              className="w-64 font-mono text-micro"
            />
          </Field>

          <Field
            label="User agent"
            hint="Leave blank for the platform default. Changing this rebuilds the workspace's webviews."
          >
            <Input
              value={draft.settings.userAgent ?? ''}
              onChange={(e) => patchSettings({ userAgent: e.target.value || null })}
              placeholder="Default"
              className="w-64 font-mono text-micro"
            />
          </Field>

          <Field
            label="Launch arguments"
            hint="One per line, passed to the webview process."
            {...(support.launchArgs ? {} : { unsupported: 'WebView2 only' })}
          >
            <Textarea
              disabled={!support.launchArgs}
              value={draft.settings.launchArgs.join('\n')}
              onChange={(e) =>
                patchSettings({ launchArgs: e.target.value.split('\n').filter(Boolean) })
              }
              placeholder="--disable-features=…"
              className="w-64"
              rows={2}
            />
          </Field>

          <SectionTitle>Danger zone</SectionTitle>

          <div className="mt-1 flex flex-col gap-1.5">
            <DangerRow
              icon={Eraser}
              title="Clear session data"
              body="Deletes cookies, cache, local storage, IndexedDB and service workers. Tabs stay open."
              action="Clear"
              onClick={() => {
                void setOverlay({ kind: 'none' })
                runCommand('workspace.clearData')
              }}
            />
            <DangerRow
              icon={Trash2}
              title="Reset profile"
              body="Rotates to a brand-new empty profile. Every tab closes and all stored data is discarded."
              action="Reset"
              onClick={() => {
                void setOverlay({ kind: 'none' })
                runCommand('workspace.resetProfile')
              }}
            />
            <DangerRow
              icon={Trash2}
              title="Delete workspace"
              body="Removes the workspace, its profile and every saved session for it."
              action="Delete"
              destructive
              onClick={() => {
                void setOverlay({
                  kind: 'confirm',
                  title: `Delete “${workspace.name}”?`,
                  body: 'The workspace, its browser profile and all of its saved sessions are removed. This cannot be undone.',
                  confirmLabel: 'Delete workspace',
                  onConfirm: () => void remove(workspace.id),
                })
              }}
            />
          </div>
        </DialogBody>

        <DialogFooter>
          <Button
            variant="ghost"
            size="lg"
            onClick={() => {
              void setOverlay({ kind: 'none' })
              runCommand('workspace.export')
            }}
            className="mr-auto"
          >
            <FolderOutput className="size-3.5" />
            Export
          </Button>
          <Button variant="ghost" size="lg" onClick={() => void setOverlay({ kind: 'none' })}>
            Cancel
          </Button>
          <Button variant="primary" size="lg" onClick={save}>
            Save changes
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function DangerRow({
  icon: Icon,
  title,
  body,
  action,
  destructive,
  onClick,
}: {
  icon: typeof Trash2
  title: string
  body: string
  action: string
  destructive?: boolean
  onClick: () => void
}) {
  return (
    <div
      className={cn(
        'flex items-start justify-between gap-4 rounded-md border border-line px-2.5 py-2',
        destructive && 'border-danger/40',
      )}
    >
      <div className="min-w-0">
        <p className="flex items-center gap-1.5 text-small font-medium text-fg">
          <Icon className={cn('size-3.5', destructive ? 'text-danger' : 'text-fg-muted')} />
          {title}
        </p>
        <p className="mt-0.5 text-micro leading-[15px] text-fg-muted">{body}</p>
      </div>
      <Button variant={destructive ? 'danger' : 'secondary'} size="sm" onClick={onClick}>
        {action}
      </Button>
    </div>
  )
}
