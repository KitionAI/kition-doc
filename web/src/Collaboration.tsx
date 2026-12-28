import { useEffect, useState } from 'react'
import { CollaborationOverlay, useHistoryAuthors, useKitEditor, useLeases, usePresence, type CollaborationLocate, type KitCanvasView, type KitEngine, type KitPresence, type RasterRect } from '@kition/base/editor'
import type { PlacedCaret } from './presenceMarks'

type Target = Parameters<CollaborationLocate>[0]
type Fragment = PlacedCaret['rects'][number]

/** The engine locates KDM state identities in page points. The canvas view supplies their current screen positions. */
export function Collaboration({ doc, revision, pages, view, local }: { doc: KitEngine, revision: number, pages: RasterRect[], view: KitCanvasView, local: KitPresence | null }) {
  const { host } = useKitEditor()
  const { peers } = usePresence(host, local)
  const { leases } = useLeases()
  const authors = useHistoryAuthors(host.historyAuthors)
  const targets: Target[] = []
  for (const p of peers) {
    targets.push(...p.selection)
    if (p.caret) targets.push(p.caret)
    if (p.textRange) targets.push(p.textRange, p.textRange.focus)
  }
  for (const l of leases) if (!l.holder.self) targets.push(l.scope)
  for (const a of authors) targets.push(...a.objects)
  const key = JSON.stringify([...new Set(targets.map(t => JSON.stringify(t)))])
  const [places, setPlaces] = useState(new Map<string, Fragment[]>())
  useEffect(() => {
    let current = true
    const keys: string[] = JSON.parse(key)
    if (!keys.length) return
    const targets: Target[] = keys.map(k => JSON.parse(k))
    const ids = targets.filter((t): t is string => typeof t === 'string')
    const positions = targets.filter(t => typeof t !== 'string')
    const requests = positions.map(t => 'focus' in t ? { caret: t.focus, anchor: t.anchor } : { caret: t })
    void Promise.all([
      ids.length ? doc.invoke<string>('objectPlaces', JSON.stringify(ids)).then(s => JSON.parse(s) as Fragment[][]) : [],
      positions.length ? doc.invoke<string>('queries', JSON.stringify([['presence.locate', { places: requests }]])).then(s => JSON.parse(s)[0] as PlacedCaret[]) : [],
    ]).then(([objects, text]) => {
      if (!current) return
      const next = new Map<string, Fragment[]>()
      ids.forEach((id, i) => next.set(JSON.stringify(id), objects[i] ?? []))
      positions.forEach((target, i) => {
        const r = text[i]
        next.set(JSON.stringify(target), !r ? [] : 'focus' in target ? r.rects : r.caret ? [{ ...r.caret, width: 2 / view.zoom }] : [])
      })
      setPlaces(next)
    }).catch(() => { if (current) setPlaces(new Map()) })
    return () => { current = false }
  }, [key, revision, doc, view.zoom])
  const locate: CollaborationLocate = target => (places.get(JSON.stringify(target)) ?? []).flatMap(r => {
    const page = pages[r.page]
    if (!page) return []
    const left = (page.x0 + r.x - view.x) * view.zoom
    const top = (page.y0 + r.y - view.y) * view.zoom
    const x = Math.max(0, left), y = Math.max(0, top)
    const width = Math.min(view.width, left + r.width * view.zoom) - x
    const height = Math.min(view.height, top + r.height * view.zoom) - y
    return width > 0 && height > 0 ? [{ x, y, width, height }] : []
  })
  return <CollaborationOverlay locate={locate} />
}
