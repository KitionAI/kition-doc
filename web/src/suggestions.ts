/**
 * Suggested changes in comment threads (`comment.add`'s `suggest`): a thread's first comment may
 * suggest that the thread's text become other text; an editor accepts it (`comment.accept`: a
 * tracked deletion and insertion by who suggested it, the thread resolved) or rejects it
 * (`comment.reject`: the thread resolved, the text as it is). `comment.list` gives the first
 * comment `suggest: {text, quote, outcome?}`.
 */

/** A thread's suggestion: what its text (`quote` when it was made) becomes, and what came of it. */
export type Suggestion = { text: string; quote: string; outcome?: 'accepted' | 'rejected' }

/** The suggestions of a `comment.list` answer (a list of threads, or `{threads}`), by thread id. */
export function suggestionsOf(answer: unknown): ReadonlyMap<string, Suggestion> {
  const list = Array.isArray(answer) ? answer : Array.isArray((answer as { threads?: unknown } | null)?.threads) ? (answer as { threads: unknown[] }).threads : []
  const found = new Map<string, Suggestion>()
  for (const item of list) {
    const thread = item as { id?: unknown; comments?: unknown } | null
    if (typeof thread?.id !== 'string' && typeof thread?.id !== 'number') continue
    const first = (Array.isArray(thread.comments) ? thread.comments[0] : undefined) as { suggest?: unknown } | undefined
    const suggest = first?.suggest as { text?: unknown; quote?: unknown; outcome?: unknown } | undefined
    if (!suggest || typeof suggest.text !== 'string' || typeof suggest.quote !== 'string') continue
    const outcome = suggest.outcome === 'accepted' || suggest.outcome === 'rejected' ? suggest.outcome : undefined
    found.set(String(thread.id), { text: suggest.text, quote: suggest.quote, ...(outcome ? { outcome } : {}) })
  }
  return found
}
