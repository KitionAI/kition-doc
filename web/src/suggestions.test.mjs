// A thread's suggested change, as the comments panel shows it: read from `comment.list`'s first
// comment of each thread (`suggest: {text, quote, outcome?}`), by thread id.
import test from 'node:test'
import assert from 'node:assert/strict'
import { suggestionsOf } from './suggestions.ts'

const comment = (id, extra = {}) => ({ id, author: 'user:ann', name: 'Ann', body: id, created: '2026-12-15T00:00:00Z', ...extra })

test('each thread whose first comment suggests a change, by thread id, open or decided', () => {
  const answer = [
    { id: 'c1', anchor: {}, resolved: false, comments: [comment('c1', { suggest: { text: 'delta', quote: 'beta' } })] },
    { id: 'c2', anchor: {}, resolved: true, comments: [comment('c2', { suggest: { text: '', quote: 'gamma', outcome: 'accepted' } })] },
    { id: 'c3', anchor: {}, resolved: true, comments: [comment('c3', { suggest: { text: 'x', quote: 'y', outcome: 'rejected' } })] },
    { id: 'c4', anchor: {}, resolved: false, comments: [comment('c4')] },
  ]
  const found = suggestionsOf(answer)
  assert.deepEqual([...found.keys()], ['c1', 'c2', 'c3'])
  assert.deepEqual(found.get('c1'), { text: 'delta', quote: 'beta' })
  assert.deepEqual(found.get('c2'), { text: '', quote: 'gamma', outcome: 'accepted' }, 'a suggestion to delete the text')
  assert.deepEqual(found.get('c3'), { text: 'x', quote: 'y', outcome: 'rejected' })
})

test('only the first comment suggests; a list wrapped in {threads}; malformed entries left out', () => {
  const reply = { id: 'c5', anchor: {}, resolved: false, comments: [comment('c5'), comment('c6', { suggest: { text: 'a', quote: 'b' } })] }
  assert.equal(suggestionsOf([reply]).size, 0)
  assert.equal(suggestionsOf({ threads: [{ id: 7, comments: [comment('c7', { suggest: { text: 'a', quote: 'b' } })] }] }).get('7')?.text, 'a')
  assert.equal(suggestionsOf([null, { comments: [] }, { id: 'c8', comments: [comment('c8', { suggest: { text: 1 } })] }]).size, 0)
  assert.deepEqual(suggestionsOf([{ id: 'c9', comments: [comment('c9', { suggest: { text: 'a', quote: 'b', outcome: 'maybe' } })] }]).get('c9'), { text: 'a', quote: 'b' }, 'an unknown outcome is an open suggestion')
  assert.equal(suggestionsOf(null).size, 0)
})
