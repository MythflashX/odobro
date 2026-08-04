import { clsx, type ClassValue } from 'clsx'
import { twMerge } from 'tailwind-merge'

/** Conditional class names with Tailwind conflict resolution. */
export function cn(...inputs: ClassValue[]): string {
  return twMerge(clsx(inputs))
}

/** `1.4 GB`, `812 MB`, `24 KB`. */
export function formatBytes(bytes: number): string {
  if (bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  const exponent = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1)
  const value = bytes / 1024 ** exponent
  return `${value >= 100 || exponent === 0 ? Math.round(value) : value.toFixed(1)} ${units[exponent]}`
}

/** Relative time for session lists: `just now`, `12m ago`, `3d ago`. */
export function formatRelative(timestampMs: number, now = Date.now()): string {
  const seconds = Math.max(0, Math.round((now - timestampMs) / 1000))
  if (seconds < 45) return 'just now'
  const minutes = Math.round(seconds / 60)
  if (minutes < 60) return `${minutes}m ago`
  const hours = Math.round(minutes / 60)
  if (hours < 24) return `${hours}h ago`
  const days = Math.round(hours / 24)
  if (days < 30) return `${days}d ago`
  return new Date(timestampMs).toLocaleDateString(undefined, { month: 'short', day: 'numeric' })
}

/**
 * The part of a URL worth reading at a glance.
 *
 * The address bar shows the full URL; tabs and status readouts show this.
 */
export function displayHost(url: string): string {
  if (!url || url === 'about:blank') return 'New tab'
  try {
    return new URL(url).host.replace(/^www\./, '')
  } catch {
    return url
  }
}

/**
 * Splits a URL so the origin can be emphasised and the rest dimmed — the one
 * piece of address-bar chrome worth keeping, because it is a security signal.
 */
/** Whether a hostname resolves to this machine. */
function isLoopback(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/^\[|\]$/g, '')
  return (
    host === 'localhost' ||
    host.endsWith('.localhost') ||
    host === '::1' ||
    /^127\.\d+\.\d+\.\d+$/.test(host)
  )
}

export function splitUrl(url: string): { origin: string; rest: string; secure: boolean } {
  try {
    const parsed = new URL(url)
    return {
      origin: parsed.host.replace(/^www\./, ''),
      rest: `${parsed.pathname === '/' ? '' : parsed.pathname}${parsed.search}${parsed.hash}`,
      // Loopback counts as secure, the same way every browser treats it as a
      // trustworthy origin. Warning about `http://localhost:3000` would put a
      // red shield on the address a developer looks at all day.
      secure: parsed.protocol === 'https:' || isLoopback(parsed.hostname),
    }
  } catch {
    return { origin: url, rest: '', secure: false }
  }
}

/**
 * The debug flag a URL currently carries, or `null` when debug is off.
 *
 * Follows the Odoo convention — `?debug=assets`, `?debug=1`, `?debug=assets,tests`
 * — since a framework dev server is what this browser points at all day. The
 * check is framework-agnostic: it only reads the `debug` query parameter.
 */
export function debugModeOf(url: string): string | null {
  try {
    const value = new URL(url).searchParams.get('debug')
    return value && value !== '0' ? value : null
  } catch {
    return null
  }
}

/**
 * Toggles debug mode in a URL. `mode` is what "on" means: `1` for plain
 * debug, `assets` for debug with assets.
 *
 * A plain toggle treats any active debug flavour as on (so it always turns
 * debug off), while requesting `assets` from plain debug upgrades in place —
 * only a second `assets` request turns it off.
 *
 * Turning off sets an explicit `debug=0` rather than dropping the parameter,
 * because Odoo persists debug mode in the server session — only an explicit
 * zero clears it. Everything else in the URL (path, other parameters, the
 * fragment) is preserved.
 *
 * Returns `null` for URLs where the toggle is meaningless (`about:blank`).
 */
export function toggleDebugUrl(url: string, mode: '1' | 'assets' = '1'): string | null {
  try {
    const parsed = new URL(url)
    if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') return null
    const current = debugModeOf(url)
    const turnOff = current !== null && (mode === '1' || current === mode)
    parsed.searchParams.set('debug', turnOff ? '0' : mode)
    return parsed.toString()
  } catch {
    return null
  }
}

/** True when the platform primary modifier is Cmd rather than Ctrl. */
export const isMac =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent)

/** Renders an accelerator for display: `Ctrl+Shift+T` → `⇧⌘T` on macOS. */
export function formatAccelerator(accelerator: string): string {
  if (!isMac) return accelerator
  return accelerator
    .replace(/CommandOrControl|CmdOrCtrl|Ctrl|Control/gi, '⌘')
    .replace(/Shift/gi, '⇧')
    .replace(/Alt|Option/gi, '⌥')
    .replace(/\+/g, '')
}

/** Clamps a number into a range. */
export function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max)
}

/**
 * Trailing-edge debounce.
 *
 * Used for the layout reporter: a window drag fires dozens of resize events and
 * each one would otherwise cross the IPC boundary and move native views.
 */
export function debounce<A extends unknown[]>(
  fn: (...args: A) => void,
  waitMs: number,
): ((...args: A) => void) & { cancel: () => void } {
  let timer: ReturnType<typeof setTimeout> | undefined

  const debounced = (...args: A) => {
    if (timer !== undefined) clearTimeout(timer)
    timer = setTimeout(() => fn(...args), waitMs)
  }
  debounced.cancel = () => {
    if (timer !== undefined) clearTimeout(timer)
    timer = undefined
  }
  return debounced
}
