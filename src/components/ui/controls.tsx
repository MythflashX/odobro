import * as React from 'react'
import * as SwitchPrimitive from '@radix-ui/react-switch'
import * as SelectPrimitive from '@radix-ui/react-select'
import * as TooltipPrimitive from '@radix-ui/react-tooltip'
import { Check, ChevronDown } from 'lucide-react'

import { cn } from '@/lib/utils'

/* ------------------------------------------------------------- switch -- */

export const Switch = React.forwardRef<
  React.ComponentRef<typeof SwitchPrimitive.Root>,
  React.ComponentPropsWithoutRef<typeof SwitchPrimitive.Root>
>(({ className, ...props }, ref) => (
  <SwitchPrimitive.Root
    ref={ref}
    className={cn(
      'peer inline-flex h-4 w-7 shrink-0 items-center rounded-full border border-transparent',
      'transition-colors duration-[120ms] disabled:cursor-not-allowed disabled:opacity-40',
      'data-[state=checked]:bg-accent data-[state=unchecked]:bg-line-strong',
      className,
    )}
    {...props}
  >
    <SwitchPrimitive.Thumb
      className={cn(
        'pointer-events-none block size-3 rounded-full bg-white shadow-sm',
        'transition-transform duration-[120ms] ease-[cubic-bezier(0.2,0,0.13,1)]',
        'data-[state=checked]:translate-x-3.5 data-[state=unchecked]:translate-x-0.5',
      )}
    />
  </SwitchPrimitive.Root>
))
Switch.displayName = 'Switch'

/* ------------------------------------------------------------- select -- */

export const Select = SelectPrimitive.Root
export const SelectValue = SelectPrimitive.Value

export const SelectTrigger = React.forwardRef<
  React.ComponentRef<typeof SelectPrimitive.Trigger>,
  React.ComponentPropsWithoutRef<typeof SelectPrimitive.Trigger>
>(({ className, children, ...props }, ref) => (
  <SelectPrimitive.Trigger
    ref={ref}
    className={cn(
      'flex h-7 items-center justify-between gap-2 rounded-md border border-line bg-sunken px-2',
      'text-small text-fg transition-colors duration-[120ms] hover:border-line-strong',
      'focus:border-accent focus:outline-none data-[placeholder]:text-fg-muted',
      className,
    )}
    {...props}
  >
    {children}
    <SelectPrimitive.Icon asChild>
      <ChevronDown className="size-3.5 text-fg-muted" />
    </SelectPrimitive.Icon>
  </SelectPrimitive.Trigger>
))
SelectTrigger.displayName = 'SelectTrigger'

export const SelectContent = React.forwardRef<
  React.ComponentRef<typeof SelectPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof SelectPrimitive.Content>
>(({ className, children, position = 'popper', ...props }, ref) => (
  <SelectPrimitive.Portal>
    <SelectPrimitive.Content
      ref={ref}
      position={position}
      className={cn(
        'z-50 min-w-[8rem] overflow-hidden rounded-md border border-line bg-overlay p-1',
        'shadow-xl shadow-black/30',
        position === 'popper' && 'data-[side=bottom]:translate-y-1',
        className,
      )}
      {...props}
    >
      <SelectPrimitive.Viewport className="p-0">{children}</SelectPrimitive.Viewport>
    </SelectPrimitive.Content>
  </SelectPrimitive.Portal>
))
SelectContent.displayName = 'SelectContent'

export const SelectItem = React.forwardRef<
  React.ComponentRef<typeof SelectPrimitive.Item>,
  React.ComponentPropsWithoutRef<typeof SelectPrimitive.Item>
>(({ className, children, ...props }, ref) => (
  <SelectPrimitive.Item
    ref={ref}
    className={cn(
      'relative flex h-6 cursor-default select-none items-center rounded-sm pl-6 pr-2',
      'text-small text-fg outline-none',
      'data-[highlighted]:bg-accent-subtle data-[highlighted]:text-fg',
      'data-[disabled]:pointer-events-none data-[disabled]:opacity-40',
      className,
    )}
    {...props}
  >
    <span className="absolute left-1.5 grid size-3.5 place-items-center">
      <SelectPrimitive.ItemIndicator>
        <Check className="size-3 text-accent" />
      </SelectPrimitive.ItemIndicator>
    </span>
    <SelectPrimitive.ItemText>{children}</SelectPrimitive.ItemText>
  </SelectPrimitive.Item>
))
SelectItem.displayName = 'SelectItem'

/* ------------------------------------------------------------ tooltip -- */

export const TooltipProvider = TooltipPrimitive.Provider
export const Tooltip = TooltipPrimitive.Root
export const TooltipTrigger = TooltipPrimitive.Trigger

export const TooltipContent = React.forwardRef<
  React.ComponentRef<typeof TooltipPrimitive.Content>,
  React.ComponentPropsWithoutRef<typeof TooltipPrimitive.Content>
>(({ className, sideOffset = 6, ...props }, ref) => (
  <TooltipPrimitive.Portal>
    <TooltipPrimitive.Content
      ref={ref}
      sideOffset={sideOffset}
      className={cn(
        'z-50 flex items-center gap-2 rounded-md border border-line bg-overlay px-2 py-1',
        'text-micro text-fg-secondary shadow-lg shadow-black/30',
        className,
      )}
      {...props}
    />
  </TooltipPrimitive.Portal>
))
TooltipContent.displayName = 'TooltipContent'

/* -------------------------------------------------------------- field -- */

/**
 * A labelled settings row. `hint` explains the setting; `unsupported` marks a
 * control the current platform cannot honour, which is preferable to showing a
 * toggle that silently does nothing.
 */
export function Field({
  label,
  hint,
  unsupported,
  htmlFor,
  children,
  className,
}: {
  label: string
  hint?: React.ReactNode
  unsupported?: string
  htmlFor?: string
  children: React.ReactNode
  className?: string
}) {
  const disabled = Boolean(unsupported)

  return (
    <div
      className={cn(
        'flex items-start justify-between gap-6 py-2.5',
        disabled && 'opacity-55',
        className,
      )}
    >
      <div className="min-w-0 flex-1">
        <label
          htmlFor={htmlFor}
          className="block text-small font-medium text-fg"
        >
          {label}
        </label>
        {(hint || unsupported) && (
          <p className="mt-0.5 text-micro leading-[15px] text-fg-muted">
            {unsupported ? (
              <span className="text-warning">Not supported on this platform — {unsupported}</span>
            ) : (
              hint
            )}
          </p>
        )}
      </div>
      <div className="flex shrink-0 items-center pt-0.5">{children}</div>
    </div>
  )
}

/** Section heading inside a settings pane. */
export function SectionTitle({ children }: { children: React.ReactNode }) {
  return (
    // Not cyan: cyan means connectivity in this palette, and a settings
    // heading is not a status. The label voice is deliberately quiet —
    // headings organise, they do not compete with the controls under them.
    <h3 className="wb-label mb-1.5 mt-5 first:mt-0">{children}</h3>
  )
}
