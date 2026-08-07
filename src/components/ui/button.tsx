import * as React from 'react'
import { Slot } from '@radix-ui/react-slot'
import { cva, type VariantProps } from 'class-variance-authority'

import { cn } from '@/lib/utils'

/**
 * Buttons come in exactly four intents and three heights. The `ghost` variant
 * is the workhorse — almost every control in the chrome is a ghost icon button,
 * because a filled button in a 28px toolbar reads as clutter.
 */
const buttonVariants = cva(
  'inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-md font-medium ' +
    'transition-colors duration-[120ms] ease-[cubic-bezier(0.2,0,0.13,1)] ' +
    'disabled:pointer-events-none disabled:opacity-40 ' +
    '[&_svg]:pointer-events-none [&_svg]:shrink-0',
  {
    variants: {
      variant: {
        primary:
          'bg-accent text-accent-fg transition-[color,background-color,box-shadow] hover:bg-accent-hover hover:shadow-[0_0_14px_-4px_var(--wb-accent)]',
        secondary: 'bg-raised text-fg border border-line hover:border-line-strong hover:bg-sunken',
        ghost: 'text-fg-secondary hover:bg-raised hover:text-fg',
        danger: 'bg-danger-subtle text-danger hover:bg-danger hover:text-fg-inverted',
      },
      size: {
        sm: 'h-6 px-2 text-micro [&_svg]:size-3.5',
        md: 'h-7 px-2.5 text-small [&_svg]:size-4',
        lg: 'h-8 px-3 text-base [&_svg]:size-4',
        icon: 'size-6 [&_svg]:size-4',
        'icon-lg': 'size-7 [&_svg]:size-4',
      },
    },
    defaultVariants: { variant: 'ghost', size: 'md' },
  },
)

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement>,
    VariantProps<typeof buttonVariants> {
  asChild?: boolean
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  ({ className, variant, size, asChild = false, type = 'button', ...props }, ref) => {
    const Comp = asChild ? Slot : 'button'
    return (
      <Comp
        ref={ref}
        type={asChild ? undefined : type}
        className={cn(buttonVariants({ variant, size }), className)}
        {...props}
      />
    )
  },
)
Button.displayName = 'Button'

export { buttonVariants }
