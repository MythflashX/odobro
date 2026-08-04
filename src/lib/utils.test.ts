import { describe, expect, it, vi } from 'vitest'

import {
  clamp,
  debounce,
  debugModeOf,
  displayHost,
  formatBytes,
  formatRelative,
  splitUrl,
  toggleDebugUrl,
} from './utils'

describe('formatBytes', () => {
  it('scales through the units', () => {
    expect(formatBytes(0)).toBe('0 B')
    expect(formatBytes(512)).toBe('512 B')
    expect(formatBytes(2048)).toBe('2.0 KB')
    expect(formatBytes(5 * 1024 * 1024)).toBe('5.0 MB')
    expect(formatBytes(3.2 * 1024 ** 3)).toBe('3.2 GB')
  })

  it('drops the decimal once the number is wide', () => {
    expect(formatBytes(150 * 1024)).toBe('150 KB')
  })

  it('treats negative sizes as empty rather than throwing', () => {
    expect(formatBytes(-1)).toBe('0 B')
  })
})

describe('displayHost', () => {
  it('strips the www prefix', () => {
    expect(displayHost('https://www.example.com/a/b')).toBe('example.com')
  })

  it('names the blank page', () => {
    expect(displayHost('about:blank')).toBe('New tab')
    expect(displayHost('')).toBe('New tab')
  })

  it('falls back to the raw string when the url will not parse', () => {
    expect(displayHost('not a url')).toBe('not a url')
  })
})

describe('splitUrl', () => {
  it('separates origin from path and reports https', () => {
    expect(splitUrl('https://api.dev/v1/users?page=2')).toEqual({
      origin: 'api.dev',
      rest: '/v1/users?page=2',
      secure: true,
    })
  })

  it('marks plain http as not secure', () => {
    expect(splitUrl('http://example.com/').secure).toBe(false)
  })

  it('treats loopback as trustworthy, as browsers do', () => {
    for (const url of [
      'http://localhost:3000/',
      'http://localhost/',
      'http://app.localhost:1234/',
      'http://127.0.0.1:8080/',
      'http://[::1]:9099/',
    ]) {
      expect(splitUrl(url).secure).toBe(true)
    }
    // A public host that merely contains the word is not loopback.
    expect(splitUrl('http://localhost.example.com/').secure).toBe(false)
  })

  it('omits a bare root path so the readout stays short', () => {
    expect(splitUrl('https://example.com/').rest).toBe('')
  })
})

describe('debugModeOf', () => {
  it('reads the odoo debug flag', () => {
    expect(debugModeOf('http://localhost:9099/odoo?debug=assets')).toBe('assets')
    expect(debugModeOf('http://localhost:9099/web?debug=1#action=42')).toBe('1')
    expect(debugModeOf('http://localhost:9099/web?debug=assets,tests')).toBe('assets,tests')
  })

  it('treats absent, zero and empty as off', () => {
    expect(debugModeOf('http://localhost:9099/odoo')).toBeNull()
    expect(debugModeOf('http://localhost:9099/odoo?debug=0')).toBeNull()
    expect(debugModeOf('http://localhost:9099/odoo?debug=')).toBeNull()
    expect(debugModeOf('about:blank')).toBeNull()
    expect(debugModeOf('not a url')).toBeNull()
  })
})

describe('toggleDebugUrl', () => {
  it('turns plain debug on by default', () => {
    expect(toggleDebugUrl('http://localhost:9099/odoo')).toBe('http://localhost:9099/odoo?debug=1')
  })

  it('turns debug-with-assets on when asked', () => {
    expect(toggleDebugUrl('http://localhost:9099/odoo', 'assets')).toBe(
      'http://localhost:9099/odoo?debug=assets',
    )
  })

  it('turns debug off with an explicit zero, because odoo keeps it in the session', () => {
    expect(toggleDebugUrl('http://localhost:9099/odoo?debug=assets')).toBe(
      'http://localhost:9099/odoo?debug=0',
    )
    expect(toggleDebugUrl('http://localhost:9099/odoo?debug=1')).toBe(
      'http://localhost:9099/odoo?debug=0',
    )
  })

  it('upgrades plain debug to assets in place, and only a repeat turns it off', () => {
    expect(toggleDebugUrl('http://localhost:9099/odoo?debug=1', 'assets')).toBe(
      'http://localhost:9099/odoo?debug=assets',
    )
    expect(toggleDebugUrl('http://localhost:9099/odoo?debug=assets', 'assets')).toBe(
      'http://localhost:9099/odoo?debug=0',
    )
  })

  it('re-enables from an explicit zero', () => {
    expect(toggleDebugUrl('http://localhost:9099/odoo?debug=0')).toBe(
      'http://localhost:9099/odoo?debug=1',
    )
  })

  it('preserves the rest of the url — path, other params, fragment', () => {
    expect(toggleDebugUrl('http://localhost:9099/web?foo=bar#action=42&model=res.partner')).toBe(
      'http://localhost:9099/web?foo=bar&debug=1#action=42&model=res.partner',
    )
  })

  it('declines urls where a query parameter is meaningless', () => {
    expect(toggleDebugUrl('about:blank')).toBeNull()
    expect(toggleDebugUrl('')).toBeNull()
  })
})

describe('formatRelative', () => {
  const now = 1_700_000_000_000

  it('reads naturally across the ranges', () => {
    expect(formatRelative(now - 5_000, now)).toBe('just now')
    expect(formatRelative(now - 5 * 60_000, now)).toBe('5m ago')
    expect(formatRelative(now - 3 * 3_600_000, now)).toBe('3h ago')
    expect(formatRelative(now - 4 * 86_400_000, now)).toBe('4d ago')
  })

  it('switches to a date past a month', () => {
    expect(formatRelative(now - 90 * 86_400_000, now)).not.toContain('ago')
  })

  it('does not produce a negative age for a clock skew', () => {
    expect(formatRelative(now + 10_000, now)).toBe('just now')
  })
})

describe('clamp', () => {
  it('bounds in both directions', () => {
    expect(clamp(5, 0, 10)).toBe(5)
    expect(clamp(-1, 0, 10)).toBe(0)
    expect(clamp(99, 0, 10)).toBe(10)
  })
})

describe('debounce', () => {
  it('only runs once for a burst, with the last arguments', () => {
    vi.useFakeTimers()
    const spy = vi.fn()
    const debounced = debounce(spy, 20)

    debounced(1)
    debounced(2)
    debounced(3)
    expect(spy).not.toHaveBeenCalled()

    vi.advanceTimersByTime(20)
    expect(spy).toHaveBeenCalledExactlyOnceWith(3)
    vi.useRealTimers()
  })

  it('can be cancelled before it fires', () => {
    vi.useFakeTimers()
    const spy = vi.fn()
    const debounced = debounce(spy, 20)

    debounced()
    debounced.cancel()
    vi.advanceTimersByTime(50)

    expect(spy).not.toHaveBeenCalled()
    vi.useRealTimers()
  })
})
