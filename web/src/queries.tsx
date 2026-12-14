import { createContext, useContext, useEffect, useMemo, useRef, useSyncExternalStore, type ReactNode } from 'react'
import type { KitEngine } from '@kition/sdk/editor'
import type { FormatState, FormatStateAnswer, StyleEntry, ViewState } from './doc'
import { selectionLine, type PlacedLine } from './hostAnchors'
import type { SharedCaret } from './presenceMarks'

/**
 * The editor's own reads of the engine, asked together: after every change one call (`queries`, the
 * engine's batch of reads) answers what follows the caret, the formatting at it and the view (and,
 * with a host that shares presence, where this person is); the styles follow the document revision. The ribbon, the read-mode bar
 * and presence read them here instead of each asking
 * its own command after every change (each of which also read `inspect()` again in the engine's
 * worker).
 */
export type DocQueries = {
  format: FormatState | null
  view: ViewState | null
  styles: StyleEntry[] | null
  presence: SharedCaret | null
  selection: PlacedLine | null
}

const NONE: DocQueries = { format: null, view: null, styles: null, presence: null, selection: null }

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

/** Caret reads share a single message. Styles depend only on the document. */
export function useEngineReads(doc: KitEngine | null, change: number, presence: boolean, selection: boolean): ReadsStore {
  const store = useMemo(() => createReadsStore(), [doc])
  const version = doc?.info.replica?.join(',') ?? doc?.info.revision
  const styleVersion = useRef<{ store: ReadsStore; version: typeof version } | null>(null)
  useEffect(() => {
    if (!doc) return
    let stale = false
    const reads: Read[] = [['format.state', {}], ['view.state', {}]]
    if (presence) reads.push(['presence.caret', {}])
    if (selection) reads.push(['comment.anchor', { space: 'document' }])
    const needStyles = styleVersion.current?.store !== store || styleVersion.current.version !== version
    if (needStyles) reads.push(['style.list', {}])
    void doc.invoke<string>('queries', JSON.stringify(reads)).then((raw) => {
      if (stale) return
      const answers = JSON.parse(raw) as unknown[]
      const at = (id: string) => answers[reads.findIndex(([command]) => command === id)] ?? null
      const styles = needStyles ? at('style.list') as StyleEntry[] | null : store.get().styles
      if (styles !== null) styleVersion.current = { store, version }
      store.set({
        format: (at('format.state') as FormatStateAnswer | null)?.effective ?? null,
        view: at('view.state') as ViewState | null,
        presence: at('presence.caret') as SharedCaret | null,
        selection: selectionLine(at('comment.anchor')),
        styles,
      })
    }).catch(() => undefined)
    return () => { stale = true }
  }, [change, doc, presence, selection, store, version])
  return store
}
