import { useEffect, useState } from 'react'
import { RotateCcw } from 'lucide-react'

import * as ipc from '@/lib/ipc'
import { useApp } from '@/state/store'
import { allCommands } from '@/state/commands'
import { applyTheme } from '@/state/theme'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Kbd } from '@/components/ui/kbd'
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
import type { PluginRecord, Preferences, Theme } from '@/types'

/** Deliberately short. The accent identifies a workspace at a glance, so the
 *  swatches have to stay distinguishable, but the palette is monochrome by
 *  design and a full colour wheel here would undo it. Red and cyan are the
 *  system's own two accents; the rest are desaturated enough to sit on
 *  charcoal without turning the rail into a toy. */
const ACCENTS = ['#FF304F', '#00DCCB', '#D99A2B', '#6E8BFF', '#9298A1', '#F2F2F2']

/** Global preferences: theme, defaults, shortcuts, plugins. */
export function PreferencesDialog() {
  const overlay = useApp((s) => s.overlay)
  const setOverlay = useApp((s) => s.setOverlay)
  const preferences = useApp((s) => s.preferences)
  const save = useApp((s) => s.savePreferences)
  const platform = useApp((s) => s.platform)

  const [tab, setTab] = useState<'general' | 'shortcuts' | 'plugins'>('general')
  const [draft, setDraft] = useState<Preferences>(preferences)

  const open = overlay.kind === 'preferences'

  useEffect(() => {
    if (open) {
      setDraft(preferences)
      setTab('general')
    }
  }, [open, preferences])

  if (!open) return null

  const patch = (next: Partial<Preferences>) => {
    const merged = { ...draft, ...next }
    setDraft(merged)
    // Theme and accent are previewed live — a settings pane that requires a
    // save to see a colour change is a settings pane nobody trusts.
    if (next.theme || next.accent) applyTheme(merged.theme, merged.accent)
  }

  return (
    <Dialog
      open
      onOpenChange={(next) => {
        if (!next) {
          applyTheme(preferences.theme, preferences.accent)
          void setOverlay({ kind: 'none' })
        }
      }}
    >
      <DialogContent width="lg">
        <DialogHeader>
          <DialogTitle>Preferences</DialogTitle>
          <DialogDescription>
            Applies to every workspace. Per-workspace options live in workspace settings.
          </DialogDescription>
        </DialogHeader>

        <div className="flex gap-1 border-b border-line-subtle px-4 pt-2">
          {(['general', 'shortcuts', 'plugins'] as const).map((id) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={
                'relative -mb-px h-7 px-2.5 text-small capitalize transition-colors duration-[120ms] ' +
                (tab === id
                  ? 'border-b-2 border-accent text-fg'
                  : 'border-b-2 border-transparent text-fg-muted hover:text-fg')
              }
            >
              {id}
            </button>
          ))}
        </div>

        <DialogBody>
          {tab === 'general' && (
            <>
              <SectionTitle>Appearance</SectionTitle>

              <Field label="Theme">
                <Select value={draft.theme} onValueChange={(v) => patch({ theme: v as Theme })}>
                  <SelectTrigger className="w-32">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="dark">Dark</SelectItem>
                    <SelectItem value="light">Light</SelectItem>
                    <SelectItem value="system">Match system</SelectItem>
                  </SelectContent>
                </Select>
              </Field>

              <Field label="Accent" hint="Workspaces can override this individually.">
                <div className="flex items-center gap-1.5">
                  {ACCENTS.map((colour) => (
                    <button
                      key={colour}
                      type="button"
                      onClick={() => patch({ accent: colour })}
                      aria-label={`Accent ${colour}`}
                      className={
                        'size-4 rounded-full transition-transform duration-[120ms] ' +
                        (draft.accent.toLowerCase() === colour.toLowerCase()
                          ? 'ring-2 ring-fg ring-offset-2 ring-offset-overlay'
                          : 'hover:scale-110')
                      }
                      style={{ backgroundColor: colour }}
                    />
                  ))}
                </div>
              </Field>

              <SectionTitle>Browsing</SectionTitle>

              <Field
                label="Always show the address bar"
                hint="Off keeps it collapsed to a compact readout until Ctrl+L."
              >
                <Switch
                  checked={draft.addressBarAlwaysVisible}
                  onCheckedChange={(v) => patch({ addressBarAlwaysVisible: v })}
                />
              </Field>

              <Field label="Default home page" hint="Used by new tabs when a workspace has none.">
                <Input
                  value={draft.defaultHomepage}
                  onChange={(e) => patch({ defaultHomepage: e.target.value })}
                  className="w-64 font-mono text-micro"
                  placeholder="about:blank"
                />
              </Field>

              <Field label="Default zoom">
                <Select
                  value={String(draft.defaultZoom)}
                  onValueChange={(v) => patch({ defaultZoom: Number(v) })}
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
                label="Confirm before discarding tabs"
                hint="Sessions are never saved automatically, so loading one replaces what is open."
              >
                <Switch
                  checked={draft.confirmOnDiscard}
                  onCheckedChange={(v) => patch({ confirmOnDiscard: v })}
                />
              </Field>

              <SectionTitle>System</SectionTitle>

              <Field
                label="Resource meters"
                hint="Off means the backend samples nothing at all — an idle window costs no CPU."
              >
                <Switch
                  checked={draft.showResourceMeters}
                  onCheckedChange={(v) => patch({ showResourceMeters: v })}
                />
              </Field>

              <Field label="Downloads folder" hint="Blank uses the system default.">
                <Input
                  value={draft.downloadsDir ?? ''}
                  onChange={(e) => patch({ downloadsDir: e.target.value || null })}
                  className="w-64 font-mono text-micro"
                  placeholder="System default"
                />
              </Field>

              <Field label="Check for updates on launch">
                <Switch
                  checked={draft.checkForUpdates}
                  onCheckedChange={(v) => patch({ checkForUpdates: v })}
                />
              </Field>

              {platform && (
                <p className="mt-4 text-micro text-fg-muted">
                  Workspace Browser {platform.appVersion} · {platform.engine} on {platform.os}
                </p>
              )}
            </>
          )}

          {tab === 'shortcuts' && <ShortcutsPane draft={draft} onPatch={patch} />}
          {tab === 'plugins' && <PluginsPane />}
        </DialogBody>

        <DialogFooter>
          <Button
            variant="ghost"
            size="lg"
            className="mr-auto"
            onClick={async () => {
              const restored = await ipc.settings.reset()
              setDraft(restored)
              applyTheme(restored.theme, restored.accent)
            }}
          >
            <RotateCcw className="size-3.5" />
            Restore defaults
          </Button>
          <Button
            variant="ghost"
            size="lg"
            onClick={() => {
              applyTheme(preferences.theme, preferences.accent)
              void setOverlay({ kind: 'none' })
            }}
          >
            Cancel
          </Button>
          <Button
            variant="primary"
            size="lg"
            onClick={async () => {
              await save(draft)
              void setOverlay({ kind: 'none' })
            }}
          >
            Save
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function ShortcutsPane({
  draft,
  onPatch,
}: {
  draft: Preferences
  onPatch: (next: Partial<Preferences>) => void
}) {
  const commands = allCommands().filter((c) => c.accelerator || draft.keybindings[c.id])

  return (
    <>
      <p className="mb-2 text-micro text-fg-muted">
        Shortcuts work whether focus is in the shell or inside a page — an injected bridge forwards
        the chords the app owns and leaves everything else to the site.
      </p>
      <div className="divide-y divide-line-subtle">
        {commands.map((command) => {
          const override = draft.keybindings[command.id]
          return (
            <div key={command.id} className="flex items-center justify-between gap-4 py-1.5">
              <div className="min-w-0">
                <p className="truncate text-small text-fg">{command.title}</p>
                <p className="font-mono text-micro text-fg-muted">{command.id}</p>
              </div>
              <div className="flex shrink-0 items-center gap-2">
                <Kbd keys={override ?? command.accelerator ?? ''} />
                <Input
                  value={override ?? ''}
                  placeholder="override"
                  onChange={(e) => {
                    const next = { ...draft.keybindings }
                    if (e.target.value.trim()) next[command.id] = e.target.value.trim()
                    else delete next[command.id]
                    onPatch({ keybindings: next })
                  }}
                  className="w-32 font-mono text-micro"
                />
              </div>
            </div>
          )
        })}
      </div>
    </>
  )
}

function PluginsPane() {
  const [records, setRecords] = useState<PluginRecord[]>([])
  const [loaded, setLoaded] = useState(false)

  useEffect(() => {
    ipc.plugins
      .list()
      .then(setRecords)
      .catch(() => setRecords([]))
      .finally(() => setLoaded(true))
  }, [])

  if (loaded && records.length === 0) {
    return (
      <div className="py-8 text-center">
        <p className="text-small text-fg-secondary">No plugins installed</p>
        <p className="mx-auto mt-1 max-w-md text-micro leading-[16px] text-fg-muted">
          The contribution registry is implemented — a manifest can add toolbar buttons, context
          menu items, sidebar panels, commands and keybindings without touching the core. The host
          that executes plugin code is not built yet, so contributions render but do not run.
        </p>
      </div>
    )
  }

  return (
    <div className="divide-y divide-line-subtle">
      {records.map((record) => (
        <div key={record.manifest.id} className="flex items-start justify-between gap-4 py-2">
          <div className="min-w-0">
            <p className="text-small font-medium text-fg">
              {record.manifest.name}
              <span className="ml-1.5 font-mono text-micro text-fg-muted">
                {record.manifest.version}
              </span>
              {!record.executable && (
                <span className="ml-1.5 text-micro text-warning">no host</span>
              )}
            </p>
            {record.manifest.description && (
              <p className="mt-0.5 text-micro text-fg-muted">{record.manifest.description}</p>
            )}
          </div>
          <Switch
            checked={record.enabled}
            onCheckedChange={async (enabled) => {
              const updated = await ipc.plugins.setEnabled(record.manifest.id, enabled)
              setRecords((current) =>
                current.map((r) => (r.manifest.id === updated.manifest.id ? updated : r)),
              )
            }}
          />
        </div>
      ))}
    </div>
  )
}
