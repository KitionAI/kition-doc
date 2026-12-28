// The page the status bar names (pageView.ts).
import test from 'node:test'
import assert from 'node:assert/strict'
import { initialPageView, pageInView } from './pageView.ts'

const pages = [0, 1, 2, 3].map((index) => ({ x0: 0, y0: index * 820, x1: 600, y1: index * 820 + 800 }))
const caret = { page: 0, x: 72, top: 100, height: 14 }

test('a document opens at 100%, its page centred, or smaller in a narrow window', () => {
  const page = { x0: 24, y0: 24, x1: 636, y1: 816 }
  const wide = initialPageView(page, 2048)
  assert.equal(wide.zoom, 1)
  assert.equal(wide.x + 2048 / 2, 330)
  assert.equal(wide.y, 4)
  assert.equal(initialPageView(page, 724).zoom, 1)
  assert(Math.abs(initialPageView(page, 394).zoom - 0.5) < 1e-9)
})

test('the caret names the page while it is in view', () => {
  assert.equal(pageInView(pages, caret, 0, { y: -20, height: 1000, zoom: 1 }), 0)
  // Most of the view is the next page, the caret still shows.
  assert.equal(pageInView(pages, { ...caret, top: 780 }, 0, { y: 760, height: 1000, zoom: 1 }), 0)
})

test('scrolled away from the caret, the page at the middle of the view does', () => {
  assert.equal(pageInView(pages, caret, 0, { y: 900, height: 600, zoom: 1 }), 1)
  assert.equal(pageInView(pages, caret, 0, { y: 1640, height: 1200, zoom: 2 }), 2)
  assert.equal(pageInView(pages, caret, 0, { y: 99999, height: 600, zoom: 1 }), 3)
  assert.equal(pageInView(pages, null, 2, { y: 0, height: 600, zoom: 1 }), 0)
})

test('without a view the caret page stays', () => {
  assert.equal(pageInView(pages, caret, 0, null), 0)
  assert.equal(pageInView([], null, 0, { y: 0, height: 600, zoom: 1 }), 0)
})
