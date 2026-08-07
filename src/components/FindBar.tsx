import { useEffect, useRef, useState } from 'react'
import { ChevronDown, ChevronUp, TextSearch, X } from 'lucide-react'

import * as ipc from '@/lib/ipc'
import { cn } from '@/lib/utils'
import { useApp, activeTab } from '@/state/store'

/**
 * Find-in-page, living in the toolbar row.
 *
 * It cannot float over the page the way a browser's find bar does: content
 * webviews are native views that paint *above* the chrome, so anything drawn
 * over the page would be invisible. The toolbar row is chrome-owned pixels —
 * the search field borrows the address bar's slot while it is open.
 *
 * The highlighting itself is the engine's own find machinery (WebKit's
 * `FindController`), so matches look and scroll exactly as they would in any
 * WebKit browser. Match counts arrive by event — see `wb://find`.
 */
export function FindBar() {
  const tab = useApp(activeTab)
  const setFindOpen = useApp((s) => s.setFindOpen)
  const inputRef = useRef<HTMLInputElement>(null)
  const [query, setQuery] = useState('')
  const [matches, setMatches] = useState<number | null>(null)

  // The start page has no webview, so there is nothing to search.
  const tabId = tab && tab.url !== 'about:blank' ? tab.id : null

  // Ctrl+F usually arrives while a content webview holds native focus; DOM
  // autoFocus alone cannot pull keys away from a sibling native view. Take
  // native focus for the chrome first, then re-assert focus on the input.
  useEffect(() => {
    void ipc.webview.focusChrome().catch(() => {})
    const raf = requestAnimationFrame(() => inputRef.current?.focus())
    return () => cancelAnimationFrame(raf)
  }, [])

  // Live search, debounced a beat so half-typed words don't churn the engine.
  useEffect(() => {
    if (!tabId) return
    const value = query.trim()
    const timer = setTimeout(() => {
      if (value) {
        void ipc.find.start(tabId, value).catch(() => {})
      } else {
        void ipc.find.stop(tabId).catch(() => {})
        setMatches(null)
      }
    }, 160)
    return () => clearTimeout(timer)
  }, [query, tabId])

  // Match counts pushed from the engine.
  useEffect(() => {
    const pending = ipc.events.onFind((status) => {
      if (status.tabId === tabId) setMatches(status.matches)
    })
    return () => {
      void pending.then((unlisten) => unlisten())
    }
  }, [tabId])

  // Highlights must not outlive the bar (or survive a tab switch).
  useEffect(() => {
    return () => {
      if (tabId) void ipc.find.stop(tabId).catch(() => {})
    }
  }, [tabId])

  function close() {
    setFindOpen(false)
    // Hand focus back to the page so its own shortcuts work again.
    if (tab) void ipc.tabs.activate(tab.id).catch(() => {})
  }

  function step(forward: boolean) {
    if (!tabId || !query.trim()) return
    void (forward ? ipc.find.next(tabId) : ipc.find.prev(tabId)).catch(() => {})
  }

  const showCount = tabId !== null && query.trim() !== '' && matches !== null

  return (
    <div
      className={cn(
        'flex h-5 min-w-0 flex-1 items-center gap-1.5 rounded border border-accent-2 bg-sunken px-1.5',
        'shadow-[0_0_10px_-3px_var(--wb-accent-2)]',
      )}
    >
      <TextSearch className="size-3 shrink-0 text-accent-2" />
      <input
        ref={inputRef}
        autoFocus
        value={query}
        spellCheck={false}
        autoComplete="off"
        placeholder={tabId ? 'Find in page' : 'Nothing to search on the start page'}
        disabled={!tabId}
        onChange={(event) => setQuery(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            event.preventDefault()
            step(!event.shiftKey)
          } else if (event.key === 'Escape') {
            event.preventDefault()
            close()
          }
        }}
        className={cn(
          'wb-selectable min-w-0 flex-1 bg-transparent font-mono text-micro text-fg caret-accent-2',
          'placeholder:font-sans placeholder:text-fg-muted focus:outline-none',
        )}
        aria-label="Find in page"
      />
      {showCount && (
        <span
          className={cn(
            'shrink-0 text-micro tabular-nums',
            matches === 0 ? 'text-warning' : 'text-fg-muted',
          )}
        >
          {matches === 0 ? 'No matches' : `${matches} match${matches === 1 ? '' : 'es'}`}
        </span>
      )}
      <FindButton label="Previous match (Shift+Enter)" onClick={() => step(false)}>
        <ChevronUp className="size-3" />
      </FindButton>
      <FindButton label="Next match (Enter)" onClick={() => step(true)}>
        <ChevronDown className="size-3" />
      </FindButton>
      <FindButton label="Close (Esc)" onClick={close}>
        <X className="size-3" />
      </FindButton>
    </div>
  )
}

function FindButton({
  label,
  onClick,
  children,
}: {
  label: string
  onClick: () => void
  children: React.ReactNode
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-label={label}
      title={label}
      className={cn(
        'grid size-4 shrink-0 place-items-center rounded text-fg-secondary',
        'transition-colors duration-[120ms] hover:bg-raised hover:text-fg',
      )}
    >
      {children}
    </button>
  )
}
