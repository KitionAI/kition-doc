import { useEffect, useMemo, useState, type ComponentProps } from 'react'
import { drawEngineOverlays, useKitEditor, type EngineToolResponse, type KitPointer, type KitTool, type RasterRect } from '@kition/base/editor'
import { DocumentCanvas } from './DocumentCanvas'
import { edgeScrolling } from './edgeScroll'

// Moving the selection redraws its overlay. The page pixels stay valid.
const NO_PAGE_DAMAGE = { x0: 0, y0: 0, x1: 0, y1: 0 }

type Props = Omit<ComponentProps<typeof DocumentCanvas>, 'tool' | 'decorate'> & {
  pages: RasterRect[]
  selected: boolean
  size: () => { width: number; height: number } | null
}

// Hit-test through the navigation command. The editing tool's pointer can resize a table,
// drag selected text or create a header on a double click.
export function ViewerCanvas({ pages, selected, size, ...props }: Props) {
  const { session: { doc, change, inOrder, run } } = useKitEditor()
  const [highlights, setHighlights] = useState<EngineToolResponse['overlays']>([])
  useEffect(() => {
    if (!doc || !selected) return
    let current = true
    void doc.tool<EngineToolResponse>('toolState', [0, 0, '{}', 1]).then(({ value }) => {
      if (current) setHighlights(value.overlays.filter((overlay) => overlay.kind === 'highlight'))
    }).catch(() => { if (current) setHighlights([]) })
    return () => { current = false }
  }, [doc, change.revision, selected])
  const decorate = useMemo(() => selected ? drawEngineOverlays(highlights) : null, [selected, highlights])

  const tool = useMemo(() => {
    const text: KitTool = {
      id: 'text',
      cursor: 'text',
      begin(start) {
        const pageAt = (point: KitPointer) => pages.findIndex((p) => point.y >= p.y0 && point.y <= p.y1)
        const first = pageAt(start)
        if (first < 0 || start.x < pages[first].x0 || start.x > pages[first].x1) return
        const place = (at: KitPointer, extend: boolean, unit?: string) => {
          const page = pageAt(at)
          if (page < 0) return
          return run('caret.set', { page, x: at.x - pages[page].x0, y: at.y - pages[page].y0, extend, unit }, NO_PAGE_DAMAGE, { inOrder: true })
        }
        const unit = start.clicks === 2 ? 'word' : start.clicks === 3 ? 'paragraph' : undefined
        void inOrder(async () => place(start, start.shift, unit)).catch(() => undefined)
        // Keep the newest drag sample while the engine is busy. The release and subsequent
        // keyboard or clipboard actions use the same ordered session.
        let last = start
        let pending = false
        const move = (point: KitPointer) => {
          if (point.x === last.x && point.y === last.y) return
          last = point
          if (pending) return
          pending = true
          void inOrder(async () => {
            pending = false
            await place(last, true)
          }).catch(() => undefined)
        }
        return { move, end: move }
      },
    }
    return edgeScrolling(text, () => ({ cursor: text.cursor, size: size() }))
  }, [pages, run, inOrder, size])
  return <DocumentCanvas {...props} tool={tool} decorate={decorate} />
}
