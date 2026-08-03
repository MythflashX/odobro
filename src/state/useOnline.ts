import { useEffect, useState } from 'react'

/**
 * Network reachability for the status bar.
 *
 * Event-driven only — `navigator.onLine` plus the two events the platform
 * already fires. Polling a canary URL would be more accurate and would also
 * violate the "no background work" rule for a readout nobody stares at.
 */
export function useOnline(): boolean {
  const [online, setOnline] = useState(() =>
    typeof navigator === 'undefined' ? true : navigator.onLine,
  )

  useEffect(() => {
    const goOnline = () => setOnline(true)
    const goOffline = () => setOnline(false)

    window.addEventListener('online', goOnline)
    window.addEventListener('offline', goOffline)
    return () => {
      window.removeEventListener('online', goOnline)
      window.removeEventListener('offline', goOffline)
    }
  }, [])

  return online
}
