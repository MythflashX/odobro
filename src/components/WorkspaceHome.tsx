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
      <div className="w-full max-w-2xl">
        <p className="wb-label mb-2 text-center">isolated profiles</p>
        <h1
          className="text-center text-xl font-semibold uppercase tracking-[0.14em] text-fg"
          style={{ fontFamily: 'var(--font-caps)' }}
        >
          Choose a workspace
        </h1>
        <p className="mt-1 text-center text-small text-fg-muted">
          Each workspace is its own isolated world — nothing loads until you pick one.
        </p>

        <div className="mt-8 flex flex-wrap justify-center gap-3">
          {workspaces.map((workspace, index) => (
            <button
              key={workspace.id}
              type="button"
              onClick={() => void activate(workspace.id)}
              className={cn(
                'group relative flex w-40 flex-col items-center gap-3 rounded-lg border border-line bg-surface px-4 py-6',
                'transition-[color,background-color,border-color,box-shadow] duration-[120ms]',
                'hover:border-accent hover:bg-raised hover:shadow-[0_0_16px_-6px_var(--wb-accent)]',
              )}
            >
              <span className="scale-[2]">
                <WorkspaceGlyph workspace={workspace} active />
              </span>
              <span className="mt-2 max-w-full truncate text-small font-medium text-fg">
                {workspace.name}
              </span>
              <span className="max-w-full truncate font-mono text-micro text-fg-muted">
                {displayHost(workspace.baseUrl) || 'no home page'}
              </span>
              {index < 9 && (
                <Kbd
                  keys={`Ctrl+${index + 1}`}
                  className="opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100"
                />
              )}
            </button>
          ))}

          <button
            type="button"
            onClick={() => runCommand('workspace.new')}
            className="flex w-40 flex-col items-center justify-center gap-2 rounded-lg border border-dashed border-line px-4 py-6 text-fg-muted transition-colors duration-[120ms] hover:border-accent hover:text-accent"
          >
            <Plus className="size-6" />
            <span className="text-small">New workspace</span>
          </button>
        </div>
      </div>
    </div>
  )
}
