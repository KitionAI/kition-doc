/**
 * Suggest a Change: a person writes a suggested replacement for the selected text by hand. From the
 * floating toolbar's button or the right-click menu, a small box opens under the selection: the
 * text it changes, a field for the text it becomes (left empty, the text is deleted) and an
 * optional comment. Suggest posts `comment.add` with `suggest: {text}` on the selection as it was
 * when the box opened; the thread shows in the comments panel with the change, and Accept and
 * Reject for an editor (SuggestionActions.tsx). A commenter may suggest; deciding is an editor's
 * (the engine checks the same). Escape or Cancel drops it; either way the keyboard goes back to the
 * text. While the box is open the selection stays as it was, shown on the pages.
 */
import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from 'react'
import { Button, TextInput, Textarea, toast, useFrameComments, useKitEditor, type CommentAnchor, type KitCanvasView } from '@kition/base/editor'
import { focusText } from './focus'

/** What a suggestion is made on: the selection's anchor and the start of its line, in canvas points. */
export type Suggesting = { anchor: CommentAnchor; line: { x: number; y: number; height: number } }

/** The gap between the selection's line and the box, in pixels. */
const GAP = 8

/** The box under the selection's first line (`suggesting`), on the canvas's overlay (`view`). */
export function SuggestBox({ view, suggesting, onClose }: { view: KitCanvasView; suggesting: Suggesting; onClose: () => void }) {
  const { run, t, host } = useKitEditor()
  const comments = useFrameComments()
  const [text, setText] = useState('')
  const [comment, setComment] = useState('')
  const [sending, setSending] = useState(false)
  const box = useRef<HTMLFormElement>(null)
  const field = useRef<HTMLInputElement>(null)
  const [size, setSize] = useState<{ width: number; height: number } | null>(null)
  useLayoutEffect(() => {
    const own = box.current
    if (own) setSize((before) => (before && before.width === own.offsetWidth && before.height === own.offsetHeight ? before : { width: own.offsetWidth, height: own.offsetHeight }))
  })
  useEffect(() => {
    field.current?.focus({ preventScroll: true })
  }, [])
  const quote = suggesting.anchor.quote ?? ''
  const close = () => {
    onClose()
    window.setTimeout(focusText, 0)
  }
  const send = async () => {
    if (sending || text === quote) return
    setSending(true)
    const person = host.init.document.comments
    try {
      await run('comment.add', {
        body: comment,
        anchor: suggesting.anchor,
        suggest: { text },
        ...(person?.me ? { author: person.me } : {}),
        ...(person?.name ? { name: person.name } : {}),
      })
      // The new thread in the panel, with its change and (for an editor) Accept and Reject; the
      // caret at the end of its text, so the next key does not type over it.
      comments?.setShown(true)
      void run('caret.right')
      close()
    } catch (error) {
      setSending(false)
      toast('error', t('suggestFailed'), error instanceof Error ? error.message : String(error))
    }
  }
  const keys = (event: KeyboardEvent) => {
    if (event.nativeEvent.isComposing) return
    if (event.key === 'Escape') {
      event.preventDefault()
      event.stopPropagation()
      close()
    } else if (event.key === 'Enter' && (event.metaKey || event.ctrlKey || event.target instanceof HTMLInputElement)) {
      event.preventDefault()
      void send()
    }
    // Typing and moving in the fields are theirs, not the document's keys; shortcuts go on.
    if (!event.metaKey && !event.ctrlKey) event.stopPropagation()
  }
  const lineBottom = (suggesting.line.y + suggesting.line.height - view.y) * view.zoom
  const place = size
    ? {
        left: Math.round(Math.max(4, Math.min((suggesting.line.x - view.x) * view.zoom, view.width - size.width - 4))),
        top: Math.round(Math.max(4, Math.min(lineBottom + GAP, view.height - size.height - 4))),
      }
    : { left: 0, top: 0, visibility: 'hidden' as const }
  return (
    <div className="doc-layout-options">
      <form
        ref={box}
        className="doc-suggest"
        role="dialog"
        aria-label={t('suggestChange')}
        style={place}
        onKeyDown={keys}
        onSubmit={(event) => {
          event.preventDefault()
          void send()
        }}
        data-testid="doc-suggest"
      >
        <div className="doc-suggest-title">{t('suggestChange')}</div>
        <del className="doc-suggest-quote" data-testid="doc-suggest-quote">{quote}</del>
        <TextInput
          ref={field}
          size="sm"
          aria-label={t('suggestReplaceWith')}
          placeholder={t('suggestReplacePlaceholder')}
          value={text}
          onChange={(event) => setText(event.target.value)}
          data-testid="doc-suggest-text"
        />
        <Textarea
          rows={2}
          aria-label={t('suggestComment')}
          placeholder={t('suggestComment')}
          value={comment}
          onChange={(event) => setComment(event.target.value)}
          data-testid="doc-suggest-comment"
        />
        <div className="doc-suggest-actions">
          <Button size="sm" type="button" onClick={close} data-testid="doc-suggest-cancel">
            {t('suggestCancel')}
          </Button>
          <Button size="sm" variant="primary" type="submit" disabled={sending || text === quote} data-testid="doc-suggest-send">
            {t('suggestSend')}
          </Button>
        </div>
      </form>
    </div>
  )
}
