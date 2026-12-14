import { useEffect, useMemo, useRef } from 'react'
import { CommentMarker, useFrameComments, type KitCanvasView, type RasterRect } from '@kition/sdk/editor'
import type { KitCommentAnchor } from '@kition/sdk/protocol'
import { hostMarks, locatedList, type HostMark, type LocatedAnchor } from './hostAnchors'

/**
 * Where comment threads are on the pages (KitCommon CM-C8). The editor frame lists the document's
 * threads (`comment.list`; comments are the document's threads only, on every host, D2); the
 * engine finds every open thread's anchor in this view (`comment.locate`: through edits and page
 * breaks) and the kit draws Tessera's `CommentMarker` (`range`: a flag at the start of the text)
 * over the visible lines. Resolved threads have no marker.
 */

type Query = <R>(id: string, params?: Record<string, unknown>) => Promise<R | null>

/** Where each thread's anchor is now (in the order asked, not found ones too). */
export type CommentPlaces = { threads: ReadonlyArray<{ id: string; resolved: boolean; count: number }>; located: readonly LocatedAnchor[] }

const NO_PLACES: CommentPlaces = { threads: [], located: [] }

/** The marks to draw: the open threads found in the document, on the canvas (`hostMarks`). */
export function marksOf(places: CommentPlaces, pages: readonly RasterRect[], selected: string | null): HostMark[] {
  return hostMarks(places.threads.map((thread) => ({ ...thread, anchor: {} })), places.located, pages, selected)
}

/**
 * Finds the open threads in the document after every change (rendered inside the editor frame,
 * whose comments it reads).
 */
export function CommentPlacesOf({ query, revision, onPlaces, onThreads }: {
  query: Query
  /** Changes when a thread's place may have: the content or the pages changed (not the caret). */
  revision: string | number | undefined
  onPlaces: (places: CommentPlaces) => void
  /** How many threads the document has, and the one selected in the comments panel. */
  onThreads: (count: number, selected: string | null, available: boolean) => void
}) {
  const comments = useFrameComments()
  const count = comments?.threads.length ?? 0
  const selected = comments?.selected ?? null
  const available = comments?.available === true
  const latestThreads = useRef(onThreads)
  latestThreads.current = onThreads
  useEffect(() => latestThreads.current(count, selected, available), [count, selected, available])

  const open = useMemo(
    () => (comments?.threads ?? []).filter((thread) => !thread.resolved && (thread.anchor.ids?.length ?? 0) > 0).map((thread) => ({ id: thread.id, anchor: thread.anchor as KitCommentAnchor, resolved: false, count: thread.comments.length })),
    [comments?.threads],
  )
  const latestPlaces = useRef(onPlaces)
  latestPlaces.current = onPlaces
  useEffect(() => {
    if (!open.length) {
      latestPlaces.current(NO_PLACES)
      return undefined
    }
    let stale = false
    void query<unknown>('comment.locate', { anchors: open.map((thread) => thread.anchor) }).then((answer) => {
      if (stale) return
      latestPlaces.current({
        threads: open.map(({ id, resolved, count }) => ({ id, resolved, count })),
        located: locatedList(answer, open.length),
      })
    })
    return () => {
      stale = true
    }
  }, [open, query, revision])

  return null
}

/**
 * The markers over the canvas, each at the start of its thread's text: positioned from the canvas
 * view so they follow scrolling and zooming. A thread opens by its marker.
 */
export function CommentMarks({ view, marks }: { view: KitCanvasView; marks: readonly HostMark[] }) {
  const comments = useFrameComments()
  const { zoom } = view
  return (
    <div className="doc-comment-marks" data-testid="doc-comment-marks">
      {marks.map(({ id, line, rects }) => {
        // Keep the flag beside the first visible line, including when the range spans pages.
        const range = rects.length ? rects : [{ ...line, width: 1 }]
        const visible = range.map((rect) => ({
          x: (rect.x - view.x) * zoom,
          y: (rect.y - view.y) * zoom,
          width: rect.width * zoom,
          height: rect.height * zoom,
        })).filter((rect) => rect.y + rect.height > 0 && rect.y < view.height)
        if (!visible.length) return null
        const props = comments?.markerProps(id, { rects: visible })
        return props ? <CommentMarker key={id} {...props} className="doc-file-comment-mark" /> : null
      })}
    </div>
  )
}
