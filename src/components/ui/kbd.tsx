import { formatAccelerator } from '@/lib/utils'
import { cn } from '@/lib/utils'

/**
 * A keyboard hint. Splits on `+` so each key gets its own chip, and rewrites
 * modifiers to their macOS glyphs on that platform.
 */
export function Kbd({ keys, className }: { keys: string; className?: string }) {
  const parts = formatAccelerator(keys)
  // On macOS the accelerator collapses into a single glyph run (⇧⌘T); elsewhere
  // it stays as discrete chips.
  const chips = parts.includes('+') ? parts.split('+') : [parts]

  return (
    <span className={cn('inline-flex items-center gap-0.5', className)}>
      {chips.map((chip, index) => (
        <kbd key={`${chip}-${index}`} className="wb-kbd">
          {chip}
        </kbd>
      ))}
    </span>
  )
}
