/**
 * The keyboard layer.
 *
 * Shortcuts arrive from two places and both must behave identically:
 *
 * 1. `keydown` in the chrome webview — when focus is in the UI.
 * 2. A `wb://shortcut` event from the backend — when focus is inside a page.
 *    Content webviews are native sibling views, so the chrome never sees those
 *    key events; the injected bridge forwards them instead.
 *
 * Both paths resolve to a command id and go through `runCommand`, so a binding
 * cannot work in one context and not the other.
 */

import { useEffect } from 'react'

import * as ipc from '@/lib/ipc'
import { runCommand, allCommands } from './commands'
import { useApp } from './store'

/** Bridge shortcut id → command id. Mirrors `webview::bridge::KNOWN_SHORTCUTS`. */
const BRIDGE_TO_COMMAND: Record<string, string> = {
  'new-tab': 'tab.new',
  'close-tab': 'tab.close',
  'restore-tab': 'tab.restore',
  'focus-address': 'nav.focusAddress',
  reload: 'nav.reload',
  'hard-reload': 'nav.hardReload',
  'next-tab': 'tab.next',
  'prev-tab': 'tab.previous',
  'toggle-devtools': 'core.devtools',
  'command-palette': 'core.palette',
  'workspace-settings': 'workspace.settings',
  'toggle-sidebar': 'core.toggleSidebar',
  'toggle-debug': 'core.toggleDebug',
  find: 'core.find',
  'zoom-in': 'view.zoomIn',
  'zoom-out': 'view.zoomOut',
  'zoom-reset': 'view.zoomReset',
}

/** Normalizes an accelerator into a comparable key. */
export function normalizeAccelerator(accelerator: string): string {
  const parts = accelerator
    .split('+')
    .map((p) => p.trim().toLowerCase())
    .filter(Boolean)

  const mods = {
    ctrl: parts.some((p) => p === 'ctrl' || p === 'control' || p === 'cmdorctrl' || p === 'commandorcontrol'),
    shift: parts.includes('shift'),
    alt: parts.some((p) => p === 'alt' || p === 'option'),
  }
  const key = parts.find(
    (p) => !['ctrl', 'control', 'cmdorctrl', 'commandorcontrol', 'shift', 'alt', 'option'].includes(p),
  )

  return [mods.ctrl && 'ctrl', mods.shift && 'shift', mods.alt && 'alt', key]
    .filter(Boolean)
    .join('+')
}

/** Normalizes a `KeyboardEvent` the same way, so the two can be compared. */
export function eventToAccelerator(event: KeyboardEvent): string {
  const key = event.key === ' ' ? 'space' : event.key.toLowerCase()
  // Cmd on macOS occupies the same role as Ctrl elsewhere.
  const primary = event.ctrlKey || event.metaKey
  return [primary && 'ctrl', event.shiftKey && 'shift', event.altKey && 'alt', key]
    .filter(Boolean)
    .join('+')
}

/** True when the event target is a text field the user is typing into. */
function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  if (target.isContentEditable) return true
  const tag = target.tagName
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT'
}

/** Builds the accelerator → command id table, applying user overrides. */
export function buildKeymap(): Map<string, string> {
  const { preferences, contributions } = useApp.getState()
  const map = new Map<string, string>()

  for (const command of allCommands()) {
    const override = preferences.keybindings[command.id]
    const accelerator = override ?? command.accelerator
    if (accelerator) map.set(normalizeAccelerator(accelerator), command.id)
  }

  // Plugin-contributed bindings are applied last so a plugin cannot silently
  // steal a core chord the user is relying on.
  for (const binding of contributions.keybindings) {
    const key = normalizeAccelerator(binding.key)
    if (!map.has(key)) map.set(key, binding.command)
  }

  return map
}

/** Installs both shortcut paths for the lifetime of the component. */
export function useShortcuts(): void {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      // Ctrl+digit switches workspaces regardless of what has focus.
      if ((event.ctrlKey || event.metaKey) && !event.shiftKey && /^[1-9]$/.test(event.key)) {
        event.preventDefault()
        switchToWorkspaceIndex(Number(event.key) - 1)
        return
      }

      const accelerator = eventToAccelerator(event)
      // A bare key in a text field belongs to the field. Chords still reach us,
      // which is what makes Ctrl+L work from inside the address bar itself.
      const hasModifier = event.ctrlKey || event.metaKey || event.altKey
      if (!hasModifier && isTypingTarget(event.target)) return

      const commandId = buildKeymap().get(accelerator)
      if (!commandId) return

      event.preventDefault()
      runCommand(commandId)
    }

    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])

  useEffect(() => {
    // Shortcuts forwarded from a focused page.
    const pending = ipc.events.onShortcut(({ shortcut }) => {
      const workspaceMatch = /^workspace-([1-9])$/.exec(shortcut)
      if (workspaceMatch?.[1]) {
        switchToWorkspaceIndex(Number(workspaceMatch[1]) - 1)
        return
      }
      const commandId = BRIDGE_TO_COMMAND[shortcut]
      if (commandId) runCommand(commandId)
    })

    return () => {
      void pending.then((unlisten) => unlisten())
    }
  }, [])
}

function switchToWorkspaceIndex(index: number) {
  const state = useApp.getState()
  const workspace = state.workspaces[index]
  if (workspace && workspace.id !== state.activeWorkspaceId) {
    void state.activateWorkspace(workspace.id)
  }
}

export { BRIDGE_TO_COMMAND }
