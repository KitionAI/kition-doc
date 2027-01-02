// A comment edited in its window keeps the people its text still mentions (mentions.ts), where the engine
// takes them: UTF-16 units of the text, each exactly `@` and the name.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { keptMentions } from './mentions.ts'

const of = (text, ...names) => {
  let from = 0
  return names.map((name) => {
    const start = text.indexOf(`@${name}`, from)
    from = start + name.length + 1
    return { person: `user:${name.toLowerCase()}`, name, start, length: name.length + 1 }
  })
}
/** What the kept mentions of `before`, once it is `after`, say there. */
const said = (before, names, after) => keptMentions(before, of(before, ...names), after).map(({ name, start, length }) => {
  assert.equal(after.slice(start, start + length), `@${name}`)
  return [name, start]
})

test('a mention moves with the text around it', () => {
  assert.deepEqual(said('Ask @Ann Lee today', ['Ann Lee'], 'Ask @Ann Lee tomorrow'), [['Ann Lee', 4]])
  assert.deepEqual(said('Ask @Ann Lee today', ['Ann Lee'], 'Please ask \u{1F600} @Ann Lee today'), [['Ann Lee', 14]])
  assert.deepEqual(said('@Ann and @Bob', ['Ann', 'Bob'], '@Bob and @Ann too'), [['Bob', 0], ['Ann', 9]], 'the other way round')
  assert.deepEqual(said('@Ann, then @Bob', ['Ann', 'Bob'], 'First @Ann; then, later, @Bob'), [['Ann', 6], ['Bob', 25]])
})

test('a mention taken out, or grown into another word, is none', () => {
  assert.deepEqual(said('Ask @Ann today', ['Ann'], 'Ask today'), [])
  assert.deepEqual(said('Ask @Ann', ['Ann'], 'Ask @Annabel'), [])
  assert.deepEqual(said('@Ann @Ann', ['Ann', 'Ann'], '@Ann'), [['Ann', 0]])
  assert.deepEqual(said('@Ann\u8BF7\u770B', ['Ann'], '@Ann\u8BF7\u518D\u770B'), [['Ann', 0]], 'a name the next word always followed at once')
})
