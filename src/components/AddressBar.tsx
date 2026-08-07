import { useEffect, useRef, useState } from 'react'
import { Lock, Search, ShieldAlert } from 'lucide-react'

import * as ipc from '@/lib/ipc'
import { cn, splitUrl } from '@/lib/utils'
import { useApp, activeTab } from '@/state/store'

/**
 * The address bar — collapsed to a readout until you need it.
 *
 * Default state is a compact, non-interactive origin label. `Ctrl+L` (or a
 * click) expands it into an input with the full URL selected. This is the
 * single biggest departure from browser chrome: the URL is a developer tool,
 * not a permanent fixture, and it earns its pixels only on demand.
 */
export function AddressBar() {
  const tab = useApp(activeTab)
  const open = useApp((s) => s.addressBarOpen)
  const alwaysVisible = useApp((s) => s.preferences.addressBarAlwaysVisible)
  const setOpen = useApp((s) => s.setAddressBarOpen)
  const navigate = useApp((s) => s.navigate)
  const openTab = useApp((s) => s.openTab)

  const inputRef = useRef<HTMLInputElement>(null)
  const [draft, setDraft] = useState('')

  useEffect(() => {
    if (!open) return
    setDraft(tab?.url && tab.url !== 'about:blank' ? tab.url : '')
    // Ctrl+L from a page leaves native focus on the content webview; the
    // chrome must take it before DOM focus means anything.
    void ipc.webview.focusChrome().catch(() => {})
    // Focus after the input has mounted; selecting the whole value is what
    // makes Ctrl+L → type → Enter work without a manual select-all.
    const raf = requestAnimationFrame(() => {
      inputRef.current?.focus()
      inputRef.current?.select()
    })
    return () => cancelAnimationFrame(raf)
  }, [open, tab?.url])

  function commit(inNewTab = false) {
    const value = draft.trim()
    if (!value) {
      setOpen(false)
      return
    }
    // Alt sends the URL to a fresh tab instead of the current one — with the
    // draft preselected by Ctrl+L, Alt+Enter/Alt+Tab duplicates the page.
    void (inNewTab ? openTab(value) : navigate(value))
    if (!alwaysVisible) setOpen(false)
  }

  if (!tab) {
    return <div className="min-w-0 flex-1" />
  }

  const isStartPage = tab.url === 'about:blank'

  if (!open) {
    return (
      <button
        type="button"
        onClick={() => setOpen(true)}
        title={isStartPage ? 'Ctrl+L to enter a URL' : `${tab.url}\nCtrl+L to edit`}
        className={cn(
          'group flex h-5 min-w-0 flex-1 items-center gap-1.5 rounded px-1.5',
          'text-left transition-colors duration-[120ms] hover:bg-raised',
        )}
      >
        {isStartPage ? (
          // A start page has no origin to vouch for — no padlock, no warning.
          <span className="truncate font-mono text-micro text-fg-muted">Start page</span>
        ) : (
          <>
            <SecurityGlyph url={tab.url} />
            <UrlReadout url={tab.url} />
          </>
        )}
        <span className="ml-auto shrink-0 pl-2 text-micro text-fg-muted opacity-0 transition-opacity duration-[120ms] group-hover:opacity-100">
          Ctrl+L
        </span>
      </button>
    )
  }

  return (
    <div
      className={cn(
        'flex h-5 min-w-0 flex-1 items-center gap-1.5 rounded border border-accent-2 bg-sunken px-1.5',
        'shadow-[0_0_10px_-3px_var(--wb-accent-2)]',
      )}
    >
      <Search className="size-3 shrink-0 text-accent-2" />
      <input
        ref={inputRef}
        value={draft}
        spellCheck={false}
        autoComplete="off"
        placeholder="Enter a URL"
        onChange={(event) => setDraft(event.target.value)}
        onBlur={() => {
          if (!alwaysVisible) setOpen(false)
        }}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            event.preventDefault()
            commit(event.altKey)
          } else if (event.key === 'Tab' && event.altKey) {
            event.preventDefault()
            commit(true)
          } else if (event.key === 'Escape') {
            event.preventDefault()
            setOpen(false)
          }
        }}
        className={cn(
          'wb-selectable min-w-0 flex-1 bg-transparent font-mono text-micro text-fg caret-accent-2',
          'placeholder:font-sans placeholder:text-fg-muted focus:outline-none',
        )}
        aria-label="Address bar"
      />
    </div>
  )
}

/** Padlock for https, warning for anything else. The one security affordance kept. */
function SecurityGlyph({ url }: { url: string }) {
  const { secure } = splitUrl(url)
  if (url === 'about:blank') return <span aria-hidden className="size-3 shrink-0" />
  return secure ? (
    <Lock className="size-3 shrink-0 text-fg-muted" aria-label="Secure connection" />
  ) : (
    <ShieldAlert className="size-3 shrink-0 text-warning" aria-label="Not secure" />
  )
}

/** Origin in full contrast, path dimmed — readable at 11px without truncation games. */
function UrlReadout({ url }: { url: string }) {
  if (url === 'about:blank') {
    return <span className="truncate font-mono text-micro text-fg-muted">New tab</span>
  }
  const { origin, rest } = splitUrl(url)
  return (
    <span className="min-w-0 truncate font-mono text-micro">
      <span className="text-fg">{origin}</span>
      <span className="text-fg-muted">{rest}</span>
    </span>
  )
}
