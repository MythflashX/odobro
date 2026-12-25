import type { Theme } from '@/types'

const STORAGE_KEY = 'wb.theme'

/**
 * Applies a theme to the document.
 *
 * The accent is written as a CSS variable rather than a Tailwind class so a
 * single assignment recolours every component — the design system routes all
 * accent usage through `--wb-accent`.
 */
export function applyTheme(theme: Theme, accent?: string): void {
  const resolved = resolveTheme(theme)

  document.documentElement.classList.toggle('dark', resolved === 'dark')
  document.documentElement.dataset.theme = resolved

  if (accent) {
    document.documentElement.style.setProperty('--wb-accent', accent)
    document.documentElement.style.setProperty('--wb-accent-hover', shade(accent, resolved === 'dark' ? 12 : -12))
    // Pick a readable foreground for filled accent surfaces.
    document.documentElement.style.setProperty(
      '--wb-accent-text',
      luminance(accent) > 0.55 ? '#090A0C' : '#FFFFFF',
    )
    // Two accents: the user's (interaction) and a fixed cyan (connectivity).
    // If the user picks a cyan-ish accent the pair collapses into one colour
    // and "online" stops being distinguishable from "selected", so the
    // secondary flips to red to keep the two meanings apart.
    const cyanish = hue(accent) >= 150 && hue(accent) <= 210
    document.documentElement.style.setProperty(
      '--wb-accent-2',
      cyanish ? (resolved === 'dark' ? '#FF304F' : '#D91A36') : resolved === 'dark' ? '#00DCCB' : '#00756C',
    )
  }

  try {
    localStorage.setItem(STORAGE_KEY, theme)
  } catch {
    // Private mode or a locked-down profile — the preference still applies for
    // this session, it just will not survive a restart.
  }
}

/** Resolves `system` against the OS preference. */
export function resolveTheme(theme: Theme): 'dark' | 'light' {
  if (theme !== 'system') return theme
  return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark'
}

/** Re-resolves on OS theme change while `system` is selected. */
export function watchSystemTheme(getTheme: () => Theme, accent: () => string): () => void {
  const media = window.matchMedia('(prefers-color-scheme: light)')
  const handler = () => {
    if (getTheme() === 'system') applyTheme('system', accent())
  }
  media.addEventListener('change', handler)
  return () => media.removeEventListener('change', handler)
}

/** Lightens (positive) or darkens (negative) a hex colour by a percentage. */
function shade(hex: string, percent: number): string {
  const { r, g, b } = parseHex(hex)
  const adjust = (channel: number) =>
    Math.round(Math.min(255, Math.max(0, channel + (percent / 100) * 255)))
  return `#${[adjust(r), adjust(g), adjust(b)].map((c) => c.toString(16).padStart(2, '0')).join('')}`
}

/** Hue in degrees [0, 360) — enough to tell "cyan-ish" from everything else. */
function hue(hex: string): number {
  const { r, g, b } = parseHex(hex)
  const max = Math.max(r, g, b)
  const min = Math.min(r, g, b)
  if (max === min) return 0
  const d = max - min
  let h: number
  if (max === r) h = ((g - b) / d) % 6
  else if (max === g) h = (b - r) / d + 2
  else h = (r - g) / d + 4
  return (h * 60 + 360) % 360
}

/** Relative luminance, used to choose a readable foreground. */
function luminance(hex: string): number {
  const { r, g, b } = parseHex(hex)
  const channel = (value: number) => {
    const v = value / 255
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
  }
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

function parseHex(hex: string): { r: number; g: number; b: number } {
  let value = hex.replace('#', '')
  if (value.length === 3) {
    value = value
      .split('')
      .map((c) => c + c)
      .join('')
  }
  const int = Number.parseInt(value.slice(0, 6), 16)
  if (Number.isNaN(int)) return { r: 91, g: 141, b: 239 }
  return { r: (int >> 16) & 255, g: (int >> 8) & 255, b: int & 255 }
}
