/**
 * The paste options button: after a paste, a small button at the foot of the pasted content, to
 * its right. Its menu has four ways: Keep Source Formatting, Match Current Formatting, Keep Text Only
 * and Paste Special…; the way the paste was made is checked. A choice pastes the same content again
 * that way in its place (the binding's `repaste`), one undo step of its own: the first undo gives
 * the first paste back, the second takes it out. Paste Special… selects what was pasted and opens
 * its dialog, whose paste replaces it.
 *
 * The engine says where the button goes and whether it is there (`inspect().pasted`): it goes away
 * with the next key that types or moves the caret, a click elsewhere, or any change to the document.
 * Escape puts it away too. It never takes the keyboard from the text: its menu does while open,
 * and gives it back.
 */
import { useEffect, useState } from 'react'
import { ChevronDownIcon as ChevronDown, ClipboardPasteIcon as ClipboardPaste } from '@kition/tessera/icons/react'
import { Button, MenuButton, MenuItem, useKitEditor, type KitCanvasView } from '@kition/base/editor'
import type { PastedInfo } from './doc'
import type { RepasteMode } from './clipboard'
import { focusText, giveBackToText } from './focus'

/** What a choice on the button does: paste again in a way, or open Paste Special. */
export type PasteChoice = RepasteMode | 'special'

/** The button's size, in pixels (the target is about 39 × 22; Tessera's `2xs` button is 24 tall). */
const WIDTH = 36
const HEIGHT = 24

const ROWS: Array<[PasteChoice, string]> = [
  ['keep', 'pasteKeepSource'],
  ['merge', 'pasteMatch'],
  ['text', 'pasteTextOnly'],
  ['special', 'pasteSpecialMore'],
]

/** The same paste (its place and its way) as `pasted`, as a key. */
const keyOf = (pasted: PastedInfo) => JSON.stringify([pasted.from, pasted.to, pasted.mode])

export function PasteOptions({ view, pasted, onChoose }: { view: KitCanvasView; pasted: PastedInfo | null; onChoose: (choice: PasteChoice) => void }) {
  const { t } = useKitEditor()
  // The paste Escape put away.
  const [dismissed, setDismissed] = useState<string | null>(null)
  const key = pasted ? keyOf(pasted) : null
  useEffect(() => {
    if (!key) return undefined
    // Escape in the text puts the button away; in its open menu it closes the menu alone.
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !(event.target instanceof Element && event.target.closest('.kui-popover'))) setDismissed(key)
    }
    document.addEventListener('keydown', onKey, true)
    return () => document.removeEventListener('keydown', onKey, true)
  }, [key])
  if (!pasted || !key || key === dismissed) return null
  const left = (pasted.x - view.x) * view.zoom + 2
  const top = (pasted.top + pasted.height - view.y) * view.zoom + 2
  if (top + HEIGHT < 0 || top > view.height || left + WIDTH < 0 || left > view.width) return null
  return (
    <div className="doc-layout-options">
      <span className="doc-paste-options" style={{ left, top }}>
        <MenuButton
          trigger={({ toggle, open: shown }) => (
              <Button
                variant="secondary"
                size="2xs"
                className="doc-paste-options-button"
                title={t('pasteOptions')}
                aria-label={t('pasteOptions')}
                aria-haspopup="menu"
                aria-expanded={shown}
                // The keyboard stays in the text until the menu opens.
                onPointerDown={(event) => event.preventDefault()}
                onClick={toggle}
                // The menu gives the keyboard back to the button when it closes: it goes on to the text.
                onFocus={giveBackToText}
                data-testid="doc-paste-options"
              >
                <ClipboardPaste size={14} aria-hidden="true" />
                <ChevronDown size={10} aria-hidden="true" />
              </Button>
          )}
        >
          {ROWS.map(([choice, label]) => (
            <MenuItem
              key={choice}
              label={t(label)}
              checked={choice === 'special' ? undefined : choice === pasted.mode}
              onSelect={() => {
                onChoose(choice)
                if (choice !== 'special') window.requestAnimationFrame(() => focusText())
              }}
              testId={`doc-paste-options-${choice}`}
            />
          ))}
        </MenuButton>
      </span>
    </div>
  )
}
