import type { RasterRect, RasterView } from '@kition/base/editor'

const PAGE_GAP = 20

/** A document opens at 100% (a CSS pixel per point), or smaller where its page is wider than the window. */
export function initialPageView(page: RasterRect, width: number): RasterView {
  const zoom = Math.min(1, Math.max(0.01, (width - 64) / (page.x1 - page.x0 + 48)))
  return { zoom, x: (page.x0 + page.x1) / 2 - width / (2 * zoom), y: page.y0 - PAGE_GAP / zoom }
}

/**
 * The page the status bar names (0-based): the caret's while the caret is in view, else the page
 * at the middle of the view (the nearest one, between two).
 */
export function pageInView(pages: RasterRect[], caret: { page: number; top: number; height: number } | null, page: number, view: { y: number; height: number; zoom: number } | null): number {
  if (!view || !(view.zoom > 0) || !(view.height > 0) || !pages.length) return page
  const bottom = view.y + view.height / view.zoom
  if (caret && caret.top < bottom && caret.top + caret.height > view.y) return page
  const middle = (view.y + bottom) / 2
  const away = (rect: RasterRect) => Math.max(rect.y0 - middle, middle - rect.y1, 0)
  return pages.reduce((best, rect, index) => (away(rect) < away(pages[best]) ? index : best), 0)
}

/** Short documents stay at the top instead of being centred in a tall viewport. */
export function pagePanBounds(pages: RasterRect[], height: number, zoom: number): RasterRect | null {
  if (!pages.length) return null
  const gap = PAGE_GAP / zoom
  const top = Math.min(...pages.map((page) => page.y0)) - gap
  return {
    x0: Math.min(...pages.map((page) => page.x0)) - 24,
    y0: top,
    x1: Math.max(...pages.map((page) => page.x1)) + 24,
    y1: Math.max(Math.max(...pages.map((page) => page.y1)) + gap, top + height / zoom),
  }
}
