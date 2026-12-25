import { useState } from 'react'
import { FolderInput, FolderOutput, PanelLeftClose, PanelLeftOpen, Plus, Settings2 } from 'lucide-react'

import { cn } from '@/lib/utils'
import { useApp } from '@/state/store'
import { runCommand } from '@/state/commands'
import { Kbd } from '@/components/ui/kbd'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/controls'
import type { Workspace } from '@/types'

/**
 * The left rail: the app's primary navigation.
 *
 * Collapsed it is a 52px column of workspace marks — close to a launcher, far
 * from a bookmarks bar. Expanded it shows names. Drag reorders.
 */
export function WorkspaceRail() {
  const workspaces = useApp((s) => s.workspaces)
  const activeId = useApp((s) => s.activeWorkspaceId)
  const expanded = useApp((s) => s.sidebarExpanded)
  const activate = useApp((s) => s.activateWorkspace)
  const reorder = useApp((s) => s.reorderWorkspaces)

  const [draggingId, setDraggingId] = useState<string | null>(null)
  const [overId, setOverId] = useState<string | null>(null)

  function handleDrop(targetId: string) {
    if (!draggingId || draggingId === targetId) return
    const ids = workspaces.map((w) => w.id)
    const from = ids.indexOf(draggingId)
    const to = ids.indexOf(targetId)
    if (from < 0 || to < 0) return

    ids.splice(to, 0, ...ids.splice(from, 1))
    void reorder(ids)
    setDraggingId(null)
    setOverId(null)
  }

  return (
    <nav
      data-region="rail"
      aria-label="Workspaces"
      className={cn(
        // No width transition, deliberately: the pages beside the rail are
        // native views repositioned over IPC, so they can only chase a CSS
        // tween in laggy steps. Snapping keeps chrome and page in one frame.
        'wb-divider-r flex h-full shrink-0 flex-col bg-surface',
        expanded ? 'w-52' : 'w-13',
      )}
      style={{ width: expanded ? 'var(--wb-rail-width-expanded)' : 'var(--wb-rail-width)' }}
    >
      <div className="flex-1 overflow-y-auto overflow-x-hidden px-2 py-2">
        <ul className="flex flex-col gap-0.5">
          {workspaces.map((workspace, index) => (
            <li key={workspace.id}>
              <WorkspaceButton
                workspace={workspace}
                index={index}
                active={workspace.id === activeId}
                expanded={expanded}
                isOver={overId === workspace.id && draggingId !== workspace.id}
                onSelect={() => void activate(workspace.id)}
                onDragStart={() => setDraggingId(workspace.id)}
                onDragEnd={() => {
                  setDraggingId(null)
                  setOverId(null)
                }}
                onDragOver={() => setOverId(workspace.id)}
                onDrop={() => handleDrop(workspace.id)}
              />
            </li>
          ))}
        </ul>

        <button
          type="button"
          onClick={() => runCommand('workspace.new')}
          className={cn(
            'mt-1 flex h-9 w-full items-center gap-2.5 rounded-md border border-dashed border-line',
            'text-fg-muted transition-colors duration-[120ms]',
            'hover:border-accent hover:text-accent',
            expanded ? 'px-2.5' : 'justify-center px-0',
          )}
          aria-label="New workspace"
        >
          <Plus className="size-4 shrink-0" />
          {expanded && <span className="truncate text-small">New workspace</span>}
        </button>
      </div>

      <div className="wb-divider-t flex flex-col gap-0.5 p-2">
        <RailAction
          icon={expanded ? PanelLeftClose : PanelLeftOpen}
          label={expanded ? 'Collapse' : 'Expand'}
          expanded={expanded}
          onClick={() => useApp.getState().toggleSidebar()}
        />
        <RailAction
          icon={FolderOutput}
          label="Save workspace"
          expanded={expanded}
          onClick={() => runCommand('workspace.export')}
        />
        <RailAction
          icon={FolderInput}
          label="Import workspace"
          expanded={expanded}
          onClick={() => runCommand('workspace.import')}
        />
        <RailAction
          icon={Settings2}
          label="Preferences"
          expanded={expanded}
          onClick={() => runCommand('core.preferences')}
        />
      </div>
    </nav>
  )
}

/** A quiet utility button in the rail's bottom section. */
function RailAction({
  icon: Icon,
  label,
  expanded,
  onClick,
}: {
  icon: typeof Settings2
  label: string
  expanded: boolean
  onClick: () => void
}) {
  const button = (
    <button
      type="button"
      onClick={onClick}
      className={cn(
        'flex h-8 w-full items-center gap-2.5 rounded-md text-fg-muted',
        'transition-colors duration-[120ms] hover:bg-raised hover:text-fg',
        expanded ? 'px-2.5' : 'justify-center px-0',
      )}
      aria-label={label}
    >
      <Icon className="size-4 shrink-0" />
      {expanded && <span className="truncate text-small">{label}</span>}
    </button>
  )

  if (expanded) return button

  return (
    <Tooltip>
      <TooltipTrigger asChild>{button}</TooltipTrigger>
      <TooltipContent side="right">
        <span className="text-fg">{label}</span>
      </TooltipContent>
    </Tooltip>
  )
}

interface WorkspaceButtonProps {
  workspace: Workspace
  index: number
  active: boolean
  expanded: boolean
  isOver: boolean
  onSelect: () => void
  onDragStart: () => void
  onDragEnd: () => void
  onDragOver: () => void
  onDrop: () => void
}

function WorkspaceButton({
  workspace,
  index,
  active,
  expanded,
  isOver,
  onSelect,
  onDragStart,
  onDragEnd,
  onDragOver,
  onDrop,
}: WorkspaceButtonProps) {
  const accent = workspace.accent ?? undefined

  const button = (
    <button
      type="button"
      draggable
      onClick={onSelect}
      onContextMenu={(event) => {
        event.preventDefault()
        useApp.getState().setOverlay({ kind: 'workspaceSettings', workspaceId: workspace.id })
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
      aria-current={active ? 'page' : undefined}
      className={cn(
        'group relative flex h-9 w-full items-center gap-2.5 rounded-md',
        'transition-colors duration-[120ms]',
        expanded ? 'px-2.5' : 'justify-center px-0',
        active
          ? 'wb-brackets bg-accent-subtle text-fg'
          : 'text-fg-secondary hover:bg-raised hover:text-fg',
        isOver && 'ring-1 ring-accent',
      )}
      style={accent && active ? { backgroundColor: `${accent}22` } : undefined}
    >
      {/* Active marker: a 2px bar, not a filled pill. Reads at a glance
          without adding a second surface colour. */}
      <span
        aria-hidden
        className={cn(
          'absolute left-0 top-1/2 h-4 w-0.5 -translate-y-1/2 rounded-r-full transition-opacity duration-[120ms]',
          active ? 'opacity-100' : 'opacity-0',
        )}
        style={{ backgroundColor: accent ?? 'var(--wb-accent)' }}
      />
      <WorkspaceGlyph workspace={workspace} active={active} />
      {expanded && <span className="truncate text-small font-medium">{workspace.name}</span>}
      {expanded && index < 9 && (
        <Kbd keys={`Ctrl+${index + 1}`} className="ml-auto opacity-0 group-hover:opacity-100" />
      )}
    </button>
  )

  if (expanded) return button

  return (
    <Tooltip>
      <TooltipTrigger asChild>{button}</TooltipTrigger>
      <TooltipContent side="right">
        <span className="text-fg">{workspace.name}</span>
        {index < 9 && <Kbd keys={`Ctrl+${index + 1}`} />}
      </TooltipContent>
    </Tooltip>
  )
}

/**
 * A workspace's mark. An emoji if the icon looks like one, otherwise the first
 * two initials over the workspace accent — deterministic, so a workspace looks
 * the same every launch without anyone picking an icon.
 */
export function WorkspaceGlyph({
  workspace,
  active,
  size = 'md',
}: {
  workspace: Workspace
  active?: boolean
  size?: 'sm' | 'md'
}) {
  const isEmoji = /\p{Extended_Pictographic}/u.test(workspace.icon)
  const accent = workspace.accent ?? 'var(--wb-accent)'
  const initials = workspace.name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((word) => word[0]?.toUpperCase() ?? '')
    .join('')

  return (
    <span
      aria-hidden
      className={cn(
        'grid shrink-0 place-items-center rounded font-semibold',
        size === 'md' ? 'size-5 text-[10px]' : 'size-4 text-[9px]',
        isEmoji && 'text-[13px]',
      )}
      style={
        isEmoji
          ? undefined
          : {
              // An illuminated initial, not a filled chip. A solid accent
              // block is fine once in a rail, but the chooser shows every
              // workspace at once and six saturated tiles swamp the page —
              // the tint plus a hairline reads as the same mark, quietly.
              fontFamily: 'var(--font-caps)',
              backgroundColor: active
                ? `color-mix(in srgb, ${accent} 22%, transparent)`
                : 'color-mix(in srgb, var(--wb-text-muted) 10%, transparent)',
              border: `1px solid ${active ? accent : 'var(--wb-border)'}`,
              color: active ? 'var(--wb-text)' : 'var(--wb-text-secondary)',
            }
      }
    >
      {isEmoji ? workspace.icon : initials || '?'}
    </span>
  )
}
