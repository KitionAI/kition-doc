// What the status bar says of the words (doc.ts).
import test from 'node:test'
import assert from 'node:assert/strict'
import { wordsShown } from './doc.ts'
import { CATALOGS } from './strings.ts'

const state = { selected: 0, selectedWords: 0, selectionCounted: true, words: 2 }

test('the words of the document, and with a selection how many of them', () => {
  assert.deepEqual(wordsShown(state), ['words', { count: 2 }])
  assert.deepEqual(wordsShown({ ...state, selected: 3, selectedWords: 1 }), ['wordsOf', { selected: 1, count: 2 }])
})

test('selected words the total leaves out are shown alone, never "3 of 2"', () => {
  const boxed = { ...state, selected: 15, selectedWords: 3, selectionCounted: false }
  assert.deepEqual(wordsShown(boxed), ['wordsSelected', { selected: 3 }])
  // A caret in the text box still shows the document's.
  assert.deepEqual(wordsShown({ ...boxed, selected: 0, selectedWords: 0 }), ['words', { count: 2 }])
})

test('every language has the words', () => {
  for (const [language, texts] of Object.entries(CATALOGS)) {
    for (const key of ['words', 'wordsOf', 'wordsSelected']) assert.match(texts[key] ?? '', /\{(count|selected)\}/, `${language}: ${key}`)
  }
})
