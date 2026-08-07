import { useEffect, useMemo, useRef, useState } from 'react'
import { Search } from 'lucide-react'

import { cn } from '@/lib/utils'
import { useApp } from '@/state/store'
import { allCommands, readContext, type Command } from '@/state/commands'
import { Kbd } from '@/components/ui/kbd'
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog'

/**
 * `Ctrl+K`. Every command in the app, including anything plugins contribute.
 *
 * This is where the toolbar's restraint is paid for: actions that would clutter
 * the chrome live here instead, one keystroke away.
 */
export function CommandPalette() {
  const overlay = useApp((s) => s.overlay)
  const setOverlay = useApp((s) => s.setOverlay)
  const workspaces = useApp((s) => s.workspaces)
  const activateWorkspace = useApp((s) => s.activateWorkspace)

  const [query, setQuery] = useState('')
  const [index, setIndex] = useState(0)
  const listRef = useRef<HTMLDivElement>(null)

  const open = overlay.kind === 'palette'

  useEffect(() => {
    if (open) {
      setQuery('')
      setIndex(0)
    }
  }, [open])

  const entries = useMemo<PaletteEntry[]>(() => {
    if (!open) return []
    const ctx = readContext()

    const commandEntries: PaletteEntry[] = allCommands()
      .filter((command) => !command.enabled || command.enabled(ctx))
      .map((command) => ({ kind: 'command', command }))

    const workspaceEntries: PaletteEntry[] = workspaces.map((workspace, position) => ({
      kind: 'workspace',
      id: workspace.id,
      title: workspace.name,
      accelerator: position < 9 ? `Ctrl+${position + 1}` : undefined,
    }))

    return [...workspaceEntries, ...commandEntries]
  }, [open, workspaces])

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase()
    if (!needle) return entries
    return entries
      .map((entry) => ({ entry, score: score(entryTitle(entry), needle) }))
      .filter((row) => row.score > 0)
      .sort((a, b) => b.score - a.score)
      .map((row) => row.entry)
  }, [entries, query])

  useEffect(() => {
    setIndex(0)
  }, [query])

  useEffect(() => {
    listRef.current?.querySelector('[data-selected="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [index, filtered])

  function commit(entry: PaletteEntry | undefined) {
    if (!entry) return
    void setOverlay({ kind: 'none' })
    if (entry.kind === 'workspace') void activateWorkspace(entry.id)
    else void entry.command.run()
  }

  return (
    <Dialog open={open} onOpenChange={(next) => void setOverlay(next ? { kind: 'palette' } : { kind: 'none' })}>
      <DialogContent width="md" hideClose className="top-[22%] translate-y-0 p-0">
        <DialogTitle className="sr-only">Command palette</DialogTitle>

        <div className="flex items-center gap-2 border-b border-line-subtle px-3 py-2.5">
          <Search className="size-3.5 shrink-0 text-accent-2" />
          <input
            autoFocus
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'ArrowDown') {
                event.preventDefault()
                setIndex((i) => Math.min(i + 1, filtered.length - 1))
              } else if (event.key === 'ArrowUp') {
                event.preventDefault()
                setIndex((i) => Math.max(i - 1, 0))
              } else if (event.key === 'Enter') {
                event.preventDefault()
                commit(filtered[index])
              }
            }}
            placeholder="Search commands and workspaces…"
            className="wb-selectable min-w-0 flex-1 bg-transparent text-md text-fg caret-accent-2 placeholder:text-fg-muted focus:outline-none"
            aria-label="Search commands"
          />
          <Kbd keys="Esc" />
        </div>

        <div ref={listRef} className="max-h-80 overflow-y-auto p-1" role="listbox">
          {filtered.length === 0 && (
            <p className="px-2 py-6 text-center text-small text-fg-muted">No matching commands</p>
          )}
          {filtered.map((entry, position) => (
            <PaletteRow
              key={entryKey(entry)}
              entry={entry}
              selected={position === index}
              onHover={() => setIndex(position)}
              onSelect={() => commit(entry)}
            />
          ))}
        </div>
      </DialogContent>
    </Dialog>
  )
}

type PaletteEntry =
  | { kind: 'command'; command: Command }
  | { kind: 'workspace'; id: string; title: string; accelerator?: string | undefined }

function entryTitle(entry: PaletteEntry): string {
  return entry.kind === 'command' ? entry.command.title : entry.title
}

function entryKey(entry: PaletteEntry): string {
  return entry.kind === 'command' ? entry.command.id : `ws:${entry.id}`
}

function PaletteRow({
  entry,
  selected,
  onHover,
  onSelect,
}: {
  entry: PaletteEntry
  selected: boolean
  onHover: () => void
  onSelect: () => void
}) {
  const Icon = entry.kind === 'command' ? entry.command.icon : undefined
  const category = entry.kind === 'command' ? entry.command.category : 'Workspace'
  const accelerator = entry.kind === 'command' ? entry.command.accelerator : entry.accelerator
  const inert = entry.kind === 'command' && entry.command.inert

  return (
    <button
      type="button"
      role="option"
      aria-selected={selected}
      data-selected={selected}
      onMouseMove={onHover}
      onClick={onSelect}
      className={cn(
        'flex h-8 w-full items-center gap-2.5 rounded px-2 text-left',
        'transition-colors duration-[120ms]',
        selected
          ? 'bg-accent-subtle text-fg shadow-[inset_2px_0_0_var(--wb-accent)]'
          : 'text-fg-secondary',
      )}
    >
      <span className="grid size-4 shrink-0 place-items-center text-fg-muted">
        {Icon ? <Icon className="size-3.5" /> : <span className="size-1.5 rounded-full bg-line-strong" />}
      </span>
      <span className="min-w-0 flex-1 truncate text-small">{entryTitle(entry)}</span>
      {inert && <span className="shrink-0 text-micro text-warning">no host</span>}
      <span className="wb-label shrink-0 text-fg-muted">{category}</span>
      {accelerator && <Kbd keys={accelerator} />}
    </button>
  )
}

/**
 * Subsequence match with a prefix bonus.
 *
 * Small enough to keep inline; the alternative is a fuzzy-search dependency for
 * a list that never exceeds a few dozen entries.
 */
function score(haystack: string, needle: string): number {
  const text = haystack.toLowerCase()
  if (text.startsWith(needle)) return 1000 - text.length
  if (text.includes(needle)) return 500 - text.indexOf(needle)

  let cursor = 0
  let matched = 0
  for (const char of needle) {
    const found = text.indexOf(char, cursor)
    if (found < 0) return 0
    matched += found === cursor ? 2 : 1
    cursor = found + 1
  }
  return matched
}
