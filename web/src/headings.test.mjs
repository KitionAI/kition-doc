// The navigation pane's rows (headings.ts).
import test from 'node:test'
import assert from 'node:assert/strict'
import { headingRows, shownRow } from './headings.ts'

const at = (level, text, number = null) => ({ block: 0, level, text, number })
const report = [at(1, 'Scope', '1'), at(2, 'Goals', '1.1'), at(4, 'Deep'), at(2, 'Limits'), at(1, 'Plan')]

test('headings nest by level, a skipped level without an indent of its own', () => {
  const rows = headingRows(report, new Set())
  assert.deepEqual(rows.map((row) => [row.label, row.depth, row.expanded]), [
    ['1 Scope', 0, true],
    ['1.1 Goals', 1, true],
    ['Deep', 2, undefined],
    ['Limits', 1, undefined],
    ['Plan', 0, undefined],
  ])
})

test('a document that starts at a deeper level starts at the left', () => {
  assert.deepEqual(headingRows([at(3, 'a'), at(2, 'b'), at(3, 'c')], new Set()).map((row) => row.depth), [0, 0, 1])
})

test('the row under the caret is the heading, or the closed one it is in', () => {
  const open = headingRows(report, new Set())
  const keys = open.map((row) => row.key)
  assert.equal(shownRow(open, 2), keys[2])
  assert.equal(shownRow(open, null), null)
  assert.equal(shownRow(open, 9), null)
  assert.equal(shownRow(headingRows(report, new Set([keys[1]])), 2), keys[1])
  assert.equal(shownRow(headingRows(report, new Set([keys[0], keys[1]])), 2), keys[0])
  assert.equal(shownRow(headingRows(report, new Set([keys[0]])), 4), keys[4])
})

test('a closed heading stays closed when another comes before it, and each of two alike has its own row', () => {
  const [scope] = headingRows(report, new Set())
  const rows = headingRows([at(1, 'New'), ...report, at(1, 'Scope')], new Set([scope.key]))
  assert.deepEqual(rows.filter((row) => row.expanded === false).map((row) => row.label), ['1 Scope'])
  assert.equal(new Set(rows.map((row) => row.key)).size, rows.length)
})
