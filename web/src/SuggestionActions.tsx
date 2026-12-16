import { useEffect, useRef, useState } from 'react'
import { Button } from '@kition/tessera/ui'
import type { Strings } from '@kition/sdk/editor'
import { suggestionsOf, type Suggestion } from './suggestions'

const NONE: ReadonlyMap<string, Suggestion> = new Map()

/** How long the document rests after a change before the suggestions are read again (typing). */
const READ_PAUSE_MS = 250

type Query = <R>(id: string, params?: Record<string, unknown>) => Promise<R | null>

/**
 * The suggestions of the document's threads, by thread id. The comments panel's threads do not
 * carry them, so they are read from `comment.list` here, again whenever `revision` (the one the
 * panel reads its threads by) moves: at once for a document just opened, after a short rest when
 * the document changes.
 */
export function useSuggestions(query: Query, doc: unknown, revision: unknown): ReadonlyMap<string, Suggestion> {
  const [found, setFound] = useState(NONE)
  const ask = useRef(query)
  ask.current = query
  const readFor = useRef<unknown>(null)
  const kept = useRef('')
  useEffect(() => {
    if (!doc) return undefined
    let stale = false
    const timer = window.setTimeout(
      () => {
        void ask.current<unknown>('comment.list', {})
          .then((answer) => {
            if (stale) return
            const next = answer === null ? NONE : suggestionsOf(answer)
            // The same suggestions keep the same map, so the panel draws nothing again.
            const key = JSON.stringify([...next])
            if (key === kept.current) return
            kept.current = key
            setFound(next)
          })
          .catch(() => undefined)
      },
      readFor.current === doc ? READ_PAUSE_MS : 0,
    )
    readFor.current = doc
    return () => {
      stale = true
      window.clearTimeout(timer)
    }
  }, [doc, revision])
  return found
}

/**
 * A thread's suggestion beside its first comment's tools: the text it changes, struck through, and
 * the text it becomes; while it is open, Accept and Reject for a person who may decide it, after
 * that what came of it.
 */
export function SuggestionActions({ suggestion, canAccept, canReject, onAccept, onReject, t }: { suggestion: Suggestion; canAccept: boolean; canReject: boolean; onAccept: () => void; onReject: () => void; t: Strings }) {
  const { text, quote, outcome } = suggestion
  const change = text ? t('suggestionChange', { quote, text }) : t('suggestionDelete', { quote })
  return (
    <span className="doc-suggestion" data-outcome={outcome} data-testid="doc-suggestion">
      <span className="doc-suggestion-change" title={change} aria-label={change} data-testid="doc-suggestion-change">
        <del>{quote}</del>
        <span aria-hidden="true"> → </span>
        <ins>{text}</ins>
      </span>
      {outcome ? (
        <span className="doc-suggestion-outcome" data-testid="doc-suggestion-outcome">
          {t(outcome === 'accepted' ? 'suggestionAccepted' : 'suggestionRejected')}
        </span>
      ) : (
        <>
          {canAccept ? (
            <Button size="2xs" variant="primary" title={t('suggestionAcceptLabel')} aria-label={t('suggestionAcceptLabel')} onClick={onAccept} data-testid="doc-suggestion-accept">
              {t('suggestionAccept')}
            </Button>
          ) : null}
          {canReject ? (
            <Button size="2xs" title={t('suggestionRejectLabel')} aria-label={t('suggestionRejectLabel')} onClick={onReject} data-testid="doc-suggestion-reject">
              {t('suggestionReject')}
            </Button>
          ) : null}
        </>
      )}
    </span>
  )
}
