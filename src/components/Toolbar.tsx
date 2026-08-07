import { useRef } from 'react'
import {
  ArrowLeft,
  ArrowRight,
  Bug,
  Code2,
  Eraser,
  History,
  Home,
  RotateCw,
  Settings,
  Zap,
} from 'lucide-react'
import type { LucideIcon } from 'lucide-react'

import { cn, debugModeOf } from '@/lib/utils'
import { useApp, activeTab, activeWorkspace } from '@/state/store'
import { runCommand, readContext } from '@/state/commands'
import { Kbd } from '@/components/ui/kbd'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/controls'
import { AddressBar } from './AddressBar'
import { FindBar } from './FindBar'

/**
 * The toolbar: 28px, icon-only, and deliberately short.
 *
 * Eight actions plus whatever plugins contribute. Everything else lives in the
 * command palette — a toolbar that grows is a toolbar nobody reads.
 */
export function Toolbar() {
  const tab = useApp(activeTab)
  const workspace = useApp(activeWorkspace)
  const toolbarItems = useApp((s) => s.contributions.toolbarItems)
  const findOpen = useApp((s) => s.findOpen)
  const ctx = readContext()
  const debugMode = tab ? debugModeOf(tab.url) : null

  // Single click toggles plain debug, double-click means assets — so the
  // single-click action waits one double-click interval before firing.
  const debugClickTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  function clickDebug() {
    if (debugClickTimer.current) clearTimeout(debugClickTimer.current)
    debugClickTimer.current = setTimeout(() => {
      debugClickTimer.current = null
      runCommand('core.toggleDebug')
    }, 250)
  }
  function doubleClickDebug() {
    if (debugClickTimer.current) {
      clearTimeout(debugClickTimer.current)
      debugClickTimer.current = null
    }
    runCommand('core.toggleDebugAssets')
  }

  return (
    <div
      data-region="toolbar"
      className="wb-divider-b flex h-7 shrink-0 items-center gap-0.5 bg-surface px-1.5"
    >
      <ToolbarButton
        icon={ArrowLeft}
        label="Back"
        accelerator="Alt+Left"
        disabled={!ctx.canGoBack}
        onClick={() => runCommand('nav.back')}
      />
      <ToolbarButton
        icon={ArrowRight}
        label="Forward"
        accelerator="Alt+Right"
        disabled={!ctx.canGoForward}
        onClick={() => runCommand('nav.forward')}
      />
      <ToolbarButton
        icon={RotateCw}
        label="Reload"
        accelerator="Ctrl+R"
        disabled={!tab}
        onClick={() => runCommand('nav.reload')}
      />
      <ToolbarButton
        icon={Zap}
        label="Hard reload"
        hint="Rebuilds the webview — empties the cache and clears back/forward"
        accelerator="Ctrl+Shift+R"
        disabled={!tab}
        onClick={() => runCommand('nav.hardReload')}
      />
      <ToolbarButton
        icon={Home}
        label="Start page"
        hint="A fresh page with a URL bar — the workspace home is one click away from it"
        disabled={!tab}
        onClick={() => runCommand('nav.home')}
      />

      <Separator />

      {/* Find borrows the address bar's slot: it cannot float over the page,
          because native content views paint above the chrome. */}
      {findOpen ? <FindBar /> : <AddressBar />}

      <Separator />

      {/* Plugin toolbar contributions land here, before the workspace actions,
          so the two rightmost buttons never move. */}
      {toolbarItems
        .filter((item) => item.placement === 'primary')
        .map((item) => (
          <ToolbarButton
            key={item.command}
            icon={Code2}
            label={item.tooltip ?? item.command}
            hint="Provided by a plugin"
            onClick={() => runCommand(item.command)}
          />
        ))}

      <ToolbarButton
        icon={Bug}
        label={debugMode ? `Debug mode: ${debugMode}` : 'Debug mode'}
        hint={
          debugMode
            ? 'On — click to turn off (navigates with ?debug=0), double-click for ?debug=assets'
            : 'Click for ?debug=1 — double-click for ?debug=assets'
        }
        accelerator="Ctrl+."
        active={Boolean(debugMode)}
        disabled={!tab}
        onClick={clickDebug}
        onDoubleClick={doubleClickDebug}
      />
      <ToolbarButton
        icon={Eraser}
        label="Erase everything"
        hint="Closes every tab and destroys all stored data — like restarting in incognito"
        disabled={!workspace}
        onClick={() => runCommand('workspace.clearData')}
      />

      <Separator />

      <ToolbarButton
        icon={History}
        label="Sessions"
        hint="Save or load a set of tabs — nothing is saved automatically"
        accelerator="Ctrl+Shift+S"
        disabled={!workspace}
        onClick={() => runCommand('session.manage')}
      />
      <ToolbarButton
        icon={Code2}
        label="Toggle DevTools"
        accelerator="Ctrl+Shift+I"
        disabled={!ctx.hasActiveTab || !ctx.devtoolsAllowed}
        hint={
          workspace && !workspace.settings.devtools
            ? 'DevTools are disabled for this workspace'
            : undefined
        }
        onClick={() => runCommand('core.devtools')}
      />
      <ToolbarButton
        icon={Settings}
        label="Workspace settings"
        disabled={!workspace}
        onClick={() => runCommand('workspace.settings')}
      />
    </div>
  )
}

function Separator() {
  return <span aria-hidden className="mx-1 h-3.5 w-px shrink-0 bg-line" />
}

interface ToolbarButtonProps {
  icon: LucideIcon
  label: string
  hint?: string | undefined
  accelerator?: string
  /** Lit in the accent colour — a mode that is currently on, not a hover. */
  active?: boolean
  disabled?: boolean
  onClick: () => void
  onDoubleClick?: () => void
}

function ToolbarButton({
  icon: Icon,
  label,
  hint,
  accelerator,
  active,
  disabled,
  onClick,
  onDoubleClick,
}: ToolbarButtonProps) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <button
          type="button"
          onClick={onClick}
          onDoubleClick={onDoubleClick}
          disabled={disabled}
          aria-label={label}
          aria-pressed={active}
          className={cn(
            'grid size-6 shrink-0 place-items-center rounded text-fg-secondary',
            'transition-colors duration-[120ms]',
            'hover:bg-raised hover:text-fg',
            'disabled:pointer-events-none disabled:opacity-30',
            active && 'bg-accent-subtle text-accent shadow-[0_0_9px_-2px_var(--wb-accent)] hover:text-accent',
          )}
        >
          <Icon className="size-3.5" />
        </button>
      </TooltipTrigger>
      <TooltipContent side="bottom" className="max-w-64 flex-col items-start gap-1">
        <span className="flex items-center gap-2">
          <span className="text-fg">{label}</span>
          {accelerator && <Kbd keys={accelerator} />}
        </span>
        {hint && <span className="text-fg-muted">{hint}</span>}
      </TooltipContent>
    </Tooltip>
  )
}
