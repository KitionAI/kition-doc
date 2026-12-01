import { useEffect, useMemo, useRef } from 'react'
import { CommentMarker, IconButton, useFrameComments, type HostConnection, type KitCanvasView, type RasterDecoration, type RasterRect } from '@kition/sdk/editor'
import type { KitCommentAnchor } from '@kition/sdk/protocol'
import { MessageSquarePlusIcon as MessageSquarePlus } from '@kition/tessera/icons/react'
import { foundList, hostMarks, locatedList, selectionLine, type HostMark, type LocatedAnchor, type PlacedLine } from './hostAnchors'

/**
 * Where comment threads are on the pages (KitCommon CM-C8). The editor frame lists the threads
 * (`comment.list`) and, with a host that keeps threads itself (`comment-anchors`), the host's;
 * the engine finds every open thread's anchor in this view (`comment.locate`: through edits and
 * page breaks) and the kit draws Tessera's `CommentMarker` (`range`: a flag at the start of the
 * text) there. The engine tints a thread's own text on the page; a host's thread's text is tinted
 * here (`threadTint`). Resolved threads have no marker.
 */

type Query = <R>(id: string, params?: Record<string, unknown>) => Promise<R | null>

/** Where each thread's anchor is now (in the order asked, not found ones too), and which threads are the host's. */
export type CommentPlaces = { threads: ReadonlyArray<{ id: string; resolved: boolean; count: number }>; located: readonly LocatedAnchor[]; hosted: ReadonlySet<string> }

const NO_PLACES: CommentPlaces = { threads: [], located: [], hosted: new Set() }

/** The marks to draw: the open threads found in the document, on the canvas (`hostMarks`). */
export function marksOf(places: CommentPlaces, pages: readonly RasterRect[], selected: string | null): HostMark[] {
  return hostMarks(places.threads.map((thread) => ({ ...thread, anchor: {} })), places.located, pages, selected)
}

/**
 * Finds the open threads in the document after every change (rendered inside the editor frame,
 * whose comments it reads) and answers the host's `comments/locate`; with a host that keeps
 * threads, also where the selection starts, for the Comment button beside it.
 */
export function CommentPlacesOf({ host, query, revision, selectionWanted, onPlaces, onSelection, onThreads }: {
  host: HostConnection
  query: Query
  revision: unknown
  selectionWanted: boolean
  onPlaces: (places: CommentPlaces) => void
  onSelection: (line: PlacedLine | null) => void
  /** How many threads the document has, and the one selected in the comments panel. */
  onThreads: (count: number, selected: string | null) => void
}) {
  const comments = useFrameComments()
  const count = comments?.threads.length ?? 0
  const selected = comments?.selected ?? null
  const latestThreads = useRef(onThreads)
  latestThreads.current = onThreads
  useEffect(() => latestThreads.current(count, selected), [count, selected])
  const latestQuery = useRef(query)
  latestQuery.current = query
  // `comments/locate`: whether each anchor is in the document now (registered once).
  const keeps = host.commentAnchors === true
  useEffect(() => {
    if (!keeps) return
    host.locateComments(async (anchors) => (anchors.length ? foundList(locatedList(await latestQuery.current('comment.locate', { anchors }), anchors.length)) : []))
  }, [host, keeps])

  const open = useMemo(() => {
    const own = (comments?.threads ?? []).filter((thread) => !thread.resolved && (thread.anchor.ids?.length ?? 0) > 0).map((thread) => ({ id: thread.id, anchor: thread.anchor as KitCommentAnchor, resolved: false, count: thread.comments.length, hosted: false }))
    const kept = (comments?.hostThreads ?? []).filter((thread) => !thread.resolved).map((thread) => ({ id: thread.id, anchor: thread.anchor, resolved: false, count: thread.count, hosted: true }))
    return [...own, ...kept]
  }, [comments?.threads, comments?.hostThreads])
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
        hosted: new Set(open.filter((thread) => thread.hosted).map((thread) => thread.id)),
      })
    })
    return () => {
      stale = true
    }
  }, [open, query, revision])

  // Where the selection starts, for the Comment button beside it (a host that keeps threads).
  const latestSelection = useRef(onSelection)
  latestSelection.current = onSelection
  useEffect(() => {
    if (!selectionWanted) {
      latestSelection.current(null)
      return undefined
    }
    let stale = false
    void query<unknown>('comment.anchor').then((answer) => {
      if (!stale) latestSelection.current(selectionLine(answer))
    })
    return () => {
      stale = true
    }
  }, [query, revision, selectionWanted])
  return null
}

/** Tints the text of each open thread the host keeps (the engine tints the document's own), more for the selected one. */
export function threadTint(marks: readonly HostMark[], hosted: ReadonlySet<string>): RasterDecoration | null {
  const tinted = marks.filter((mark) => hosted.has(mark.id) && mark.rects.length)
  if (!tinted.length) return null
  return (context, toScreen) => {
    const accent = getComputedStyle(document.documentElement).getPropertyValue('--kit-primary').trim() || '#2b5cd9'
    context.save()
    context.fillStyle = accent
    for (const mark of tinted) {
      context.globalAlpha = mark.active ? 0.3 : 0.16
      for (const rect of mark.rects) {
        const a = toScreen(rect.x, rect.y)
        const b = toScreen(rect.x + rect.width, rect.y + rect.height)
        context.fillRect(a.x, a.y, b.x - a.x, b.y - a.y)
      }
    }
    context.restore()
  }
}

/** The Comment button's size and its distance from the page's right edge, in CSS pixels. */
const BUTTON = 24
const INSET = 12

/**
 * The markers over the canvas, each at the start of its thread's text, and, with a host that keeps
 * threads, the Comment button beside the selection in the page's right margin: positioned from the
 * canvas view so they follow scrolling and zooming. A marker opens its thread in the comments panel
 * (a host's thread: in the host, `comments/activated`).
 */
export function CommentMarks({ view, pages, marks, hosted, selection, onComment, commentLabel }: {
  view: KitCanvasView
  pages: readonly RasterRect[]
  marks: readonly HostMark[]
  hosted: ReadonlySet<string>
  selection: PlacedLine | null
  /** New Comment on the selection; none: no Comment button. */
  onComment: (() => void) | null
  commentLabel: string
}) {
  const comments = useFrameComments()
  const { zoom } = view
  const screen = (x: number, y: number) => ({ left: (x - view.x) * zoom, top: (y - view.y) * zoom })
  const shown = (top: number) => top > -BUTTON && top < view.height + BUTTON
  const selectionPage = selection ? pages[selection.page] : undefined
  const add = selection && selectionPage ? screen(selectionPage.x1 - (INSET + BUTTON) / zoom, selectionPage.y0 + selection.y + selection.height / 2 - BUTTON / zoom / 2) : null
  return (
    <div className="doc-comment-marks" data-testid="doc-comment-marks">
      {marks.map(({ id, line }) => {
        const props = comments?.markerProps(id)
        if (!props) return null
        const at = screen(line.x, line.y)
        if (!shown(at.top)) return null
        const style = { left: at.left, top: at.top, height: line.height * zoom }
        // A press anywhere on the line's mark opens the thread: the panel's (CM-C9), or a host's
        // own thread in the host (`comments/activated`), whose panel the kit does not open.
        const { onPress, ...marker } = props
        const press = hosted.has(id) ? () => comments?.select(id) : onPress
        return (
          <span key={id} className="doc-comment-mark" style={style} onClick={press ? (event) => press(event) : undefined} data-testid={hosted.has(id) ? 'doc-host-comment-marker' : undefined} data-thread={id}>
            <CommentMarker {...marker} />
          </span>
        )
      })}
      {onComment && add && shown(add.top) ? (
        <span className="doc-comment-add" style={{ left: add.left, top: add.top }}>
          <IconButton icon={MessageSquarePlus} label={commentLabel} size="2xs" onPointerDown={(event) => event.preventDefault()} onClick={onComment} data-testid="doc-host-comment-add" />
        </span>
      ) : null}
    </div>
  )
}
