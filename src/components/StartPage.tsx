import { useRef, useState } from 'react'
import { ArrowRight, Search } from 'lucide-react'

import { cn, displayHost } from '@/lib/utils'
import { useApp } from '@/state/store'
import { Kbd } from '@/components/ui/kbd'
import { WorkspaceGlyph } from './WorkspaceRail'
import type { Workspace } from '@/types'

/**
 * The start page — what a tab at `about:blank` shows.
 *
 * This is chrome, not content: a blank tab owns no native webview, so React
 * renders straight into the content hole. That is what makes it instant and
 * memory-free, and it is also why the page can reach app state directly.
 *
 * One input, centred, like every browser's new-tab page — except the input is
 * an address bar, not a search engine. Typing here is the same as typing in
 * the address bar; a bare host works (`localhost:8069`, `github.com`).
 */
export function StartPage({ workspace }: { workspace: Workspace }) {
  const navigate = useApp((s) => s.navigate)
  const inputRef = useRef<HTMLInputElement>(null)
  const [draft, setDraft] = useState('')

  const home = workspace.baseUrl !== 'about:blank' ? workspace.baseUrl : null

  function commit() {
    const value = draft.trim()
    if (!value) return
    setDraft('')
    void navigate(value)
  }

  return (
    <div className="wb-grid-bg absolute inset-0 grid place-items-center overflow-y-auto bg-base">
      <div className="w-full max-w-xl -translate-y-8 px-8">
        <div className="mb-8 flex flex-col items-center">
          {/* Targeting reticle: two counter-rotating rings and four crosshair
              ticks around the workspace mark. Idle-screen decoration only —
              the global reduced-motion override stops the spin. */}
          <div className="relative grid size-24 place-items-center">
            <span
              aria-hidden
              className="wb-spin-slow absolute inset-0 rounded-full border border-dashed border-accent-2/40"
            />
            <span
              aria-hidden
              className="wb-spin-rev absolute inset-2.5 rounded-full border border-line-strong/60 [border-top-color:var(--wb-accent)]"
            />
            <Crosshair />
            <span className="scale-[2.2]">
              <WorkspaceGlyph workspace={workspace} active />
            </span>
          </div>
          <p className="mt-5 font-mono text-md font-semibold uppercase tracking-[0.22em] text-fg">
            {workspace.name}
          </p>
          <p className="wb-label mt-1.5 text-accent-2">
            {home ? `link · ${displayHost(home)}` : 'standby'}
          </p>
        </div>

        <div
          className={cn(
            'wb-brackets relative flex h-11 items-center gap-2.5 rounded-md border border-line bg-sunken px-4',
            'transition-colors duration-[120ms]',
            'focus-within:border-accent-2 focus-within:bg-base',
          )}
        >
          <Search className="size-4 shrink-0 text-accent-2" />
          <input
            ref={inputRef}
            autoFocus
            value={draft}
            spellCheck={false}
            autoComplete="off"
            placeholder="Enter a URL — localhost:8069, github.com…"
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                event.preventDefault()
                commit()
              }
            }}
            className={cn(
              'wb-selectable min-w-0 flex-1 bg-transparent font-mono text-small text-fg caret-accent-2',
              'placeholder:font-sans placeholder:text-fg-muted focus:outline-none',
            )}
            aria-label="Go to URL"
          />
          {draft.trim() && (
            <button
              type="button"
              onClick={commit}
              aria-label="Go"
              className="grid size-6 shrink-0 place-items-center rounded-sm bg-accent text-accent-fg"
            >
              <ArrowRight className="size-3.5" />
            </button>
          )}
        </div>

        {home && (
          <div className="mt-4 flex justify-center">
            <button
              type="button"
              onClick={() => void navigate(home)}
              className={cn(
                'flex items-center gap-1.5 rounded-md border border-line px-3 py-1',
                'font-mono text-small text-fg-secondary transition-colors duration-[120ms]',
                'hover:border-accent hover:text-fg',
              )}
            >
              {displayHost(home)}
              <ArrowRight className="size-3 text-fg-muted" />
            </button>
          </div>
        )}

        <p className="mt-8 flex items-center justify-center gap-2 text-micro text-fg-muted">
          Fresh page, same profile — press
          <Kbd keys="Ctrl+K" />
          for commands
        </p>
      </div>
    </div>
  )
}

/** Four static crosshair ticks at the reticle's cardinal points. */
function Crosshair() {
  return (
    <>
      <span aria-hidden className="absolute -top-1 left-1/2 h-2 w-px -translate-x-1/2 bg-accent-2/70" />
      <span aria-hidden className="absolute -bottom-1 left-1/2 h-2 w-px -translate-x-1/2 bg-accent-2/70" />
      <span aria-hidden className="absolute -left-1 top-1/2 h-px w-2 -translate-y-1/2 bg-accent-2/70" />
      <span aria-hidden className="absolute -right-1 top-1/2 h-px w-2 -translate-y-1/2 bg-accent-2/70" />
    </>
  )
}
