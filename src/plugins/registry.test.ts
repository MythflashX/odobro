import { describe, expect, it } from 'vitest'

import { contextMenuItemsFor, evaluateWhen, statusItemsFor, toolbarItemsFor } from './registry'
import type { CommandContext } from '@/state/commands'
import type { Contributions } from '@/types'

const ctx: CommandContext = {
  hasActiveTab: true,
  hasWorkspace: true,
  canGoBack: false,
  canGoForward: false,
  hasClosedTabs: true,
  devtoolsAllowed: true,
}

describe('evaluateWhen', () => {
  it('treats an absent clause as always true', () => {
    expect(evaluateWhen(null, ctx)).toBe(true)
    expect(evaluateWhen('', ctx)).toBe(true)
  })

  it('reads a plain context key', () => {
    expect(evaluateWhen('hasActiveTab', ctx)).toBe(true)
    expect(evaluateWhen('canGoBack', ctx)).toBe(false)
  })

  it('negates with !', () => {
    expect(evaluateWhen('!canGoBack', ctx)).toBe(true)
    expect(evaluateWhen('!hasActiveTab', ctx)).toBe(false)
  })

  it('handles && and ||', () => {
    expect(evaluateWhen('hasActiveTab && hasWorkspace', ctx)).toBe(true)
    expect(evaluateWhen('hasActiveTab && canGoBack', ctx)).toBe(false)
    expect(evaluateWhen('canGoBack || hasClosedTabs', ctx)).toBe(true)
    expect(evaluateWhen('canGoBack || canGoForward', ctx)).toBe(false)
  })

  it('reports an unknown key as false rather than throwing', () => {
    expect(evaluateWhen('somethingElse', ctx)).toBe(false)
    expect(evaluateWhen('!somethingElse', ctx)).toBe(true)
  })

  it('does not execute the clause as code', () => {
    // A manifest is untrusted input; the worst a hostile clause can do is
    // evaluate to false.
    expect(evaluateWhen('(() => { throw new Error("pwned") })()', ctx)).toBe(false)
  })
})

function contributions(partial: Partial<Contributions>): Contributions {
  return {
    commands: [],
    toolbarItems: [],
    contextMenuItems: [],
    sidebarPanels: [],
    statusItems: [],
    keybindings: [],
    ...partial,
  }
}

describe('surface filtering', () => {
  it('splits toolbar items by placement and honours when', () => {
    const c = contributions({
      toolbarItems: [
        { command: 'a', icon: null, tooltip: null, placement: 'primary', when: null },
        { command: 'b', icon: null, tooltip: null, placement: 'primary', when: 'canGoBack' },
        { command: 'c', icon: null, tooltip: null, placement: 'overflow', when: null },
      ],
    })

    expect(toolbarItemsFor(c, 'primary', ctx).map((i) => i.command)).toEqual(['a'])
    expect(toolbarItemsFor(c, 'overflow', ctx).map((i) => i.command)).toEqual(['c'])
    expect(toolbarItemsFor(c, 'secondary', ctx)).toEqual([])
  })

  it('scopes context menu items to their target', () => {
    const c = contributions({
      contextMenuItems: [
        { command: 'a', target: 'tab', group: null, when: null },
        { command: 'b', target: 'workspace', group: null, when: null },
      ],
    })

    expect(contextMenuItemsFor(c, 'tab', ctx).map((i) => i.command)).toEqual(['a'])
    expect(contextMenuItemsFor(c, 'page', ctx)).toEqual([])
  })

  it('filters status items by placement', () => {
    const c = contributions({
      statusItems: [
        { id: 'x', command: null, placement: 'secondary', tooltip: null },
        { id: 'y', command: null, placement: 'primary', tooltip: null },
      ],
    })

    expect(statusItemsFor(c, 'secondary').map((i) => i.id)).toEqual(['x'])
  })
})
