import { FolderInput, Layers, Plus, ShieldCheck, Zap } from 'lucide-react'

import { useApp } from '@/state/store'
import { runCommand } from '@/state/commands'
import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'

/**
 * First launch.
 *
 * Shown once, when there are no workspaces at all. It has one job: explain the
 * two things that make this app different — profiles are isolated, and sessions
 * are not saved unless you say so — then get out of the way.
 */
export function FirstRun() {
  const importing = useApp((s) => s.reloadWorkspaces)
  void importing

  return (
    <div className="wb-grid-bg grid h-full place-items-center bg-base px-8">
      <div className="w-full max-w-md">
        <div className="mb-6 flex items-center gap-3">
          <span
            className="wb-brackets relative grid size-9 place-items-center rounded-sm"
            style={{
              backgroundColor: 'color-mix(in srgb, var(--wb-accent) 18%, transparent)',
              border: '1px solid color-mix(in srgb, var(--wb-rule) 45%, transparent)',
            }}
          >
            <Layers className="size-5" style={{ color: 'var(--wb-accent-2)' }} />
          </span>
          <div>
            {/* The one blackletter in the product. A wordmark can afford to be
                read slowly; nothing else in the chrome can. */}
            <h1 className="wb-wordmark text-xl leading-tight">Workspace Browser</h1>
            <p className="text-small text-fg-muted">A browser stripped down to what you need.</p>
          </div>
        </div>

        <ul className="mb-6 space-y-3">
          <Point icon={ShieldCheck} title="Every tab is its own incognito session">
            Private cookies and storage per tab, destroyed when it closes, nothing on disk. Run
            Odoo 17 and Odoo 19 on different localhost ports side by side — they can never log
            each other out.
          </Point>
          <Point icon={Zap} title="Nothing is saved unless you save it">
            Closing the app throws away your tabs and every trace of browsing data — on purpose.
            When you want a set of tabs back, save a session and load it by name.
          </Point>
        </ul>

        <div className="flex gap-2">
          <Button variant="primary" size="lg" onClick={() => runCommand('workspace.new')}>
            <Plus className="size-4" />
            Create your first workspace
          </Button>
          <Button variant="secondary" size="lg" onClick={() => runCommand('workspace.import')}>
            <FolderInput className="size-4" />
            Import
          </Button>
        </div>

        <p className="mt-5 flex items-center gap-2 text-micro text-fg-muted">
          Everything is reachable from the command palette
          <Kbd keys="Ctrl+K" />
        </p>
      </div>
    </div>
  )
}

function Point({
  icon: Icon,
  title,
  children,
}: {
  icon: typeof Layers
  title: string
  children: React.ReactNode
}) {
  return (
    <li className="flex gap-3">
      <Icon className="mt-0.5 size-4 shrink-0 text-accent" />
      <div>
        <p className="text-small font-medium text-fg">{title}</p>
        <p className="mt-0.5 text-small leading-[18px] text-fg-secondary">{children}</p>
      </div>
    </li>
  )
}

