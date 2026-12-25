import { Plus } from 'lucide-react'

import { cn, displayHost } from '@/lib/utils'
import { useApp } from '@/state/store'
import { runCommand } from '@/state/commands'
import { Kbd } from '@/components/ui/kbd'
import { WorkspaceGlyph } from '@/components/WorkspaceRail'

/**
 * The app's home: a workspace chooser.
 *
 * Shown when workspaces exist but none is active — which is every fresh
 * launch, since nothing is auto-activated on boot. Nothing loads, no request
 * leaves the app, until the user picks a workspace here (or in the rail).
 */
export function WorkspaceHome() {
  const workspaces = useApp((s) => s.workspaces)
  const activate = useApp((s) => s.activateWorkspace)

  return (
    <div className="wb-grid-bg grid h-full place-items-center overflow-y-auto bg-base px-8 py-10">
      {/* A list with hairline separators, not a grid of cards. Six bordered
          boxes is the exact SaaS pattern this design is trying to get away
          from, and it fails the product too: workspaces are a roster of
          environments to scan down, so a column with aligned columns of data
          reads faster than tiles that have to be visually re-parsed. */}
      <div className="w-full max-w-xl">
        <p className="wb-label mb-2">isolated profiles</p>
        <h1 className="text-xl font-semibold tracking-[-0.015em] text-fg">Choose a workspace</h1>
        <p className="mt-1 text-small text-fg-secondary">
          Each workspace is its own isolated world — nothing loads until you pick one.
        </p>

        <div className="mt-7 border-t border-line-subtle">
          {workspaces.map((workspace, index) => (
            <button
              key={workspace.id}
              type="button"
              onClick={() => void activate(workspace.id)}
              className={cn(
                'group relative flex w-full items-center gap-3.5 border-b border-line-subtle py-2.5 pl-3 pr-2 text-left',
                'transition-colors duration-[120ms] hover:bg-surface',
                // Red marks the row you are about to act on, and only that
                // row. Five permanently red marks would make the accent
                // decoration rather than a signal.
                'before:absolute before:inset-y-0 before:left-0 before:w-0.5 before:bg-transparent',
                'hover:before:bg-accent focus-visible:before:bg-accent',
              )}
            >
              <WorkspaceGlyph workspace={workspace} />
              <span className="min-w-0 flex-1 truncate text-small font-medium text-fg">
                {workspace.name}
              </span>
              <span className="wb-data shrink-0 text-micro text-fg-secondary">
                {displayHost(workspace.baseUrl) || '—'}
              </span>
              {index < 9 && (
                <Kbd
                  keys={`Ctrl+${index + 1}`}
                  className="shrink-0 opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100"
                />
              )}
            </button>
          ))}

          <button
            type="button"
            onClick={() => runCommand('workspace.new')}
            className="flex w-full items-center gap-3.5 border-b border-line-subtle py-2.5 pl-3 pr-2 text-left text-fg-muted transition-colors duration-[120ms] hover:bg-surface hover:text-fg"
          >
            <span className="grid size-5 shrink-0 place-items-center">
              <Plus className="size-3.5" />
            </span>
            <span className="text-small">New workspace</span>
          </button>
        </div>
      </div>
    </div>
  )
}
