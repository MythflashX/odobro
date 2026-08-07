import { useState } from 'react'
import { Copy, Pin, PinOff, Plus, X } from 'lucide-react'

import { cn } from '@/lib/utils'
import { displayHost } from '@/lib/utils'
import { useApp, activeSnapshot } from '@/state/store'
import { runCommand } from '@/state/commands'
import type { Tab } from '@/types'

/**
 * The tab strip.
 *
 * Compact by construction: 36px tall, no favicon slot, no per-tab chrome beyond
 * a close affordance that appears on hover. Pinned tabs collapse to a square
 * and are held at the front by the backend, so a drag cannot interleave them.
 */
export function TabStrip() {
  const snapshot = useApp(activeSnapshot)
  const activate = useApp((s) => s.activateTab)
  const close = useApp((s) => s.closeTab)
  const reorder = useApp((s) => s.reorderTabs)

  const [draggingId, setDraggingId] = useState<string | null>(null)
  const [overId, setOverId] = useState<string | null>(null)

  if (!snapshot) return <div data-region="tabstrip" className="h-9 shrink-0 bg-surface" />

  function handleDrop(targetId: string) {
    if (!snapshot || !draggingId || draggingId === targetId) return
    const ids = snapshot.tabs.map((t) => t.id)
    const from = ids.indexOf(draggingId)
    const to = ids.indexOf(targetId)
    if (from < 0 || to < 0) return

    ids.splice(to, 0, ...ids.splice(from, 1))
    void reorder(ids)
    setDraggingId(null)
    setOverId(null)
  }

  return (
    <div
      data-region="tabstrip"
      className="wb-divider-b flex h-9 shrink-0 items-stretch bg-surface"
      role="tablist"
      aria-label="Tabs"
    >
      <div className="flex min-w-0 flex-1 items-stretch overflow-x-auto">
        {snapshot.tabs.map((tab) => (
          <TabItem
            key={tab.id}
            tab={tab}
            active={tab.id === snapshot.activeTabId}
            isOver={overId === tab.id && draggingId !== tab.id}
            onSelect={() => void activate(tab.id)}
            onClose={() => void close(tab.id)}
            onDragStart={() => setDraggingId(tab.id)}
            onDragEnd={() => {
              setDraggingId(null)
              setOverId(null)
            }}
            onDragOver={() => setOverId(tab.id)}
            onDrop={() => handleDrop(tab.id)}
          />
        ))}
      </div>

      <button
        type="button"
        onClick={() => runCommand('tab.new')}
        className={cn(
          'grid w-9 shrink-0 place-items-center text-fg-muted',
          'transition-colors duration-[120ms] hover:bg-raised hover:text-fg',
        )}
        aria-label="New tab"
        title="New tab — Ctrl+T"
      >
        <Plus className="size-4" />
      </button>
    </div>
  )
}

interface TabItemProps {
  tab: Tab
  active: boolean
  isOver: boolean
  onSelect: () => void
  onClose: () => void
  onDragStart: () => void
  onDragEnd: () => void
  onDragOver: () => void
  onDrop: () => void
}

function TabItem({
  tab,
  active,
  isOver,
  onSelect,
  onClose,
  onDragStart,
  onDragEnd,
  onDragOver,
  onDrop,
}: TabItemProps) {
  const setPinned = useApp((s) => s.setTabPinned)
  const duplicate = useApp((s) => s.duplicateTab)
  const [menuOpen, setMenuOpen] = useState(false)

  return (
    <div
      role="tab"
      aria-selected={active}
      tabIndex={active ? 0 : -1}
      draggable
      onClick={onSelect}
      onKeyDown={(event) => {
        if (event.key === 'Enter' || event.key === ' ') {
          event.preventDefault()
          onSelect()
        }
      }}
      onAuxClick={(event) => {
        // Middle-click closes, the one browser convention worth keeping.
        if (event.button === 1) {
          event.preventDefault()
          onClose()
        }
      }}
      onContextMenu={(event) => {
        event.preventDefault()
        setMenuOpen(true)
      }}
      onDragStart={onDragStart}
      onDragEnd={onDragEnd}
      onDragOver={(event) => {
        event.preventDefault()
        onDragOver()
      }}
      onDrop={(event) => {
        event.preventDefault()
        onDrop()
      }}
      className={cn(
        'group relative flex h-full shrink-0 select-none items-center gap-1.5 border-r border-line-subtle',
        'transition-colors duration-[120ms]',
        tab.pinned ? 'w-9 justify-center px-0' : 'w-44 px-2.5',
        active
          ? 'bg-raised text-fg'
          : 'bg-surface text-fg-secondary hover:bg-raised/60 hover:text-fg',
        isOver && 'ring-1 ring-inset ring-accent',
      )}
    >
      {/* Active tab marker sits on the top edge — a red→cyan HUD ramp rather
          than a raised "browser tab" shape. */}
      <span
        aria-hidden
        className={cn(
          'wb-active-bar absolute inset-x-0 top-0 h-0.5 transition-opacity duration-[120ms]',
          active ? 'opacity-100' : 'opacity-0',
        )}
      />

      <TabStatus tab={tab} />

      {!tab.pinned && (
        <span className="min-w-0 flex-1 truncate text-small" title={tab.url}>
          {tab.title || displayHost(tab.url)}
        </span>
      )}

      {!tab.pinned && (
        <button
          type="button"
          onClick={(event) => {
            event.stopPropagation()
            onClose()
          }}
          className={cn(
            'grid size-4 shrink-0 place-items-center rounded-sm text-fg-muted',
            'opacity-0 transition-[opacity,color,background-color] duration-[120ms]',
            'hover:bg-line hover:text-fg group-hover:opacity-100',
            active && 'opacity-70',
          )}
          aria-label={`Close ${tab.title}`}
          tabIndex={-1}
        >
          <X className="size-3" />
        </button>
      )}

      {menuOpen && (
        <TabContextMenu
          tab={tab}
          onClose={() => setMenuOpen(false)}
          onPin={() => void setPinned(tab.id, !tab.pinned)}
          onDuplicate={() => void duplicate(tab.id)}
          onCloseTab={onClose}
        />
      )}
    </div>
  )
}

/** Loading spinner, error dot, or pin glyph — one 12px slot, three states. */
function TabStatus({ tab }: { tab: Tab }) {
  if (tab.loading) {
    return (
      <span
        aria-label="Loading"
        className="size-3 shrink-0 animate-spin rounded-full border border-line-strong border-t-accent-2"
      />
    )
  }
  if (tab.error) {
    return <span aria-label="Failed to load" className="size-1.5 shrink-0 rounded-full bg-danger" />
  }
  if (tab.pinned) {
    return <Pin className="size-3 shrink-0 text-accent" />
  }
  return <span aria-hidden className="size-3 shrink-0" />
}

function TabContextMenu({
  tab,
  onClose,
  onPin,
  onDuplicate,
  onCloseTab,
}: {
  tab: Tab
  onClose: () => void
  onPin: () => void
  onDuplicate: () => void
  onCloseTab: () => void
}) {
  const items = [
    { label: tab.pinned ? 'Unpin tab' : 'Pin tab', icon: tab.pinned ? PinOff : Pin, run: onPin },
    { label: 'Duplicate tab', icon: Copy, run: onDuplicate },
    { label: 'Close tab', icon: X, run: onCloseTab },
  ]

  return (
    <>
      <div className="fixed inset-0 z-40" onClick={onClose} onContextMenu={onClose} />
      <div
        role="menu"
        className={cn(
          'absolute left-2 top-full z-50 mt-0.5 min-w-40 rounded-md border border-line bg-overlay p-1',
          'shadow-xl shadow-black/30',
        )}
      >
        {items.map((item) => (
          <button
            key={item.label}
            type="button"
            role="menuitem"
            onClick={(event) => {
              event.stopPropagation()
              item.run()
              onClose()
            }}
            className={cn(
              'flex h-6 w-full items-center gap-2 rounded-sm px-1.5 text-small text-fg-secondary',
              'transition-colors duration-[120ms] hover:bg-accent-subtle hover:text-fg',
            )}
          >
            <item.icon className="size-3.5" />
            {item.label}
          </button>
        ))}
      </div>
    </>
  )
}
