/**
 * Frontend half of the plugin system.
 *
 * The backend validates and namespaces manifests ([`crate::plugins`]); this
 * module is where contributions become UI. Each surface asks for the slice it
 * renders, so adding a contribution point means adding one selector here and
 * one consumer in the component — never a change to the components that
 * already exist.
 *
 * `when` clauses are evaluated against the same [`CommandContext`] the command
 * registry uses, so a plugin can hide a button under exactly the conditions a
 * core command would.
 */

import type {
  ContextMenuContribution,
  Contributions,
  MenuTarget,
  Placement,
  SidebarPanelContribution,
  StatusItemContribution,
  ToolbarContribution,
} from '@/types'
import type { CommandContext } from '@/state/commands'

/**
 * Evaluates a `when` clause.
 *
 * Supports the small grammar the UI actually needs: context keys, `!` negation,
 * and `&&` / `||`. Deliberately not a general expression evaluator — a plugin
 * manifest is untrusted input, and `eval` here would be a remote code execution
 * hole dressed up as a feature.
 */
export function evaluateWhen(clause: string | null | undefined, ctx: CommandContext): boolean {
  if (!clause) return true

  const orTerms = clause.split('||')
  return orTerms.some((orTerm) =>
    orTerm
      .split('&&')
      .map((term) => term.trim())
      .filter(Boolean)
      .every((term) => {
        const negated = term.startsWith('!')
        const key = (negated ? term.slice(1) : term).trim() as keyof CommandContext
        const value = Boolean(ctx[key])
        return negated ? !value : value
      }),
  )
}

/** Toolbar buttons for a placement, filtered by their `when` clause. */
export function toolbarItemsFor(
  contributions: Contributions,
  placement: Placement,
  ctx: CommandContext,
): ToolbarContribution[] {
  return contributions.toolbarItems.filter(
    (item) => item.placement === placement && evaluateWhen(item.when, ctx),
  )
}

/** Context-menu entries for a target, grouped in declaration order. */
export function contextMenuItemsFor(
  contributions: Contributions,
  target: MenuTarget,
  ctx: CommandContext,
): ContextMenuContribution[] {
  return contributions.contextMenuItems.filter(
    (item) => item.target === target && evaluateWhen(item.when, ctx),
  )
}

/** Panels docked into the sidebar. */
export function sidebarPanels(contributions: Contributions): SidebarPanelContribution[] {
  return contributions.sidebarPanels
}

/** Status bar segments for a placement. */
export function statusItemsFor(
  contributions: Contributions,
  placement: Placement,
): StatusItemContribution[] {
  return contributions.statusItems.filter((item) => item.placement === placement)
}

/**
 * An example manifest, kept in the source tree as executable documentation of
 * the contribution shape. Not loaded at runtime.
 */
export const EXAMPLE_MANIFEST = {
  id: 'acme.devtools',
  name: 'Acme DevTools',
  version: '1.0.0',
  description: 'Adds a request inspector panel and a cache-busting reload.',
  author: 'Acme',
  entry: 'index.js',
  contributes: {
    commands: [
      { id: 'bust-cache', title: 'Reload Without Cache', category: 'Navigation', icon: 'zap', when: null },
      { id: 'inspect', title: 'Inspect Requests', category: null, icon: 'activity', when: null },
    ],
    toolbarItems: [
      { command: 'bust-cache', icon: 'zap', tooltip: 'Reload without cache', placement: 'primary', when: 'hasActiveTab' },
    ],
    contextMenuItems: [{ command: 'inspect', target: 'tab', group: 'debug', when: null }],
    sidebarPanels: [{ id: 'requests', title: 'Requests', icon: 'activity', entry: 'panel.html' }],
    statusItems: [{ id: 'request-count', command: 'inspect', placement: 'secondary', tooltip: 'Requests this page' }],
    keybindings: [{ command: 'bust-cache', key: 'Ctrl+Alt+R', when: null }],
  },
} as const
