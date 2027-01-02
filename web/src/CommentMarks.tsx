import { useEffect, useMemo, useRef, useState, type MouseEvent, type PointerEvent as ReactPointerEvent } from 'react'
import { CommentMarker, CommentThread, useFrameComments, useKitEditor, type KitCanvasView, type RasterRect } from '@kition/base/editor'
import type { KitCommentAnchor } from '@kition/base/protocol'
import { hostMarks, locatedList, type HostMark, type LocatedAnchor } from './hostAnchors'
import { focusText } from './focus'
import { opensWithComments } from './openComments'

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
export function CommentPlacesOf({ query, revision, onPlaces, onThreads, onComposing }: {
  query: Query
  /** Changes when a thread's place may have: the content or the pages changed (not the caret). */
  revision: string | number | undefined
  onPlaces: (places: CommentPlaces) => void
  /** How many threads the document has, and the one selected in the comments panel (`own`: with a first comment this person may write anew, as the panel has it). */
  onThreads: (count: number, selected: string | null, available: boolean, own: boolean) => void
  /** A new thread's field opened (true) or went (sent or dropped: false). */
  onComposing: (composing: boolean) => void
}) {
  const comments = useFrameComments()
  // A document with comments opens with the panel beside it; from then on the panel is the
  // person's: comments added later, or the file read again, do not open it.
  const { session } = useKitEditor()
  const loaded = session.doc != null
  const setShown = comments?.setShown
  const asked = useRef(false)
  useEffect(() => {
    if (!loaded || !setShown || asked.current) return
    asked.current = true
    void query<unknown>('comment.list', {}).then((answer) => {
      if (opensWithComments(answer, window.innerWidth)) setShown(true)
    })
  }, [loaded, query, setShown])
  const composing = comments?.panelProps.newThread != null
  const latestComposing = useRef(onComposing)
  latestComposing.current = onComposing
  const wasComposing = useRef(false)
  useEffect(() => {
    if (composing === wasComposing.current) return
    wasComposing.current = composing
    latestComposing.current(composing)
  }, [composing])
  const count = comments?.threads.length ?? 0
  const selected = comments?.selected ?? null
  const available = comments?.available === true
  const thread = comments?.threads.find(({ id }) => id === selected)
  const first = thread?.comments[0]
  const own = thread !== undefined && first !== undefined && comments?.panelProps.canEdit?.(first, thread) === true
  const latestThreads = useRef(onThreads)
  latestThreads.current = onThreads
  useEffect(() => latestThreads.current(count, selected, available, own), [count, selected, available, own])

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

/** A caret moved redraws its overlay, not the pages. */
const NO_PAGE_DAMAGE = { x0: 0, y0: 0, x1: 0, y1: 0 }

/** How far a press on commented text moves before it is a drag that selects, in pixels. */
const DRAG = 3
/**
 * How long a thread shown from a click on its text stays up while the keyboard goes back to the
 * text, in milliseconds: the thread's popover would close as the focus leaves it.
 */
const SETTLE_MS = 500

/**
 * The markers over the canvas, each at the start of its thread's text: positioned from the canvas
 * view so they follow scrolling and zooming. A thread opens by its marker: its flag, or a click on
 * its text. The commented text stays text: a press on it puts the caret there (a click also shows
 * the thread beside it, the keyboard staying in the text), and a drag from it selects, as on any
 * other text.
 */
export function CommentMarks({ view, marks, pages }: { view: KitCanvasView; marks: readonly HostMark[]; pages: readonly RasterRect[] }) {
  const comments = useFrameComments()
  const { session } = useKitEditor()
  const { zoom } = view
  // The text's place under a pointer (a page index and page points), as the canvas sends a press.
  const latest = useRef({ view, pages })
  latest.current = { view, pages }
  const placeAt = (clientX: number, clientY: number, extend: boolean) => {
    const surface = document.querySelector<HTMLCanvasElement>('[data-testid=kit-canvas-surface]')
    const { view: now, pages: list } = latest.current
    if (!surface || !(now.zoom > 0)) return
    const box = surface.getBoundingClientRect()
    const x = now.x + (clientX - box.left) / now.zoom
    const y = now.y + (clientY - box.top) / now.zoom
    const page = list.findIndex((p) => y >= p.y0 && y <= p.y1)
    if (page < 0) return
    // In the session's order, after the thread's own `comment.goto` when a click selects it too.
    void session.run('caret.set', { page, x: x - list[page].x0, y: y - list[page].y0, extend }, NO_PAGE_DAMAGE).catch(() => undefined)
  }
  // A press on commented text, while it is held: where it started and whether it became a drag.
  const press = useRef<{ x: number; y: number; dragged: boolean } | null>(null)
  // The last press on a thread's text (not its flag): its thread shows without taking the keyboard.
  const fromText = useRef(false)
  // The thread shown beside its mark, and when it was shown.
  const [shownId, setShownId] = useState<string | null>(null)
  const shownAt = useRef(0)
  // Typing in the text puts the thread shown from it away (it sits over the line).
  useEffect(() => {
    if (shownId == null) return undefined
    const key = (event: KeyboardEvent) => {
      if (event.target instanceof Element && event.target.classList.contains('kui-text-sink') && !['Shift', 'Control', 'Alt', 'Meta'].includes(event.key)) setShownId(null)
    }
    document.addEventListener('keydown', key, true)
    return () => document.removeEventListener('keydown', key, true)
  }, [shownId])
  // A drag that started on the pages goes on over commented text: the marks let it through.
  const layer = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const surface = (target: EventTarget | null) => target instanceof HTMLCanvasElement && target.classList.contains('kui-canvas-surface')
    const down = (event: PointerEvent) => {
      if (surface(event.target)) layer.current?.setAttribute('data-passive', '')
    }
    const up = () => layer.current?.removeAttribute('data-passive')
    window.addEventListener('pointerdown', down, true)
    window.addEventListener('pointerup', up, true)
    window.addEventListener('pointercancel', up, true)
    return () => {
      window.removeEventListener('pointerdown', down, true)
      window.removeEventListener('pointerup', up, true)
      window.removeEventListener('pointercancel', up, true)
    }
  }, [])
  const onText = (target: EventTarget) => target instanceof Element && target.closest('.kui-comment-rect') != null
  const down = (event: ReactPointerEvent) => {
    if (event.button !== 0 || !onText(event.target)) return
    press.current = { x: event.clientX, y: event.clientY, dragged: false }
    placeAt(event.clientX, event.clientY, event.shiftKey)
    const move = (moved: PointerEvent) => {
      const held = press.current
      if (!held) return
      if (!held.dragged && Math.hypot(moved.clientX - held.x, moved.clientY - held.y) < DRAG) return
      held.dragged = true
      placeAt(moved.clientX, moved.clientY, true)
    }
    const up = () => {
      window.removeEventListener('pointermove', move, true)
      window.removeEventListener('pointerup', up, true)
      window.removeEventListener('pointercancel', up, true)
      // The click that follows a drag is no click on the thread.
      window.setTimeout(() => {
        press.current = null
      }, 0)
    }
    window.addEventListener('pointermove', move, true)
    window.addEventListener('pointerup', up, true)
    window.addEventListener('pointercancel', up, true)
  }
  return (
    <div
      ref={layer}
      className="doc-comment-marks"
      onPointerDownCapture={down}
      // A press on commented text keeps the keyboard in the text.
      onMouseDownCapture={(event: MouseEvent) => {
        if (event.button === 0 && onText(event.target)) event.preventDefault()
      }}
      onClickCapture={(event: MouseEvent) => {
        if (press.current?.dragged && onText(event.target)) event.stopPropagation()
      }}
      data-testid="doc-comment-marks"
    >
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
        const props = comments?.markerProps(id, {
          rects: visible,
          // The flag selects the thread (its text selected); a click on the text selects it too and
          // leaves the caret where the person clicked.
          onPress: (event) => {
            const text = onText(event.target)
            fromText.current = text
            comments?.select(id)
            if (text && 'clientX' in event) placeAt(event.clientX, event.clientY, false)
          },
          // Shown from its text, the thread stays up as the keyboard goes back to the text.
          threadOpen: shownId === id,
          onThreadOpenChange: (open) => {
            if (open) {
              shownAt.current = performance.now()
              setShownId(id)
              if (fromText.current) window.setTimeout(focusText, 50)
            } else if (!fromText.current || performance.now() - shownAt.current > SETTLE_MS) {
              setShownId((shown) => (shown === id ? null : shown))
            }
          },
        })
        if (!props) return null
        const { renderThread } = props
        // Shown from a click on the text, the thread leaves the keyboard there (its reply field
        // takes it at a press of its own).
        const thread = renderThread
          ? (close: () => void) => {
              const shown = fromText.current ? comments?.threadProps(id) : null
              return shown ? <CommentThread {...shown} autoFocus={false} onClose={close} /> : renderThread(close)
            }
          : undefined
        return <CommentMarker key={id} {...props} renderThread={thread} className="doc-file-comment-mark" />
      })}
    </div>
  )
}
