import { useEffect, useRef } from 'react'
import { Button, type CommentThreadData } from '@kition/tessera/ui'
import { useFrameComments, type Strings } from '@kition/base/editor'
import { suggestionsOf, type Suggestion } from './suggestions'

export const NO_SUGGESTIONS: ReadonlyMap<string, Suggestion> = new Map()

type Query = <R>(id: string, params?: Record<string, unknown>) => Promise<R | null>

/**
 * What can change a thread's suggestion in the panel's threads: which threads there are, their
 * first comments, and whether each is resolved (an accept or a reject resolves it; undone, it is
 * open again). Typing in the document changes none of it.
 */
function suggestionKey(threads: readonly CommentThreadData[]): string {
  return JSON.stringify(threads.map((thread) => [thread.id, thread.resolved, thread.comments[0]?.id, thread.comments[0]?.created]))
}

/**
 * Reads the suggestions of the document's threads, by thread id (rendered inside the editor frame,
 * whose comments it follows). The panel's threads do not carry them, so they are read from
 * `comment.list` when the panel's threads change in a way that can change a suggestion; an edit
 * of the text reads nothing more than the panel does.
 */
export function SuggestionsOf({ query, onSuggestions }: { query: Query; onSuggestions: (found: ReadonlyMap<string, Suggestion>) => void }) {
  const comments = useFrameComments()
  const key = suggestionKey(comments?.threads ?? [])
  const ask = useRef(query)
  ask.current = query
  const tell = useRef(onSuggestions)
  tell.current = onSuggestions
  const kept = useRef('')
  useEffect(() => {
    let stale = false
    // No threads: no suggestions, nothing to read.
    const read = key === '[]' ? Promise.resolve(null) : ask.current<unknown>('comment.list', {})
    void read
      .then((answer) => {
        if (stale) return
        const found = answer === null ? NO_SUGGESTIONS : suggestionsOf(answer)
        // The same suggestions keep the same map, so the panel draws nothing again.
        const same = JSON.stringify([...found])
        if (same === kept.current) return
        kept.current = same
        tell.current(found)
      })
      .catch(() => undefined)
    return () => {
      stale = true
    }
  }, [key])
  return null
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
