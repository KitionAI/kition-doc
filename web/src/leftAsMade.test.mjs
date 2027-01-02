// What the editor says when a list or the citations stay as another program or a person made them (leftAsMade.ts): every
// word the engine answers with has one of the person's, in every language, and the notice says what to do.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { leftBy, leftText } from './leftAsMade.ts'
import { CATALOGS } from './strings.ts'

const citations = new URL('../../crates/engine/engine/src/cmd/citations', import.meta.url).href
const rust = ['.rs', '/lists.rs'].map((end) => readFileSync(new URL(citations + end), 'utf8'))
/** What the editor shows for `key` in `language`. */
const says = (language) => (key, values = {}) => CATALOGS[language][key]?.replace(/\{(\w+)\}/g, (_, name) => values[name]) ?? assert.fail(`${language}: ${key}`)

test('each word of the engine for what it left has a name in every language', () => {
  const words = [...rust[0].matchAll(/^const [A-Z]+: &str = "(\w+)";/gm), ...rust[1].matchAll(/ListField::\w+ => "(\w+)",/g)].map(([, word]) => word)
  assert.deepEqual(words.toSorted(), ['bibliography', 'citationStyle', 'citations', 'editedBibliography', 'index', 'tableOfAuthorities', 'tableOfFigures', 'tableOfFiguresEntries'])
  for (const language of Object.keys(CATALOGS)) for (const word of words) assert(leftText([word], says(language), language))
})

test('the notice is of what the answer says, wherever it says it', () => {
  assert.deepEqual(leftBy('field.updateAll', JSON.stringify({ anchor: {}, focus: {}, left: ['index'], note: 'why' })), ['index'])
  assert.deepEqual(leftBy('citation.sources', JSON.stringify([{ tag: 'A' }, { tag: 'B', left: ['bibliography'] }])), ['bibliography'])
  assert.deepEqual(leftBy('citation.sources', '[]'), [])
  assert.deepEqual(leftBy('field.updateAll', null), [], 'it did not run')
  assert.deepEqual(leftBy('page.margins', '{"left":72}'), [], 'another word of another command')
})

test('the notice names the lists in the sentence of the language', () => {
  const both = leftText(['bibliography', 'index'], says('en-US'), 'en-US')
  assert.equal(both, 'Not updated: the bibliography and the index. What another program made stays as it is. For one that Kition Doc updates, delete it and insert a new one under References.')
  assert.match(leftText(['citationStyle'], says('en-US'), 'en-US'), /^The citations are in a style.*References \u203A Style/)
  assert.match(leftText(['citationStyle', 'index'], says('zh-CN'), 'zh-CN'), /\u6837\u5F0F.*\u7D22\u5F15/)
})

test('the notice of a bibliography changed by hand says who changed it, and how it is written anew', () => {
  const edited = leftText(['editedBibliography'], says('en-US'), 'en-US')
  assert.match(edited, /changed by hand.*Update Field/)
  assert.doesNotMatch(edited, /another program/)
  assert.match(leftText(['editedBibliography', 'bibliography'], says('en-US'), 'en-US'), /changed by hand.*Not updated: the bibliography\. What another program made/)
})

test('of a table of figures the notice says that its page numbers were updated, where they were', () => {
  const said = (word) => leftText(['index', word], says('en-US'), 'en-US')
  assert.match(said('tableOfFiguresEntries'), /^Not updated: the index and the table of figures \(only its page numbers were\)\./)
  assert.match(said('tableOfFigures'), /^Not updated: the index and the table of figures\./)
})
