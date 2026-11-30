import { createContext, useContext, useEffect, useMemo, useRef, useSyncExternalStore, type ReactNode } from 'react'
import type { KitEngine } from '@kition/sdk/editor'
import type { CommentThread } from './Comments'
import type { FormatState, StyleEntry, ViewState } from './doc'
import type { SharedCaret } from './presence'

/**
 * The editor's own reads of the engine, asked together: after every change one call (`queries`, the
 * engine's batch of reads) answers what follows the caret, the formatting at it and the view (and,
 * with a host that shares presence, where this person is); the styles and the comment threads
 * follow the document only, so they are asked again only when its revision or the view changed. The
 * ribbon, the read-mode bar, the comments pane and presence read them here instead of each asking
 * its own command after every change (each of which also read `inspect()` again in the engine's
 * worker).
 */
export type DocQueries = {
  format: FormatState | null
  view: ViewState | null
  styles: StyleEntry[] | null
  threads: CommentThread[] | null
  presence: SharedCaret | null
}

const NONE: DocQueries = { format: null, view: null, styles: null, threads: null, presence: null }

/** The reads' latest answers, for the components that show them (each renders again only for its own). */
export type ReadsStore = {
  get: () => DocQueries
  set: (next: DocQueries) => void
  subscribe: (listener: () => void) => () => void
}

function createReadsStore(): ReadsStore {
  let current = NONE
  const listeners = new Set<() => void>()
  return {
    get: () => current,
    set: (next) => {
      // An answer like the last keeps the last's object: nothing that shows it renders again.
      const kept = Object.fromEntries(
        (Object.keys(next) as Array<keyof DocQueries>).map((key) => [key, JSON.stringify(next[key]) === JSON.stringify(current[key]) ? current[key] : next[key]]),
      ) as DocQueries
      if ((Object.keys(kept) as Array<keyof DocQueries>).every((key) => kept[key] === current[key])) return
      current = kept
      for (const listener of listeners) listener()
    },
    subscribe: (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
  }
}

const NO_STORE: ReadsStore = { get: () => NONE, set: () => undefined, subscribe: () => () => undefined }
const QueriesContext = createContext<ReadsStore>(NO_STORE)

export function DocQueriesProvider({ value, children }: { value: ReadsStore; children: ReactNode }) {
  return <QueriesContext.Provider value={value}>{children}</QueriesContext.Provider>
}

/** The part `select` takes of what the editor last read (see `DocQueries`), from `store`. */
export function useReads<R>(store: ReadsStore, select: (reads: DocQueries) => R): R {
  const latest = useRef(select)
  latest.current = select
  return useSyncExternalStore(store.subscribe, () => latest.current(store.get()))
}

/** What the editor last read of the engine (see `DocQueries`). */
export function useDocQueries() {
  const store = useContext(QueriesContext)
  return useSyncExternalStore(store.subscribe, store.get)
}

type Read = [command: string, params: Record<string, unknown>]

/**
 * Asks the reads after each change of the editor (`change`, kit-editor's change counter): those
 * that follow the caret every time, those that follow the document when `revision` (the engine's)
 * moved or the view changed. `presence`: whether the host shares presence.
 */
export function useEngineReads(doc: KitEngine | null, change: number, revision: number | null, presence: boolean): ReadsStore {
  const store = useMemo(() => createReadsStore(), [])
  // What the document's reads were last asked for: the engine, its revision, the view's answer.
  const asked = useRef<{ doc: KitEngine; revision: number | null; view: string } | null>(null)
  useEffect(() => {
    if (!doc) return undefined
    let stale = false
    const ask = async (withDocument: boolean) => {
      const reads: Read[] = [
        ['format.state', {}],
        ['view.state', {}],
        ...(presence ? ([['presence.caret', {}]] as Read[]) : []),
        ...(withDocument ? ([['style.list', {}], ['comment.threads', {}]] as Read[]) : []),
      ]
      const raw = await doc.invoke<string>('queries', JSON.stringify(reads)).catch(() => null)
      const parsed = raw ? (JSON.parse(raw) as unknown[]) : []
      const at = (command: string) => {
        const index = reads.findIndex(([id]) => id === command)
        return index >= 0 ? (parsed[index] ?? null) : undefined
      }
      return { at, withDocument }
    }
    const take = ({ at, withDocument }: Awaited<ReturnType<typeof ask>>) => {
      const previous = store.get()
      const next: DocQueries = {
        format: (at('format.state') as FormatState | null) ?? null,
        view: (at('view.state') as ViewState | null) ?? null,
        presence: presence ? ((at('presence.caret') as SharedCaret | null) ?? null) : null,
        styles: withDocument ? ((at('style.list') as StyleEntry[] | null) ?? []) : previous.styles,
        threads: withDocument ? ((at('comment.threads') as CommentThread[] | null) ?? []) : previous.threads,
      }
      store.set(next)
      return JSON.stringify(next.view)
    }
    const before = asked.current
    const withDocument = !before || before.doc !== doc || before.revision !== revision
    void ask(withDocument).then(async (answer) => {
      if (stale) return
      const view = take(answer)
      if (withDocument) {
        asked.current = { doc, revision, view }
        return
      }
      // The view changed (another layout, Show/Hide ¶): the threads' places and the styles may have
      // too, without the document's revision: they are asked again once.
      if (before && view !== before.view) {
        asked.current = { doc, revision, view }
        const again = await ask(true)
        if (!stale) asked.current = { doc, revision, view: take(again) }
      }
    })
    return () => {
      stale = true
    }
  }, [change, doc, presence, revision, store])
  return store
}
