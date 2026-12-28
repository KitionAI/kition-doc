/**
 * Fast typing in a long document. kit-editor's text tool sends each typed character to the engine
 * as its own event and waits for its answer, which lays the pages out again and carries the caret
 * back. A key pressed while that answer is still on its way (a fast typist, a held key) used to
 * wait for its own turn, and so on for every key: in a long document the text fell further and
 * further behind.
 *
 * Here the keys typed while the engine is busy are gathered, and when their turn comes (in the
 * editor's input order, after every event before them) the engine takes them all at once
 * (`typeKeys`): each character still goes into the document as its own key would (one
 * `text.insert` each: AutoCorrect, AutoFormat and the undo steps are those of typing them one by
 * one), but the pages are laid out and drawn once. Anything else the person does meanwhile (another
 * key, a press, an input method, a paste) closes the gathering, so the keys after it are typed after it.
 */
import { useEffect, useMemo, useRef } from 'react'
import type { KitEngine, KitTools } from '@kition/base/editor'

/** What the gathering needs of the editor's session. */
export type TypingSession = {
  doc: KitEngine | null
  /** Whether tool events or commands are still on their way to the engine. */
  pending: () => boolean
  inOrder: <R>(work: () => Promise<R>) => Promise<R>
  /** A settled call of the text tool: the editor's state and the pages brought up to date. */
  settle: () => Promise<unknown>
}

/** Keys gathered for one turn. */
type Gathered = { text: string }

/** A typed character the text tool would take as text (kit-editor's rule): one key, no Cmd, Ctrl or Option. */
function typedKey(event: { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean }) {
  return event.key.length === 1 && !event.metaKey && !event.ctrlKey && !event.altKey
}

/**
 * The text tool with fast typing gathered (see above): hand the answer to `KitEditorProvider` in
 * place of `tools`. `on`: whether the person may type (not a read-only document).
 */
export function useTypingBursts(tools: KitTools, session: TypingSession, on: boolean): KitTools {
  const latest = useRef(session)
  latest.current = session
  const open = useRef<Gathered | null>(null)
  // A turn's keys going into the engine: the engine is busy then too.
  const typing = useRef(false)
  // The key whose text the text input is about to hand on: typed text from a plain key, not an
  // input method's (kit-editor's text input turns printable keys into its input events).
  const lastKey = useRef<string | null>(null)
  // Whatever else reaches the engine closes the gathering: what is typed after it goes after it.
  useEffect(() => {
    const close = () => {
      open.current = null
      lastKey.current = null
    }
    const onKey = (event: KeyboardEvent) => {
      if (typedKey(event) && !event.isComposing && event.keyCode !== 229) lastKey.current = event.key
      else close()
    }
    const events = ['pointerdown', 'compositionstart', 'paste', 'cut', 'drop'] as const
    for (const name of events) document.addEventListener(name, close, true)
    document.addEventListener('keydown', onKey, true)
    return () => {
      for (const name of events) document.removeEventListener(name, close, true)
      document.removeEventListener('keydown', onKey, true)
    }
  }, [])
  return useMemo(() => {
    /** Gathers `key` for the engine's next turn, opening a turn when none is. */
    const gather = (key: string) => {
      let gathered = open.current
      if (!gathered) {
        const turn: Gathered = { text: '' }
        open.current = turn
        gathered = turn
        const { inOrder } = latest.current
        void inOrder(async () => {
          // The turn has come: what is gathered so far goes in; a key after this is the next turn's.
          if (open.current === turn) open.current = null
          const now = latest.current
          if (!turn.text || !now.doc) return
          typing.current = true
          try {
            await now.doc.invoke('typeKeys', turn.text)
            await now.settle()
          } finally {
            typing.current = false
          }
        }).catch(() => undefined)
      }
      gathered.text += key
    }
    /** Whether a key typed now waits for the engine: tool events or a turn's keys are on their way. */
    const busy = () => {
      const now = latest.current
      return on && tools.wantsText && now.doc != null && (now.pending() || typing.current)
    }
    // A printable key the text tool is given itself (the keyboard not in the text input).
    const keyDown: KitTools['keyDown'] = (event) => {
      lastKey.current = null
      if (typedKey(event) && busy()) {
        gather(event.key)
        return true
      }
      open.current = null
      return tools.keyDown(event)
    }
    // The text input's text: a plain key's is gathered while the engine is busy; an input method's
    // goes on as it is (its own undo step), after what was gathered before it.
    const typeText: KitTools['typeText'] = (text) => {
      const plain = text === lastKey.current
      lastKey.current = null
      if (plain && busy()) {
        gather(text)
        return
      }
      open.current = null
      tools.typeText(text)
    }
    // The tools with these two in place (a proxy: the tools' members are read when used).
    return new Proxy(tools, { get: (target, key) => (key === 'keyDown' ? keyDown : key === 'typeText' ? typeText : (target as unknown as Record<PropertyKey, unknown>)[key]) })
  }, [on, tools])
}
