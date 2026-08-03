import { useEffect, useRef } from 'react'

import * as ipc from '@/lib/ipc'
import { debounce } from '@/lib/utils'
import type { ChromeInsets } from '@/types'

/**
 * Reports the chrome's measured insets to the backend.
 *
 * Content webviews are native child views: CSS cannot position them. This hook
 * measures the regions the React shell actually rendered and sends the
 * resulting rectangle, so the pages land exactly where the layout says they
 * should — including after a sidebar toggle or a window resize.
 *
 * Measuring rather than hard-coding matters because the rail animates its
 * width; a constant would desync for the length of every transition.
 */
export function useChromeLayout(deps: unknown[] = []): void {
  const lastSent = useRef<ChromeInsets | null>(null)

  useEffect(() => {
    const measure = () => {
      const rail = document.querySelector('[data-region="rail"]')
      const tabstrip = document.querySelector('[data-region="tabstrip"]')
      const toolbar = document.querySelector('[data-region="toolbar"]')
      const statusbar = document.querySelector('[data-region="statusbar"]')

      const insets: ChromeInsets = {
        left: rail?.getBoundingClientRect().width ?? 0,
        top:
          (tabstrip?.getBoundingClientRect().height ?? 0) +
          (toolbar?.getBoundingClientRect().height ?? 0),
        right: 0,
        bottom: statusbar?.getBoundingClientRect().height ?? 0,
      }

      // Skip the IPC hop when nothing moved — a resize drag would otherwise
      // fire dozens of identical native repositions.
      const previous = lastSent.current
      if (
        previous &&
        previous.left === insets.left &&
        previous.top === insets.top &&
        previous.right === insets.right &&
        previous.bottom === insets.bottom
      ) {
        return
      }

      lastSent.current = insets
      void ipc.webview.setLayout(insets).catch(() => {
        // The window can be torn down mid-measure; a failed layout report is
        // not worth surfacing to the user.
      })
    }

    const debouncedMeasure = debounce(measure, 32)

    // Measure once now, then on every geometry change.
    measure()

    const observer = new ResizeObserver(debouncedMeasure)
    for (const region of ['rail', 'tabstrip', 'toolbar', 'statusbar']) {
      const node = document.querySelector(`[data-region="${region}"]`)
      if (node) observer.observe(node)
    }
    window.addEventListener('resize', debouncedMeasure)

    return () => {
      debouncedMeasure.cancel()
      observer.disconnect()
      window.removeEventListener('resize', debouncedMeasure)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- caller-supplied triggers
  }, deps)
}
