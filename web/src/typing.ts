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

/** The gathering itself: `gather` keeps a key for the engine's next turn, opening one when none is; `close` ends it. */
export function typingTurns(session: () => TypingSession) {
  let open: Gathered | null = null
  // A turn's keys going into the engine: the engine is busy then too.
  let typing = false
  const run = async (turn: Gathered) => {
    // The turn has come: what is gathered so far goes in; a key after this is the next turn's.
    if (open === turn) open = null
    const now = session()
    if (!now.doc) return
    typing = true
    try {
      await now.doc.invoke('typeKeys', turn.text)
      await now.settle()
    } finally {
      typing = false
    }
  }
  return {
    gather(key: string) {
      if (open) {
        open.text += key
        return
      }
      // With its key in it: the turn comes at once when what the engine is busy with has no turn itself (a command run while nothing waited).
      const turn: Gathered = { text: key }
      open = turn
      // One that never has its turn (the document was closed meanwhile) takes no key of the next document with it.
      void session().inOrder(() => run(turn)).catch(() => {
        if (open === turn) open = null
      })
    },
    close() {
      open = null
    },
    typing: () => typing,
  }
}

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
  const turns = useMemo(() => typingTurns(() => latest.current), [])
  // The key whose text the text input is about to hand on: typed text from a plain key, not an
  // input method's (kit-editor's text input turns printable keys into its input events).
  const lastKey = useRef<string | null>(null)
  // Whatever else reaches the engine closes the gathering: what is typed after it goes after it.
  useEffect(() => {
    const close = () => {
      turns.close()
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
  }, [turns])
  return useMemo(() => {
    /** Whether a key typed now waits for the engine: tool events or a turn's keys are on their way. */
    const busy = () => {
      const now = latest.current
      return on && tools.wantsText && now.doc != null && (now.pending() || turns.typing())
    }
    // A printable key the text tool is given itself (the keyboard not in the text input).
    const keyDown: KitTools['keyDown'] = (event) => {
      lastKey.current = null
      if (typedKey(event) && busy()) {
        turns.gather(event.key)
        return true
      }
      turns.close()
      return tools.keyDown(event)
    }
    // The text input's text: a plain key's is gathered while the engine is busy; an input method's
    // goes on as it is (its own undo step), after what was gathered before it.
    const typeText: KitTools['typeText'] = (text) => {
      const plain = text === lastKey.current
      lastKey.current = null
      if (plain && busy()) {
        turns.gather(text)
        return
      }
      turns.close()
      tools.typeText(text)
    }
    // The tools with these two in place (a proxy: the tools' members are read when used).
    return new Proxy(tools, { get: (target, key) => (key === 'keyDown' ? keyDown : key === 'typeText' ? typeText : (target as unknown as Record<PropertyKey, unknown>)[key]) })
  }, [on, tools, turns])
}
