import * as React from 'react'

import { cn } from '@/lib/utils'

export const Input = React.forwardRef<HTMLInputElement, React.InputHTMLAttributes<HTMLInputElement>>(
  ({ className, ...props }, ref) => (
    <input
      ref={ref}
      spellCheck={false}
      autoComplete="off"
      className={cn(
        'wb-selectable h-7 w-full rounded-md border border-line bg-sunken px-2 text-small text-fg',
        'placeholder:text-fg-muted',
        'transition-colors duration-[120ms] hover:border-line-strong',
        'focus:border-accent focus:outline-none focus:ring-1 focus:ring-accent/40',
        'disabled:cursor-not-allowed disabled:opacity-50',
        className,
      )}
      {...props}
    />
  ),
)
Input.displayName = 'Input'

export const Textarea = React.forwardRef<
  HTMLTextAreaElement,
  React.TextareaHTMLAttributes<HTMLTextAreaElement>
>(({ className, ...props }, ref) => (
  <textarea
    ref={ref}
    spellCheck={false}
    className={cn(
      'wb-selectable min-h-16 w-full resize-y rounded-md border border-line bg-sunken px-2 py-1.5',
      'font-mono text-small text-fg placeholder:text-fg-muted',
      'transition-colors duration-[120ms] hover:border-line-strong',
      'focus:border-accent focus:outline-none focus:ring-1 focus:ring-accent/40',
      className,
    )}
    {...props}
  />
))
Textarea.displayName = 'Textarea'
