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
          {/* The mark, the name, the host. Earlier passes wrapped this in
              counter-rotating reticle rings, then concentric halo rings; both
              were ornament around an identity that is only three facts. The
              mark is already a bordered plate, so a ring around it is a second
              border doing nothing. */}
          <span className="scale-[2.4]">
            <WorkspaceGlyph workspace={workspace} active />
          </span>
          <p className="mt-6 text-xl font-medium tracking-[-0.01em] text-fg">{workspace.name}</p>
          {home ? (
            <p className="wb-data mt-2 flex items-center gap-2 text-micro text-fg-secondary">
              <span aria-hidden className="wb-dot wb-dot-on" />
              {displayHost(home)}
            </p>
          ) : (
            <p className="wb-label mt-2">no home set</p>
          )}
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
