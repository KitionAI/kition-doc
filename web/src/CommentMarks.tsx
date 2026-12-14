import { useEffect, useMemo, useRef, useState, type CSSProperties, type RefObject } from 'react'
import { CommentMarker, IconButton, useFrameComments, useKitEditor, useUi, type KitCanvasHandle, type KitCanvasView, type RasterRect } from '@kition/sdk/editor'
import type { KitCommentAnchor, KitShownThread } from '@kition/sdk/protocol'
import { MessageSquarePlusIcon } from '@kition/tessera/icons/react'
import { hostMarks, hostOwnsComments, locateAnchors, type HostMark, type LocatedAnchor } from './hostAnchors'
import { showCaret } from './followCaret'
import { useDocQueries } from './queries'

/** File navigation counts only the document's threads. Host navigation never moves the selection. */
export function CommentRequests({ canvas, pages, onCount, onAvailable }: {
  canvas: RefObject<KitCanvasHandle | null>
  pages: readonly RasterRect[]
  onCount: (count: number) => void
  onAvailable: (available: boolean) => void
}) {
  const { host, query } = useKitEditor()
  const comments = useFrameComments()
  const count = comments?.threads.length ?? 0
  const available = comments?.available === true
  useEffect(() => onCount(count), [count, onCount])
  useEffect(() => onAvailable(available), [available, onAvailable])

  const latest = useRef({ pages, query })
  latest.current = { pages, query }
  useEffect(() => {
    if (!hostOwnsComments(host)) return
    host.locateComments(async (anchors) => (await locateAnchors(latest.current.query, anchors, 'document')).map((place) => place.found))
    let visit = 0
    if (!('onRevealComment' in host) || typeof host.onRevealComment !== 'function') return
    const off: () => void = host.onRevealComment(async (anchor: KitCommentAnchor) => {
      const token = ++visit
      const [place] = await locateAnchors(latest.current.query, [anchor], 'document')
      const at = place?.at ?? place?.rects[0]
      const page = at && latest.current.pages[at.page]
      const handle = canvas.current
      if (token !== visit || !at || !page || !handle?.view()) return false
      showCaret(handle, { page: at.page, x: page.x0 + at.x, top: page.y0 + at.y, height: at.height })
      return true
    })
    return () => {
      visit++
      off()
    }
  }, [canvas, host])
  return null
}

const NONE: KitShownThread[] = []

/** Resolve file and host threads separately: only host anchors require a verified quote. */
function useMarks(threads: readonly KitShownThread[], revision: number | undefined, pages: readonly RasterRect[], space?: 'document') {
  const { query } = useKitEditor()
  const [marks, setMarks] = useState<{ threads: readonly KitShownThread[]; places: LocatedAnchor[] }>()
  useEffect(() => {
    if (!threads.length) return
    let stale = false
    void locateAnchors(query, threads.map((thread) => thread.anchor), space).then((places) => {
      if (!stale) setMarks({ threads, places })
    })
    return () => { stale = true }
  }, [query, revision, space, threads])
  return useMemo(() => marks?.threads === threads ? hostMarks(threads, marks.places, pages, null) : [], [threads, marks, pages])
}

/** The flag sits beside the first visible line, including when the range spans pages. */
function visibleRects({ line, rects }: HostMark, view: KitCanvasView) {
  const range = rects.length ? rects : [{ ...line, width: 1 }]
  return range.map((rect) => ({
    x: (rect.x - view.x) * view.zoom,
    y: (rect.y - view.y) * view.zoom,
    width: rect.width * view.zoom,
    height: rect.height * view.zoom,
  })).filter((rect) => rect.y + rect.height > 0 && rect.y < view.height)
}

/** The Comment button's size and distance from the page edge in CSS pixels. */
const BUTTON = 24
const INSET = 12

export function CommentMarks({ view, pages, revision }: { view: KitCanvasView; pages: readonly RasterRect[]; revision?: number }) {
  const { host, t } = useKitEditor()
  const comments = useFrameComments()
  const create = useUi().state('command:comment.add')
  const fileThreads = useMemo(() => (comments?.threads ?? [])
    .filter((thread) => !thread.resolved && thread.anchor.ids?.length)
    .map((thread) => ({ id: thread.id, anchor: thread.anchor as KitCommentAnchor, resolved: false, count: thread.comments.length })), [comments?.threads])
  const hostThreads = useMemo(() => comments?.hostThreads.filter((thread) => !thread.resolved) ?? NONE, [comments?.hostThreads])
  const fileMarkers = useMarks(fileThreads, revision, pages)
  const hostMarkers = useMarks(hostThreads, revision, pages, 'document')
  const { selection } = useDocQueries()
  const page = selection && pages[selection.page]
  const top = page && selection ? (page.y0 + selection.y + selection.height / 2 - view.y) * view.zoom - BUTTON / 2 : null
  // Preserve the text highlight while separating flags at the same starting point.
  const occupied = new Map<string, number>()
  const marker = (mark: HostMark, source: 'file' | 'host') => {
    const rects = visibleRects(mark, view)
    if (!comments || !rects.length) return null
    const props: ReturnType<typeof comments.markerProps> = source === 'file'
      ? comments.markerProps(mark.id, { rects })
      : 'hostMarkerProps' in comments && typeof comments.hostMarkerProps === 'function'
        ? comments.hostMarkerProps(mark.id, { rects })
        : null
    if (!props) return null
    const { x, y } = rects[0]
    const key = `${Math.round(x)},${Math.round(y)}`
    const offset = occupied.get(key) ?? 0
    occupied.set(key, offset + 12)
    const style = offset ? { '--doc-comment-offset': `${x + offset + 8 < view.width ? offset : -offset}px` } as CSSProperties : undefined
    return <CommentMarker key={`${source}-${mark.id}`} {...props} style={style} className={`doc-${source}-comment-mark`} />
  }
  return (
    <div className="doc-comment-marks" data-testid="doc-comment-marks">
      {fileMarkers.map((mark) => marker(mark, 'file'))}
      {hostMarkers.map((mark) => marker(mark, 'host'))}
      {hostOwnsComments(host) && comments && !create.hidden && page && top !== null && top > -BUTTON && top < view.height ? (
        <span className="doc-comment-add" style={{ left: Math.min((page.x1 - view.x) * view.zoom, view.width) - INSET - BUTTON, top }}>
          <IconButton icon={MessageSquarePlusIcon} label={t('commonNewComment')} size="2xs" disabled={!comments.canComment || create.disabled} onPointerDown={(event) => event.preventDefault()} onClick={comments.startNew} data-testid="doc-host-comment-add" />
        </span>
      ) : null}
    </div>
  )
}
