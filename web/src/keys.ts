/**
 * The editor's own keys, as a table. kit-editor's frame asks the editor (`EditorFrame`'s
 * `onKeyDown`) after the engine's text tool and the shared keys it keeps (KitCommon: Find, Replace
 * off a Mac, Find Next once something was searched for, the command palette; the ones a command of
 * this kit binds stay the kit's), and before its own zoom keys and the commands' shortcuts, so a
 * key here takes the place of both. Each row's action runs through the editor's
 * `run` (the ordered queue with the tool's events) or opens a part of the editor.
 *
 * A row names its keys as the commands' shortcuts do: `Cmd` is Cmd on a Mac and Ctrl elsewhere
 * (either of them), `Ctrl` the Control key itself. No row works while an input method composes
 * (the key is the input method's). Cmd+V is not here: the browser's own paste event carries the
 * clipboard (App.tsx).
 *
 * The engine's commands may name several keys (`Mod+Y / Mod+Shift+Z`); the catalogue gives the
 * frame only the first, so the others a key outside the text tool reaches are rows here:
 * Cmd+Shift+Z, Cmd+Alt+G, Cmd+Shift+. and Cmd+Shift+, (Cmd+8 too). The keys the text tool
 * takes (arrows, Home, End, Backspace, Delete, with any modifier) go to the engine, which knows a
 * Mac's keys from the others (`setMac`).
 */

/** What a row's action can do: the editor's runs and its parts. */
export type KeyContext = {
  run: (command: string, params?: Record<string, unknown>) => void
  /** Opens the command's parameters (the generic dialog), as the ribbon's button does. */
  ask: (command: string) => void
  /** Opens the editor frame's find bar, on its Replace row with `replacing`. */
  openFind: (replacing: boolean) => void
  clipboard: (action: 'copy' | 'cut' | 'pasteText' | 'pasteSpecial') => void
  /** Page Down (`1`) or Up (`-1`): a screen, or (`screen` false) to the page after or before. */
  page: (direction: 1 | -1, extend: boolean, screen: boolean) => void
  /** Opens the right-click menu for the selection as it is (Shift+F10, the menu key). */
  contextMenu: () => void
  /** Cmd+A: the table the caret is in first, everything at the second. */
  selectAll: () => void
  /** New Comment on the selection: the editor frame's (`comment.add` run without values). */
  newComment: () => void
}

export type KeyEvent = { key: string; code: string; shiftKey: boolean; altKey: boolean; metaKey: boolean; ctrlKey: boolean; keyCode?: number; isComposing?: boolean; nativeEvent?: { isComposing?: boolean } }

type KeyRow = {
  keys: string[]
  /** Only when this holds (the row's key is left to others otherwise). */
  when?: () => boolean
  act: (context: KeyContext, event: KeyEvent) => void
}

export const onMac = () => typeof navigator !== 'undefined' && /Mac|iPhone|iPad/i.test(navigator.platform)

export const KEYS: KeyRow[] = [
  // Cmd+0, Cmd+= and Cmd+- are not zoom keys in a word processor: Cmd+= is Subscript and
  // Cmd+Shift+= Superscript, Cmd+0 adds or removes the space before the paragraph (the engine's own
  // key), and Cmd+- does nothing (not the frame's zoom either).
  { keys: ['Cmd+='], act: (c) => c.run('format.subscript') },
  { keys: ['Cmd+Shift+='], act: (c) => c.run('format.superscript') },
  { keys: ['Cmd+0'], act: (c) => c.run('paragraph.addSpaceBefore') },
  { keys: ['Cmd+-'], act: () => undefined },
  // Find and Replace are the editor frame's (Cmd+F, Ctrl+H off a Mac; Cmd+G, F3 and Cmd+Shift+G
  // once something was searched for, from the keys in `App.tsx` that open its bar first). On a Mac,
  // where Cmd+H is the system's Hide, Ctrl+H opens Replace too. Go To.
  { keys: ['Ctrl+H'], when: onMac, act: (c) => c.openFind(true) },
  { keys: ['Cmd+G', 'F3'], act: (c) => c.openFind(false) },
  { keys: ['Cmd+Shift+G'], act: (c) => c.openFind(false) },
  { keys: ['F5', 'Cmd+Alt+G'], act: (c) => c.ask('edit.goto') },
  { keys: ['Ctrl+G'], when: onMac, act: (c) => c.ask('edit.goto') },
  // Show/Hide ¶ (both of the engine's keys).
  { keys: ['Cmd+8', 'Cmd+Shift+8'], act: (c) => c.run('view.marks') },
  // The dialogs' keys: Font, Paragraph, Hyperlink; New Comment on Cmd+Alt+A (the comments panel's
  // new thread). Each runs its command without values, which opens its window.
  { keys: ['Cmd+D'], act: (c) => c.run('format.fontDialog') },
  { keys: ['Cmd+Alt+M'], act: (c) => c.run('paragraph.dialog') },
  { keys: ['Cmd+K'], act: (c) => c.run('link.insert') },
  { keys: ['Cmd+Alt+A'], act: (c) => c.newComment() },
  // Cmd+Y and Cmd+Shift+Z both redo (the catalogue gives the frame one of them).
  { keys: ['Cmd+Y', 'Cmd+Shift+Z'], act: (c) => c.run('edit.redo') },
  // Cmd+] and Cmd+Shift+> grow the text through the size list, Cmd+[ and Cmd+Shift+< shrink it
  // (Cmd+] and Cmd+[ are the catalogue's).
  { keys: ['Cmd+Shift+.'], act: (c) => c.run('format.increaseFontSize') },
  { keys: ['Cmd+Shift+,'], act: (c) => c.run('format.decreaseFontSize') },
  // Page Down and Page Up: a screen, keeping the place across; with Shift they select; with Cmd,
  // the start of the next or previous page (Alt+PageDown is PageDown).
  { keys: ['PageDown', 'Alt+PageDown'], act: (c) => c.page(1, false, true) },
  { keys: ['Shift+PageDown', 'Alt+Shift+PageDown'], act: (c) => c.page(1, true, true) },
  { keys: ['PageUp', 'Alt+PageUp'], act: (c) => c.page(-1, false, true) },
  { keys: ['Shift+PageUp', 'Alt+Shift+PageUp'], act: (c) => c.page(-1, true, true) },
  { keys: ['Cmd+PageDown'], act: (c) => c.page(1, false, false) },
  { keys: ['Cmd+Shift+PageDown'], act: (c) => c.page(1, true, false) },
  { keys: ['Cmd+PageUp'], act: (c) => c.page(-1, false, false) },
  { keys: ['Cmd+Shift+PageUp'], act: (c) => c.page(-1, true, false) },
  // Cmd+A, and Ctrl+A on a Mac: in a table its table first, then everything (the engine says
  // which, `selectsTable`); an agent's edit.selectAll is everything still.
  { keys: ['Cmd+A'], act: (c) => c.selectAll() },
  { keys: ['Ctrl+A'], when: onMac, act: (c) => c.selectAll() },
  // The system clipboard: written while the key press is still the person's.
  { keys: ['Cmd+C'], act: (c) => c.clipboard('copy') },
  { keys: ['Cmd+X'], act: (c) => c.clipboard('cut') },
  { keys: ['Cmd+Alt+Shift+V'], act: (c) => c.clipboard('pasteText') },
  { keys: ['Ctrl+Cmd+V', 'Cmd+Alt+V'], act: (c) => c.clipboard('pasteSpecial') },
  // The right-click menu from the keyboard, at the caret.
  { keys: ['Shift+F10', 'ContextMenu'], act: (c) => c.contextMenu() },
]

/** The key codes of the characters rows name (the code, not the character Shift makes of it). */
const CODES: Record<string, string> = { '=': 'Equal', '-': 'Minus', '.': 'Period', ',': 'Comma' }
/** The characters a key with Shift (or without) may report for a row's character. */
const CHARACTERS: Record<string, string[]> = { '=': ['=', '+'], '-': ['-', '_'], '.': ['.', '>'], ',': [',', '<'] }

/** Whether `event` is the key `shortcut` names (`Cmd+Shift+G`, `F3`, `Ctrl+Cmd+V`). */
export function keyMatches(shortcut: string, event: KeyEvent) {
  const parts = shortcut.split('+')
  const name = parts.length > 1 && parts[parts.length - 1] === '' ? '+' : (parts.pop() ?? '')
  const mods = new Set(parts.filter(Boolean))
  const command = mods.has('Cmd')
  const control = mods.has('Ctrl')
  // `Ctrl+Cmd` wants both keys (⌃⌘V); a `Cmd` row is not pressed with both.
  const both = event.metaKey && event.ctrlKey
  if (command && control ? !both : command ? !(event.metaKey || event.ctrlKey) || both : control ? !event.ctrlKey || event.metaKey : event.metaKey || event.ctrlKey) return false
  if (mods.has('Shift') !== event.shiftKey || mods.has('Alt') !== event.altKey) return false
  if (/^[A-Za-z]$/.test(name)) return event.code === `Key${name.toUpperCase()}` || event.key.toLowerCase() === name.toLowerCase()
  if (/^[0-9]$/.test(name)) return event.code === `Digit${name}` || event.key === name
  if (CODES[name]) return event.code === CODES[name] || (CHARACTERS[name] ?? [name]).includes(event.key)
  return event.key === name
}

/** Runs the first row `event` names; answers whether one took the key. */
export function pressKey(event: KeyEvent, context: KeyContext | null) {
  if (!context || event.nativeEvent?.isComposing || event.isComposing || event.keyCode === 229 || event.key === 'Process') return false
  for (const row of KEYS) {
    if (!row.keys.some((shortcut) => keyMatches(shortcut, event))) continue
    if (row.when && !row.when()) continue
    row.act(context, event)
    return true
  }
  return false
}
