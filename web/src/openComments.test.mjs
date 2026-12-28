// Whether the comments panel opens with the document (openComments.ts).
import test from 'node:test'
import assert from 'node:assert/strict'
import { opensWithComments } from './openComments.ts'

const open = { id: 't1', resolved: false, comments: [{}] }
const resolved = { id: 't2', resolved: true, comments: [{}] }

test('a document with an open thread opens with the panel', () => {
  // As the engine answers the editor, and as it answers an agent.
  assert.equal(opensWithComments([resolved, open], 1440), true)
  assert.equal(opensWithComments({ threads: [resolved, open] }, 1440), true)
  assert.equal(opensWithComments({ threads: [{ id: 't3', comments: [{}] }] }, 1440), true)
})

test('without comments, or with resolved ones only, it stays closed', () => {
  assert.equal(opensWithComments([], 1440), false)
  assert.equal(opensWithComments([resolved], 1440), false)
  assert.equal(opensWithComments({ threads: [] }, 1440), false)
  assert.equal(opensWithComments({ threads: [resolved] }, 1440), false)
  assert.equal(opensWithComments(null, 1440), false)
})

test('a narrow editor keeps its room for the page', () => {
  assert.equal(opensWithComments({ threads: [open] }, 700), false)
})
