import { useCallback, useRef, useState } from 'react'
import { useKitEditor, type KitEngine } from '@kition/base/editor'
import type { FontEntry } from './doc'

const lists = new WeakMap<KitEngine, { version: string | number; fonts: Promise<FontEntry[]> }>()

/** The ribbon, floating toolbar and dialog share one read when a picker needs its choices.
 * The document group can change after an edit, including undo or a remote change. */
export function useFontList() {
  const { session: { doc }, query } = useKitEditor()
  const [fonts, setFonts] = useState<FontEntry[]>([])
  const current = useRef(doc)
  current.current = doc
  const load = useCallback(() => {
    if (!doc) return
    const version = doc.info.kdmState?.join(',') ?? doc.info.revision
    let list = lists.get(doc)
    if (list?.version !== version) {
      const fonts = query<{ fonts: FontEntry[] }>('font.list').then((answer) => {
        if (!answer && lists.get(doc)?.fonts === fonts) lists.delete(doc)
        return answer?.fonts ?? []
      })
      list = { version, fonts }
      lists.set(doc, list)
    }
    void list.fonts.then((entries) => {
      if (current.current === doc && (lists.get(doc) === list || !lists.has(doc))) setFonts(entries)
    })
  }, [doc, query])
  return { fonts, load }
}
